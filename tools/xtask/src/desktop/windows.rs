use super::{NAME, Result, Run};
use std::{fs, path::Path, process::Command};

pub(super) const LICENCES: [(&str, &[u8]); 3] = [
    ("COPYING", include_bytes!("../../../../COPYING")),
    (
        "FONT_LICENCE",
        include_bytes!("../../../../apps/configurator/assets/fonts/OFL.txt"),
    ),
    (
        "ICON_LICENCE",
        include_bytes!("../../../../apps/configurator/assets/icons/README.md"),
    ),
];

pub(super) fn package(target: &Path, archive: &Path, run: &mut Run<'_>) -> Result<()> {
    let exe = target.join("release").join(format!("{NAME}.exe"));
    let info = run(Command::new("llvm-readobj")
        .args(["--coff-imports", "--coff-resources"])
        .arg(&exe))?;
    check_windows_runtime(&info)?;
    if !info.contains("Format: COFF-x86-64") {
        return Err("Expected an x86_64 Windows executable".into());
    }
    if !info.contains("Type: ICON (ID 3)") || !info.contains("Type: GROUP_ICON (ID 14)") {
        return Err("Missing embedded Windows application icon".into());
    }
    if !info.contains("Type: RCDATA (ID 10)") {
        return Err("Missing embedded Windows licence resources".into());
    }
    let bytes = fs::read(exe)?;
    for (name, licence) in LICENCES {
        if !info.contains(&format!("Name: {name} ["))
            || !bytes.windows(licence.len()).any(|part| part == licence)
        {
            return Err(format!("Missing or outdated Windows licence resource {name}").into());
        }
    }
    fs::write(archive, bytes)?;
    Ok(())
}

pub(super) fn check_windows_runtime(imports: &str) -> Result<()> {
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
