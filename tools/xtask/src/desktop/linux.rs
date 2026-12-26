use super::{NAME, Result, Run, icon, licences};
use std::{
    fs, io,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::Command,
};

const RUNTIME: &str =
    "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64";
const SHA256: &str = "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d";
const ID: &str = "com.keyhoarder.configurator";

fn link(app: &Path, path: &str, alias: &str) -> Result<()> {
    symlink(path, app.join(alias))?;
    Ok(())
}

pub(super) fn appdir(root: &Path, target: &Path, app: &Path, version: &str) -> Result<()> {
    licences(root, app)?;
    for path in ["packaging/linux/70-keyhoarder.rules", "docs/linux.md"] {
        let file = app.join(path);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::copy(root.join(path), file)?;
    }
    fs::create_dir_all(app.join("usr/bin"))?;
    fs::copy(
        target.join("release/configurator"),
        app.join("usr/bin/keyhoarder"),
    )?;
    link(app, "usr/bin/keyhoarder", "AppRun")?;

    let icons = "usr/share/icons/hicolor/256x256/apps";
    fs::create_dir_all(app.join(icons))?;
    let png = format!("{icons}/{ID}.png");
    fs::write(app.join(&png), icon(&target.join("release/build"))?)?;
    link(app, &png, &format!("{ID}.png"))?;
    link(app, &png, ".DirIcon")?;

    let desktop = format!("usr/share/applications/{ID}.desktop");
    fs::create_dir_all(app.join("usr/share/applications"))?;
    fs::write(
        app.join(&desktop),
        format!(
            "[Desktop Entry]
Type=Application
Name={NAME}
Comment=Configure your keyboard and update its firmware
Exec=keyhoarder
Icon={ID}
Terminal=false
Categories=Settings;HardwareSettings;
StartupWMClass={ID}
X-AppImage-Version={version}
"
        ),
    )?;
    link(app, &desktop, &format!("{ID}.desktop"))?;
    Ok(())
}

pub(super) fn package(
    root: &Path,
    target: &Path,
    work: &Path,
    output: &Path,
    version: &str,
    run: &mut Run<'_>,
) -> Result<()> {
    let app = work.join("AppDir");
    appdir(root, target, &app, version)?;
    run(Command::new("desktop-file-validate").arg(app.join(format!("{ID}.desktop"))))?;
    run(Command::new("curl")
        .args(["-fsSL", "--retry", "3", RUNTIME, "-o"])
        .arg(output))?;
    if firmware_manifest::digest(&fs::read(output)?) != SHA256 {
        return Err("AppImage runtime checksum mismatch".into());
    }

    let payload = work.join("payload.squashfs");
    run(Command::new("mksquashfs")
        .arg(app)
        .arg(&payload)
        .args([
            "-noappend",
            "-all-root",
            "-no-xattrs",
            "-no-progress",
            "-mkfs-time",
            "0",
            "-all-time",
            "0",
        ])
        .env_remove("SOURCE_DATE_EPOCH"))?;
    let mut image = fs::OpenOptions::new().append(true).open(output)?;
    io::copy(&mut fs::File::open(payload)?, &mut image)?;
    image.set_permissions(fs::Permissions::from_mode(0o755))?;
    Ok(())
}
