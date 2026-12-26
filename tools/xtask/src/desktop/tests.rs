use super::*;

fn fixture() -> Staging {
    let dir = Staging::new(&env::temp_dir()).unwrap();
    fs::create_dir(dir.0.join("release")).unwrap();
    dir
}

#[test]
fn release_version_uses_the_run_number_and_rejects_paths() {
    assert!(
        release_version(None, Some("123"))
            .unwrap()
            .ends_with(".123")
    );
    assert_eq!(
        release_version(Some("2.3.4"), Some("123")).unwrap(),
        "2.3.4"
    );
    assert!(release_version(None, None).is_err());
    for bad in [
        "../other",
        "1.2.3/other",
        "1.2.",
        "1.2",
        "1.2.3.4",
        "1.2.3\n",
    ] {
        assert!(release_version(Some(bad), None).is_err());
        assert!(release_version(None, Some(bad)).is_err());
    }
}

#[cfg(unix)]
#[test]
fn linux_includes_the_udev_rule_at_the_documented_path() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let target = fixture();
    let binary = target.0.join("release/configurator");
    fs::write(&binary, b"linux binary")?;
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o755))?;
    let path = build(
        &crate::root(),
        &target.0,
        "2.3.4",
        "linux",
        "x86_64",
        &mut run,
    )?;
    assert_eq!(
        path.file_name().unwrap(),
        "KeyHoarder-2.3.4-linux-x86_64.tar.gz"
    );
    run(Command::new("tar")
        .arg("-xzf")
        .arg(path)
        .current_dir(&target.0))?;
    let folder = target.0.join(NAME);
    let exe = folder.join(NAME);
    assert_ne!(fs::metadata(&exe)?.permissions().mode() & 0o111, 0);
    assert_eq!(fs::read(exe)?, fs::read(binary)?);
    assert_eq!(
        fs::read(folder.join(RULE))?,
        fs::read(crate::root().join(RULE))?
    );
    assert!(fs::read_to_string(folder.join("docs/linux.md"))?.contains(RULE));
    Ok(())
}

#[test]
fn windows_includes_executable_and_licences() -> Result<()> {
    let target = fixture();
    let exe = target.0.join("release/configurator.exe");
    fs::write(&exe, b"windows binary")?;
    let mut checked = false;
    let path = build(
        &crate::root(),
        &target.0,
        "2.3.4",
        "windows",
        "x86_64",
        &mut |command| {
            let args = command.get_args().collect::<Vec<_>>();
            if command.get_program() == "llvm-readobj" {
                assert!(!checked);
                checked = true;
                assert_eq!(args[0], "--coff-imports");
                assert_eq!(args[1], exe.as_os_str());
                return Ok("  Name: KERNEL32.dll\n  Name: HID.DLL\n".into());
            }
            assert!(checked);
            assert!(Path::new(command.get_program()).ends_with("System32/tar.exe"));
            assert_eq!(
                args,
                ["-a", "-cf", "KeyHoarder-2.3.4-windows-x86_64.zip", NAME]
            );
            if cfg!(windows) {
                run(command)
            } else {
                run(Command::new("zip")
                    .current_dir(command.get_current_dir().unwrap())
                    .arg("-qr")
                    .args(&args[2..]))
            }
        },
    )?;
    assert_eq!(
        path.file_name().unwrap(),
        "KeyHoarder-2.3.4-windows-x86_64.zip"
    );
    if cfg!(windows) {
        run(Command::new("tar.exe")
            .current_dir(&target.0)
            .arg("-xf")
            .arg(path))?;
    } else {
        run(Command::new("unzip")
            .current_dir(&target.0)
            .arg("-q")
            .arg(path))?;
    }
    let folder = target.0.join(NAME);
    assert_eq!(fs::read(folder.join("KeyHoarder.exe"))?, b"windows binary");
    for file in ["COPYING", "OFL.txt", "icons.md"] {
        assert!(!fs::read(folder.join(file))?.is_empty());
    }
    Ok(())
}

#[test]
fn windows_rejects_dynamic_runtime_or_unrecognised_imports() {
    for name in [
        "VCRUNTIME140.dll",
        "VCRUNTIME140_1.dll",
        "msvcp140.dll",
        "api-ms-win-crt-string-l1-1-0.dll",
        "ucrtbase.dll",
    ] {
        let imports = format!("  Name: kernel32.dll\n  Name: {name}\n");
        let error = check_windows_runtime(&imports).unwrap_err();
        assert!(error.to_string().contains("static Visual C"));
    }
    let error = check_windows_runtime("").unwrap_err();
    assert!(error.to_string().contains("verify Windows"));
}

#[test]
fn macos_bundle_verifies_architectures_and_signs_before_packaging() -> Result<()> {
    let target = fixture();
    let arm = target.0.join("aarch64-apple-darwin/release");
    let out = arm.join("build/configurator/hash/out");
    fs::create_dir_all(&out)?;
    fs::write(out.join("icon.png"), b"png")?;
    let mut calls = Vec::new();
    let path = build(
        &crate::root(),
        &target.0,
        "2.3.4",
        "macos",
        "aarch64",
        &mut |command| {
            let tool = command.get_program().to_str().unwrap();
            let args = command.get_args().collect::<Vec<_>>();
            match calls.len() {
                0 => {
                    assert_eq!(args[0], "-create");
                    assert_eq!(Path::new(args[1]), arm.join("configurator"));
                    assert!(
                        Path::new(args[2]).ends_with("x86_64-apple-darwin/release/configurator")
                    );
                    assert_eq!(args[3], "-output");
                    assert!(
                        Path::new(args[4]).ends_with("KeyHoarder.app/Contents/MacOS/KeyHoarder")
                    );
                }
                1 => assert_eq!(args[1..], ["-verify_arch", "arm64", "x86_64"]),
                2 => assert_eq!(args[..4], ["--force", "--sign", "-", "--timestamp=none"]),
                3 => assert_eq!(args[..2], ["--verify", "--strict"]),
                4 => {
                    assert_eq!(args[..3], ["-c", "-k", "--keepParent"]);
                    let contents = Path::new(args[3]).join("Contents");
                    let plist = fs::read_to_string(contents.join("Info.plist"))?;
                    assert!(plist.contains("com.keyhoarder.configurator"));
                    assert!(plist.contains("NSBluetoothAlwaysUsageDescription"));
                    assert_eq!(plist.matches("<string>2.3.4</string>").count(), 2);
                    let resources = contents.join("Resources");
                    assert!(resources.join("COPYING").is_file());
                    assert_eq!(
                        fs::read(resources.join("KeyHoarder.icns"))?,
                        b"icns\0\0\0\x13ic08\0\0\0\x0bpng"
                    );
                    fs::write(args[4], b"simulated archive")?;
                }
                _ => panic!("unexpected packaging command"),
            }
            calls.push(tool.to_owned());
            Ok(String::new())
        },
    )?;
    assert_eq!(calls, ["lipo", "lipo", "codesign", "codesign", "ditto"]);
    assert_eq!(
        path.file_name().unwrap(),
        "KeyHoarder-2.3.4-macos-universal.zip"
    );
    Ok(())
}
