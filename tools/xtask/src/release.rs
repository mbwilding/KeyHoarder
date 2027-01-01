use crate::Result;
use firmware_manifest::Manifest;
use serde_json::Value;
use std::{collections::BTreeMap, env, fs, io::Write, path::Path, process::Command};

fn shared(path: &Path) -> bool {
    path.parent() == Some(Path::new("crates"))
        || path == Path::new("tools/firmware")
        || path.starts_with("firmware/drivers")
        || path.starts_with("firmware/mcu")
        || path.starts_with("firmware/shields")
        || path.starts_with("firmware/boards")
}

fn command(root: &Path, program: &str, args: &[&str]) -> Result<String> {
    let output = Command::new(program)
        .current_dir(root)
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(format!("{program}: {}", String::from_utf8_lossy(&output.stderr)).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn dependencies<'a>(metadata: &'a Value, name: &str) -> Result<BTreeMap<&'a Path, &'a str>> {
    let mut packages = BTreeMap::new();
    let mut pending = Vec::new();
    for package in metadata["packages"]
        .as_array()
        .ok_or("missing Cargo packages")?
    {
        let manifest = package["manifest_path"]
            .as_str()
            .ok_or("missing manifest path")?;
        let path = Path::new(manifest)
            .parent()
            .ok_or("invalid manifest path")?;
        packages.insert(path, package);
        if package["name"] == name {
            pending.push(path);
        }
    }
    if pending.is_empty() {
        return Err(format!("missing workspace package {name}").into());
    }
    let mut paths = BTreeMap::new();
    while let Some(path) = pending.pop() {
        let package = packages
            .get(path)
            .ok_or_else(|| format!("missing package {}", path.display()))?;
        let package_name = package["name"].as_str().ok_or("missing package name")?;
        if paths.insert(path, package_name).is_some() {
            continue;
        }
        for dependency in package["dependencies"]
            .as_array()
            .ok_or("missing dependencies")?
        {
            if dependency["kind"] != "dev"
                && let Some(path) = dependency["path"].as_str()
            {
                pending.push(Path::new(path));
            }
        }
    }
    Ok(paths)
}

fn check_shared(metadata: &Value, workspace: &Path, name: &str) -> Result<()> {
    let deps = dependencies(metadata, name)?;
    let root = deps
        .iter()
        .find_map(|(path, package)| (*package == name).then_some(path))
        .ok_or_else(|| format!("missing package {name}"))?
        .strip_prefix(workspace)?;
    for (path, package) in deps {
        if name == package {
            continue;
        }
        let relative = path.strip_prefix(workspace)?;
        let allowed = relative.parent() == Some(Path::new("crates"))
            || (root.starts_with("firmware") && relative.starts_with("firmware/drivers"))
            || (root.starts_with("firmware/boards") && relative.starts_with("firmware/mcu"));
        if !allowed {
            return Err(format!("{name} depends on hardware adapter {package}").into());
        }
    }
    Ok(())
}

fn check_application(package: &Value, workspace: &Path) -> Result<()> {
    for dependency in package["dependencies"]
        .as_array()
        .ok_or("missing dependencies")?
    {
        if dependency["kind"] != "dev"
            && let Some(path) = dependency["path"].as_str()
        {
            let relative = Path::new(path).strip_prefix(workspace)?;
            if relative != Path::new("installers") && relative.parent() != Some(Path::new("crates"))
            {
                return Err(format!(
                    "Configurator depends on {}. Use the catalogue or installer interface",
                    relative.display()
                )
                .into());
            }
        }
    }
    Ok(())
}

fn desktop_inputs(root: &Path) -> Result<Vec<String>> {
    let metadata: Value = serde_json::from_str(&command(
        root,
        env!("CARGO"),
        &["metadata", "--no-deps", "--locked", "--format-version=1"],
    )?)?;
    let workspace = metadata["workspace_root"]
        .as_str()
        .ok_or("missing workspace root")?;
    for package in metadata["packages"]
        .as_array()
        .ok_or("missing Cargo packages")?
    {
        let path = Path::new(
            package["manifest_path"]
                .as_str()
                .ok_or("missing manifest path")?,
        )
        .parent()
        .ok_or("invalid manifest path")?
        .strip_prefix(workspace)?;
        if package["name"] == "configurator" {
            check_application(package, Path::new(workspace))?;
        }
        if shared(path) {
            check_shared(
                &metadata,
                Path::new(workspace),
                package["name"].as_str().ok_or("missing package name")?,
            )?;
        }
    }
    let mut apps = dependencies(&metadata, "configurator")?;
    apps.extend(dependencies(&metadata, "keyhoarder-android")?);
    apps.keys()
        .map(|path| {
            let path = path
                .strip_prefix(workspace)?
                .to_str()
                .ok_or("invalid workspace path")?;
            Ok(format!("{}/", path.replace('\\', "/")))
        })
        .collect()
}

fn desktop_changed(file: &str, roots: &[String]) -> bool {
    if matches!(
        file,
        "Cargo.lock"
            | "Cargo.toml"
            | ".cargo/config.toml"
            | "COPYING"
            | "docs/linux.md"
            | "apps/configurator/assets/icons/README.md"
            | "tools/xtask/src/desktop.rs"
            | "crates/keyboard-bluetooth/src/bonds.rs"
    ) {
        return true;
    }
    if file.ends_with(".md")
        || matches!(
            file,
            "apps/android/publish.py" | "apps/android/test_publish.py"
        )
        || [
            "apps/configurator/assets/web/",
            "apps/configurator/xtask/",
            "apps/configurator/examples/",
            "apps/configurator/src/tests",
            "apps/configurator/tests/",
            "tools/xtask/src/desktop/tests",
        ]
        .iter()
        .any(|p| file.starts_with(p))
    {
        return false;
    }
    ["keyboards/", "fixtures/", "tools/xtask/src/desktop/"]
        .iter()
        .any(|p| file.starts_with(p))
        || roots.iter().any(|p| file.starts_with(p))
}

fn set_desktop(manifest: &mut Manifest, published: Option<&Manifest>, desktop: bool) {
    manifest.desktop = if desktop {
        Some(manifest.version.clone())
    } else {
        published.and_then(|m| m.desktop.clone())
    };
}

fn downloads<'a>(
    manifest: &'a Manifest,
    previous: Option<&Manifest>,
    desktop: bool,
) -> Vec<&'a str> {
    if !desktop
        && let Some(old) = previous
        && manifest.all_images().all(|image| {
            old.all_images()
                .any(|i| i.name == image.name && i.sha256 == image.sha256)
        })
    {
        return Vec::new();
    }
    manifest
        .all_images()
        .map(|image| image.name.as_str())
        .collect()
}

