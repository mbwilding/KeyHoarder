//! Package the current platform's release binaries without rebuilding them.

use crate::Result;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

const NAME: &str = "KeyHoarder";
const RULE: &str = "packaging/linux/70-keyhoarder.rules";
type Run<'a> = dyn FnMut(&mut Command) -> Result<String> + 'a;

pub fn package(root: &Path, version: Option<&str>) -> Result<()> {
    let version = release_version(version, env::var("GITHUB_RUN_NUMBER").ok().as_deref())?;
    let target = root.join(env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into()));
    let archive = build(
        root,
        &target,
        &version,
        env::consts::OS,
        env::consts::ARCH,
        &mut run,
    )?;
    println!("{}", archive.display());
    Ok(())
}

fn release_version(version: Option<&str>, run: Option<&str>) -> Result<String> {
    let version = version.map_or_else(
        || {
            format!(
                "{}.{}.{}",
                env!("CARGO_PKG_VERSION_MAJOR"),
                env!("CARGO_PKG_VERSION_MINOR"),
                run.unwrap_or_default()
            )
        },
        String::from,
    );
    let mut parts = version.split('.');
    if (0..3).any(|_| {
        !parts
            .next()
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    }) || parts.next().is_some()
    {
        return Err("Supply a release version such as 0.1.42 or set GITHUB_RUN_NUMBER".into());
    }
    Ok(version)
}

