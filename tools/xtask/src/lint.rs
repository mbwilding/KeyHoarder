use crate::Result;
use std::{fs, path::Path};

fn sources(dir: &Path, found: &mut Vec<std::path::PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            sources(&path, found)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
    Ok(())
}

pub fn target_os(root: &Path) -> Result<()> {
    let mut files = Vec::new();
    sources(&root.join("crates"), &mut files)?;
    files.sort();
    let mut count = 0;
    for file in files {
        for (index, line) in fs::read_to_string(&file)?.lines().enumerate() {
            if line.contains("target_os") {
                count += 1;
                let name = file.strip_prefix(root).unwrap_or(&file);
                println!("{}:{}: {}", name.display(), index + 1, line.trim());
            }
        }
    }
    if count != 0 {
        return Err(
            format!("{count} target_os gates in shared crates. Use Cargo features.").into(),
        );
    }
    println!("No target_os gates in shared crates.");
    Ok(())
}
