use super::{NAME, Result, Run, icon, licences};
use std::{env, fs, os::unix::fs::symlink, path::Path, process::Command};

fn icns(build: &Path) -> Result<Vec<u8>> {
    let png = icon(build)?;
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

pub(super) fn package(
    root: &Path,
    target: &Path,
    work: &Path,
    archive: &Path,
    version: &str,
    run: &mut Run<'_>,
) -> Result<()> {
    let volume = work.join("volume");
    let app = volume.join(format!("{NAME}.app"));
    let contents = app.join("Contents");
    let executable = contents.join("MacOS").join(NAME);
    fs::create_dir_all(contents.join("MacOS"))?;
    let agents = contents.join("Library/LaunchAgents");
    fs::create_dir_all(&agents)?;
    fs::write(
        agents.join("com.keyhoarder.configurator.login.plist"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
    <key>Label</key><string>com.keyhoarder.configurator.login</string>
    <key>BundleProgram</key><string>Contents/MacOS/{NAME}</string>
    <key>ProgramArguments</key><array><string>{NAME}</string><string>--login</string></array>
    <key>RunAtLoad</key><true/>
</dict>
</plist>
"#
        ),
    )?;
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
        icns(&arm.join("build"))?,
    )?;
    let minimum = env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "11.0".into());
    fs::write(contents.join("Info.plist"), plist(version, &minimum))?;
    run(Command::new("codesign")
        .args(["--force", "--sign", "-", "--timestamp=none"])
        .arg(&app))?;
    run(Command::new("codesign")
        .args(["--verify", "--strict"])
        .arg(&app))?;
    symlink("/Applications", volume.join("Applications"))?;
    fs::copy(
        resources.join(format!("{NAME}.icns")),
        volume.join(".VolumeIcon.icns"),
    )?;
    run(Command::new("SetFile").args(["-a", "C"]).arg(&volume))?;
    run(Command::new("hdiutil")
        .args([
            "create",
            "-fs",
            "HFS+",
            "-format",
            "UDZO",
            "-volname",
            NAME,
            "-srcfolder",
        ])
        .arg(&volume)
        .arg(archive))?;
    run(Command::new("hdiutil").arg("verify").arg(archive))?;
    Ok(())
}