fn run(command: &mut Command) -> Result<String> {
    let output = command.output().map_err(|e| format!("{command:?}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{command:?} failed ({})\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

struct Staging(PathBuf);

impl Staging {
    fn new(parent: &Path) -> io::Result<Self> {
        fs::create_dir_all(parent)?;
        for id in 0.. {
            let dir = parent.join(format!(".desktop-{}-{id}", std::process::id()));
            match fs::create_dir(&dir) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
                Ok(()) => return Ok(Self(dir)),
            }
        }
        unreachable!()
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn licences(root: &Path, folder: &Path) -> Result<()> {
    fs::create_dir_all(folder)?;
    let assets = root.join("apps/configurator/assets");
    fs::copy(root.join("COPYING"), folder.join("COPYING"))?;
    fs::copy(assets.join("fonts/OFL.txt"), folder.join("OFL.txt"))?;
    fs::copy(assets.join("icons/README.md"), folder.join("icons.md"))?;
    Ok(())
}

fn build(
    root: &Path,
    target: &Path,
    version: &str,
    os: &str,
    arch: &str,
    run: &mut Run<'_>,
) -> Result<PathBuf> {
    let suffix = match (os, arch) {
        ("macos", _) => "macos-universal.zip",
        ("windows", "x86_64") => "windows-x86_64.zip",
        ("linux", "x86_64") => "linux-x86_64.tar.gz",
        ("windows" | "linux", _) => {
            return Err("Windows and Linux packages require an x86_64 host".into());
        }
        _ => return Err(format!("Unsupported desktop platform {os}").into()),
    };
    let output = target.join("desktop");
    let work = Staging::new(&output)?;
    let filename = format!("{NAME}-{version}-{suffix}");
    let archive = work.0.join(&filename);
    if os == "macos" {
        macos(root, target, &work.0, &archive, version, run)?;
    } else {
        let folder = work.0.join(NAME);
        licences(root, &folder)?;
        if os == "windows" {
            let exe = target.join("release/configurator.exe");
            let imports = run(Command::new("llvm-readobj").arg("--coff-imports").arg(&exe))?;
            check_windows_runtime(&imports)?;
            fs::copy(exe, folder.join(format!("{NAME}.exe")))?;
            let windows = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
            run(Command::new(Path::new(&windows).join("System32/tar.exe"))
                .current_dir(&work.0)
                .args(["-a", "-cf", &filename, NAME]))?;
        } else {
            fs::copy(target.join("release/configurator"), folder.join(NAME))?;
            for path in [RULE, "docs/linux.md"] {
                let file = folder.join(path);
                fs::create_dir_all(file.parent().unwrap())?;
                fs::copy(root.join(path), file)?;
            }
            run(Command::new("tar")
                .current_dir(&work.0)
                .args(["-czf", &filename, NAME]))?;
        }
    }
    let published = output.join(filename);
    fs::rename(archive, &published)?;
    Ok(published)
}

fn check_windows_runtime(imports: &str) -> Result<()> {
    let mut kernel = false;
    for line in imports.lines() {
        let lower = line.trim().to_ascii_lowercase();
        let Some(name) = lower.strip_prefix("name:").map(str::trim) else {
            continue;
        };
        if !name.ends_with(".dll") {
            continue;
        }
        kernel |= name == "kernel32.dll";
        if ["vcruntime", "msvcp1", "ucrtbase", "api-ms-win-crt-"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
        {
            return Err(format!("Expected the static Visual C++ runtime, found {name}").into());
        }
    }
    if !kernel {
        return Err("Could not verify Windows DLL imports".into());
    }
    Ok(())
}

fn icon(build: &Path) -> Result<Vec<u8>> {
    let mut pending = vec![build.to_path_buf()];
    let mut newest = None;
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            if dir == build
                && !entry
                    .file_name()
                    .as_encoded_bytes()
                    .starts_with(b"configurator")
            {
                continue;
            }
            if entry.file_type()?.is_dir() {
                pending.push(entry.path());
            } else if dir.ends_with("out") && entry.file_name() == "icon.png" {
                newest = newest.max(Some((entry.metadata()?.modified()?, entry.path())));
            }
        }
    }
    let (_, file) = newest.ok_or("Missing macOS application icon. Build the ARM release first.")?;
    let png = fs::read(file)?;
    let size = u32::try_from(png.len() + 16)?;
    let mut icns = b"icns".to_vec();
    icns.extend(size.to_be_bytes());
    icns.extend(b"ic08");
    icns.extend((size - 8).to_be_bytes());
    icns.extend(png);
    Ok(icns)
}

fn plist(version: &str, minimum: &str) -> String {
    let minimum = minimum
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>{NAME}</string>
    <key>CFBundleIdentifier</key><string>com.keyhoarder.configurator</string>
    <key>CFBundleExecutable</key><string>{NAME}</string>
    <key>CFBundleIconFile</key><string>{NAME}.icns</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>{version}</string>
    <key>CFBundleVersion</key><string>{version}</string>
    <key>LSMinimumSystemVersion</key><string>{minimum}</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSBluetoothAlwaysUsageDescription</key>
    <string>Connect to a paired keyboard to read and edit its settings.</string>
</dict>
</plist>
"#
    )
}

fn macos(
    root: &Path,
    target: &Path,
    work: &Path,
    archive: &Path,
    version: &str,
    run: &mut Run<'_>,
) -> Result<()> {
    let app = work.join(format!("{NAME}.app"));
    let contents = app.join("Contents");
    let executable = contents.join("MacOS").join(NAME);
    fs::create_dir_all(contents.join("MacOS"))?;
    let resources = contents.join("Resources");
    licences(root, &resources)?;
    let arm = target.join("aarch64-apple-darwin/release");
    let intel = target.join("x86_64-apple-darwin/release");
    run(Command::new("lipo")
        .arg("-create")
        .arg(arm.join("configurator"))
        .arg(intel.join("configurator"))
        .arg("-output")
        .arg(&executable))?;
    run(Command::new("lipo")
        .arg(&executable)
        .args(["-verify_arch", "arm64", "x86_64"]))?;
    fs::write(
        resources.join(format!("{NAME}.icns")),
        icon(&arm.join("build"))?,
    )?;
    let minimum = env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "11.0".into());
    fs::write(contents.join("Info.plist"), plist(version, &minimum))?;
    run(Command::new("codesign")
        .args(["--force", "--sign", "-", "--timestamp=none"])
        .arg(&app))?;
    run(Command::new("codesign")
        .args(["--verify", "--strict"])
        .arg(&app))?;
    run(Command::new("ditto")
        .args(["-c", "-k", "--keepParent"])
        .arg(&app)
        .arg(archive))?;
    Ok(())
}

#[cfg(test)]
mod tests;
