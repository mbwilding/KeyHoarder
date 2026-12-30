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
fn linux_appdir_has_a_launcher_matching_the_window_icon_and_bundled_rules() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let target = fixture();
    let binary = target.0.join("release/KeyHoarder");
    fs::write(&binary, b"linux binary")?;
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o755))?;
    let out = target.0.join("release/build/configurator/hash/out");
    fs::create_dir_all(&out)?;
    fs::write(out.join("icon.png"), b"png")?;
    let folder = target.0.join("AppDir");
    linux::appdir(&crate::root(), &target.0, &folder, "2.3.4")?;
    let exe = folder.join("AppRun");
    assert_ne!(fs::metadata(&exe)?.permissions().mode() & 0o111, 0);
    assert_eq!(fs::read(exe)?, fs::read(binary)?);
    assert_eq!(fs::read(folder.join(".DirIcon"))?, b"png");
    assert_eq!(fs::read(folder.join("KeyHoarder.png"))?, b"png");
    let desktop = fs::read_to_string(folder.join("KeyHoarder.desktop"))?;
    for line in [
        "Icon=KeyHoarder",
        "Exec=KeyHoarder",
        "StartupWMClass=KeyHoarder",
        "X-AppImage-Version=2.3.4",
    ] {
        assert!(desktop.lines().any(|entry| entry == line));
    }
    let rule = "packaging/linux/70-keyhoarder.rules";
    assert_eq!(fs::read(folder.join(rule))?, udev::rules()?.as_bytes());
    assert!(fs::read_to_string(folder.join("docs/linux.md"))?.contains(rule));
    for file in ["COPYING", "OFL.txt", "icons.md"] {
        assert!(!fs::read(folder.join(file))?.is_empty());
    }

    let error = build(
        &crate::root(),
        &target.0,
        "2.3.4",
        "linux",
        "x86_64",
        &mut |command| {
            if command.get_program() == "curl" {
                fs::write(command.get_args().last().unwrap(), b"wrong runtime")?;
            }
            Ok(String::new())
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("checksum mismatch"));
    assert_eq!(fs::read_dir(target.0.join("desktop"))?.count(), 0);
    Ok(())
}