pub fn prepare(root: &Path) -> Result<()> {
    let roots = desktop_inputs(root)?;
    let target = root.join(env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into()));
    let source = target.join("web-firmware");
    let mut manifest = Manifest::verify_directory(&source)?;
    let tag = format!("v{}", manifest.version);
    let listings: Vec<Value> = serde_json::from_str(&command(
        root,
        "gh",
        &[
            "release",
            "list",
            "--exclude-drafts",
            "--limit",
            "2",
            "--json",
            "tagName",
        ],
    )?)?;
    let previous = listings
        .iter()
        .filter_map(|item| item["tagName"].as_str())
        .find(|&name| name != tag);
    let (published, desktop) = if let Some(name) = previous {
        let contents = command(
            root,
            "git",
            &[
                "for-each-ref",
                "--format=%(contents)",
                &format!("refs/tags/{name}"),
            ],
        )?;
        let published = Manifest::parse(contents.as_bytes())?;
        if format!("v{}", published.version) != name {
            return Err("The previous release and its tagged catalogue disagree".into());
        }
        let changes = command(
            root,
            "git",
            &[
                "diff",
                "--no-renames",
                "--name-only",
                "-z",
                name,
                "HEAD",
                "--",
            ],
        )?;
        (
            Some(published),
            changes
                .split_terminator('\0')
                .any(|path| desktop_changed(path, &roots)),
        )
    } else {
        (None, true)
    };
    set_desktop(&mut manifest, published.as_ref(), desktop);
    for (name, contents) in manifest.metadata() {
        fs::write(source.join(name), contents)?;
    }
    let images = downloads(&manifest, published.as_ref(), desktop);
    let output = target.join("downloads");
    if output.try_exists()? {
        fs::remove_dir_all(&output)?;
    }
    fs::create_dir(&output)?;
    for file in &images {
        fs::copy(source.join(file), output.join(file))?;
    }
    let publish = !images.is_empty();
    println!("Desktop {desktop}, firmware downloads {images:?}");
    if let Some(path) = env::var_os("GITHUB_OUTPUT") {
        let mut outputs = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        writeln!(outputs, "desktop={desktop}\npublish={publish}")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn follows_transitive_build_dependencies_and_excludes_dev_tools() {
        let package = |name: &str, deps: Value| json!({"name":name,"manifest_path":format!("{name}/Cargo.toml"),"dependencies":deps});
        let metadata = json!({"packages":[
            package("app",json!([{"kind":null,"path":"client"},{"kind":"dev","path":"tests"}])),
            package("client",json!([{"kind":"build","path":"protocol"}])),
            package("protocol",json!([]))
        ]});
        assert_eq!(
            dependencies(&metadata, "app").unwrap(),
            BTreeMap::from(["app", "client", "protocol"].map(|name| (Path::new(name), name)))
        );
        assert!(dependencies(&metadata, "missing").is_err());
    }

    #[test]
    fn application_only_uses_shared_crates_and_the_installer() {
        for path in [
            "crates/vendor/transport",
            "firmware/boards/new",
            "tools/vendor/flash",
            "installers/vendor",
        ] {
            let app = serde_json::json!({"dependencies":[{"kind":"build","path":path}]});
            assert!(check_application(&app, Path::new("")).is_err())
        }
        let app = serde_json::json!({"dependencies":[{"path":"crates/keyboards"},{"path":"installers"},{"kind":"dev","path":"tools/vendor/test"}]});
        check_application(&app, Path::new("")).unwrap();
    }

    #[test]
    fn detects_model_specific_packages_even_when_the_folder_name_differs() {
        let metadata = json!({"packages":[
            {"name":"shared","manifest_path":"lib/Cargo.toml","dependencies":[{"path":"tools/dygma/defy"}]},
            {"name":"defy-tools","manifest_path":"tools/dygma/defy/Cargo.toml","dependencies":[]}
        ]});
        assert!(
            check_shared(&metadata, Path::new(""), "shared")
                .unwrap_err()
                .to_string()
                .contains("defy-tools")
        );
    }

    #[test]
    fn shared_packages_cannot_use_an_unprefixed_dygma_adapter() {
        let metadata = json!({"packages":[
            {"name":"shared","manifest_path":"lib/Cargo.toml","dependencies":[{"path":"crates/dygma/example"}]},
            {"name":"example","manifest_path":"crates/dygma/example/Cargo.toml","dependencies":[]}
        ]});
        assert!(
            check_shared(&metadata, Path::new(""), "shared")
                .unwrap_err()
                .to_string()
                .contains("adapter example")
        );
    }

    #[test]
    fn shared_layers_reject_transitive_build_dependencies_on_any_vendor_or_target() {
        for path in [
            "crates/other/radio",
            "firmware/targets/other",
            "firmware/boards/other",
            "firmware/shields/other",
            "firmware/mcu/other",
        ] {
            let metadata = json!({"packages":[
                {"name":"shared","manifest_path":"crates/shared/Cargo.toml","dependencies":[{"path":"crates/helper"}]},
                {"name":"helper","manifest_path":"crates/helper/Cargo.toml","dependencies":[{"kind":"build","path":path}]},
                {"name":"other","manifest_path":format!("{path}/Cargo.toml"),"dependencies":[]}
            ]});
            assert!(
                check_shared(&metadata, Path::new(""), "shared").is_err(),
                "{path}"
            );
        }
    }

    #[test]
    fn desktop_changes_exclude_web_and_firmware() {
        let roots = [
            "apps/android/".into(),
            "apps/configurator/".into(),
            "crates/config-client/".into(),
            "installers/".into(),
        ];
        for path in [
            ".github/workflows/release.yml",
            "apps/android/publish.py",
            "apps/android/test_publish.py",
            "apps/configurator/assets/web/index.html",
            "apps/configurator/xtask/src/main.rs",
            "firmware/targets/zsa-wired/src/main.rs",
            "docs/images/defy.png",
            "apps/configurator/tests/web.cjs",
            "tools/xtask/src/desktop/tests.rs",
            "tools/xtask/src/release.rs",
        ] {
            assert!(!desktop_changed(path, &roots), "{path}");
        }
        for path in [
            ".cargo/config.toml",
            "apps/android/AndroidManifest.xml",
            "apps/android/kotlin/MainActivity.kt",
            "apps/android/build.sh",
            "apps/android/bundle.sh",
            "apps/configurator/Cargo.toml",
            "apps/configurator/src/lib.rs",
            "crates/config-client/src/lib.rs",
            "keyboards/zsa/voyager-classic/keyboard.toml",
            "tools/xtask/src/desktop.rs",
            "installers/src/workflow.rs",
            "docs/linux.md",
        ] {
            assert!(desktop_changed(path, &roots), "{path}");
        }
    }

    #[test]
    fn shared_code_is_independent_of_hardware_adapters() {
        let inputs = desktop_inputs(&crate::root()).unwrap();
        for path in [
            "apps/android/",
            "apps/configurator/",
            "installers/",
            "crates/keyboards/",
        ] {
            assert!(inputs.contains(&path.to_owned()));
        }
    }

    #[test]
    fn firmware_only_releases_keep_the_last_downloadable_desktop() {
        let mut first = Manifest::current();
        first.version = "0.1.50".parse().unwrap();
        set_desktop(&mut first, None, true);
        let mut firmware = Manifest::current();
        firmware.version = "0.1.52".parse().unwrap();
        set_desktop(&mut firmware, Some(&first), false);
        let mut site = Manifest::current();
        site.version = "0.1.55".parse().unwrap();
        set_desktop(&mut site, Some(&firmware), false);
        assert_eq!(site.desktop, Some(first.version));
        set_desktop(&mut site, Some(&firmware), true);
        assert_eq!(site.desktop, Some(site.version));
    }

    #[test]
    fn every_download_release_includes_all_firmware_without_catalogue_metadata() {
        fn catalogue(version: &str, controller: &str) -> Manifest {
            let mut m = Manifest::current();
            m.version = version.parse().unwrap();
            for (id, bytes) in [
                ("neuron", controller),
                ("halves", "scanner"),
                ("voyager", "board"),
            ] {
                m.images.push(firmware_manifest::Image {
                    name: format!("{id}.bin"),
                    version: m.version.clone(),
                    size: bytes.len(),
                    sha256: firmware_manifest::digest(bytes.as_bytes()),
                });
            }
            m
        }
        let published = catalogue("0.1.38", "before");
        let current = catalogue("0.1.40", "after");
        let mut next = catalogue("0.1.41", "after");
        let all = ["neuron.bin", "halves.bin", "voyager.bin"];
        assert_eq!(downloads(&current, None, true), all);
        assert_eq!(downloads(&current, Some(&published), false), all);
        assert_eq!(downloads(&next, Some(&published), false), all);
        assert_eq!(downloads(&next, Some(&current), true), all);
        assert!(downloads(&next, Some(&current), false).is_empty());
        next.uf2.push(firmware_manifest::Image {
            name: "wired.uf2".into(),
            version: next.version.clone(),
            size: 512,
            sha256: firmware_manifest::digest(&[0; 512]),
        });
        assert_eq!(
            downloads(&next, Some(&current), false),
            ["neuron.bin", "halves.bin", "voyager.bin", "wired.uf2"]
        );
        assert!(downloads(&next, Some(&next), false).is_empty());
    }
}