const WINDOWS_RESOURCES: &str = "Format: COFF-x86-64
Name: KERNEL32.dll
Name: HID.DLL
Type: ICON (ID 3) [
Type: GROUP_ICON (ID 14) [
Type: RCDATA (ID 10) [
Name: COPYING [
Name: FONT_LICENCE [
Name: ICON_LICENCE [";

fn windows_executable() -> Vec<u8> {
    let mut binary = b"windows binary".to_vec();
    for (_, licence) in windows::LICENCES {
        binary.extend_from_slice(licence);
    }
    binary
}

#[test]
fn windows_packages_one_executable_with_icon_and_licences() -> Result<()> {
    let target = fixture();
    let exe = target.0.join("release/KeyHoarder.exe");
    let binary = windows_executable();
    fs::write(&exe, &binary)?;
    let mut checked = false;
    let path = build(
        &crate::root(),
        &target.0,
        "2.3.4",
        "windows",
        "x86_64",
        &mut |command| {
            assert_eq!(command.get_program(), "llvm-readobj");
            assert!(!checked);
            checked = true;
            let args = command.get_args().collect::<Vec<_>>();
            assert_eq!(args[..2], ["--coff-imports", "--coff-resources"]);
            assert_eq!(args[2], exe.as_os_str());
            Ok(WINDOWS_RESOURCES.into())
        },
    )?;
    assert!(checked);
    assert_eq!(
        path.file_name().unwrap(),
        "KeyHoarder-2.3.4-windows-x86_64.exe"
    );
    assert_eq!(fs::read(path)?, binary);
    assert_eq!(fs::read_dir(target.0.join("desktop"))?.count(), 1);
    Ok(())
}

#[test]
fn windows_rejects_missing_or_stale_embedded_resources() -> Result<()> {
    let target = fixture();
    let exe = target.0.join("release/KeyHoarder.exe");
    let out = target.0.join("package.exe");
    let mut binary = windows_executable();
    fs::write(&exe, &binary)?;
    for missing in [
        "COFF-x86-64",
        "ICON (ID 3)",
        "GROUP_ICON",
        "RCDATA",
        "COPYING",
        "FONT_LICENCE",
        "ICON_LICENCE",
    ] {
        let result = windows::package(&target.0, &out, &mut |_| {
            Ok(WINDOWS_RESOURCES.replace(missing, ""))
        });
        assert!(result.is_err(), "missing {missing}");
        assert!(!out.exists());
    }
    binary.pop();
    fs::write(exe, binary)?;
    let error =
        windows::package(&target.0, &out, &mut |_| Ok(WINDOWS_RESOURCES.into())).unwrap_err();
    assert!(error.to_string().contains("ICON_LICENCE"));
    assert!(!out.exists());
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
        let error = windows::check_windows_runtime(&imports).unwrap_err();
        assert!(error.to_string().contains("static Visual C"));
    }
    let error = windows::check_windows_runtime("").unwrap_err();
    assert!(error.to_string().contains("verify Windows"));
}

#[cfg(unix)]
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
                    assert_eq!(Path::new(args[1]), arm.join("KeyHoarder"));
                    assert!(Path::new(args[2]).ends_with("x86_64-apple-darwin/release/KeyHoarder"));
                    assert_eq!(args[3], "-output");
                    assert!(
                        Path::new(args[4]).ends_with("KeyHoarder.app/Contents/MacOS/KeyHoarder")
                    );
                }
                1 => assert_eq!(args[1..], ["-verify_arch", "arm64", "x86_64"]),
                2 => assert_eq!(args[..4], ["--force", "--sign", "-", "--timestamp=none"]),
                3 => assert_eq!(args[..2], ["--verify", "--strict"]),
                4 => assert_eq!(args[..2], ["-a", "C"]),
                5 => {
                    assert_eq!(
                        args[..8],
                        [
                            "create",
                            "-fs",
                            "HFS+",
                            "-format",
                            "UDZO",
                            "-volname",
                            NAME,
                            "-srcfolder"
                        ]
                    );
                    let volume = Path::new(args[8]);
                    assert_eq!(
                        fs::read_link(volume.join("Applications"))?,
                        Path::new("/Applications")
                    );
                    let contents = volume.join("KeyHoarder.app/Contents");
                    let agent = fs::read_to_string(
                        contents
                            .join("Library/LaunchAgents/com.keyhoarder.configurator.login.plist"),
                    )?;
                    assert!(agent.contains("Contents/MacOS/KeyHoarder"));
                    assert!(agent.contains("<string>--login</string>"));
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
                    assert_eq!(
                        fs::read(volume.join(".VolumeIcon.icns"))?,
                        fs::read(resources.join("KeyHoarder.icns"))?
                    );
                    fs::write(args[9], b"simulated disk image")?;
                }
                6 => {
                    assert_eq!(args[0], "verify");
                    assert_eq!(fs::read(args[1])?, b"simulated disk image");
                }
                _ => panic!("unexpected packaging command"),
            }
            calls.push(tool.to_owned());
            Ok(String::new())
        },
    )?;
    assert_eq!(
        calls,
        [
            "lipo", "lipo", "codesign", "codesign", "SetFile", "hdiutil", "hdiutil"
        ]
    );
    assert_eq!(
        path.file_name().unwrap(),
        "KeyHoarder-2.3.4-macos-universal.dmg"
    );
    Ok(())
}

#[test]
fn only_supported_devices_and_required_loaders_get_access() {
    use keyboards::InstallDriver;
    let generated = udev::rules().unwrap();
    for slot in 1..=5 {
        assert!(generated.contains(&format!(r#"ENV{{HID_NAME}}=="Corne Mini {slot}""#)));
    }
    for board in keyboards::ALL {
        let id = format!(
            r#"ATTRS{{idVendor}}=="{:04x}", ATTRS{{idProduct}}=="{:04x}""#,
            board.usb_vendor, board.usb_product
        );
        assert_eq!(generated.contains(&id), !board.firmware.is_empty());
    }
    let shared: Vec<_> = generated
        .lines()
        .filter(|line| line.contains("1209"))
        .collect();
    assert_eq!(
        shared.len(),
        keyboards::usb_candidates((0x1209, 0x0009)).count()
    );
    assert!(
        shared.iter().any(|rule| rule.contains(
            r#"ATTRS{manufacturer}=="Foostan", ATTRS{product}=="Corne Mini", ENV{ID_USB_INTERFACE_NUM}=="01""#
        ))
    );
    for target in firmware_installer::targets() {
        let (vendor, product) = target.loader();
        let id = format!(r#"ATTR{{idVendor}}=="{vendor:04x}", ATTR{{idProduct}}=="{product:04x}""#);
        assert_eq!(
            generated.contains(&id),
            target.profile.driver != InstallDriver::FocusUf2
        );
    }
    assert!(generated.contains("Dygma Defy 1\""));
    assert!(generated.contains("Dygma Defy 5\""));
    assert!(!generated.contains("Dygma Defy 6\""));
}
