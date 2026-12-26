use dygma_half_loader::backup;
use std::{env, fs};

fn main() -> Result<(), String> {
    let paths = env::args_os().skip(1).collect::<Vec<_>>();
    let [reference, left, right] = paths.as_slice() else {
        return Err("Expected a 2.6.0 keyscanner.bin and separate left and right captures".into());
    };
    if fs::canonicalize(left)
        .ok()
        .is_some_and(|path| Some(path) == fs::canonicalize(right).ok())
    {
        return Err("Expected separate left and right captures".into());
    }
    let reference = fs::read(reference).map_err(|e| format!("Reading reference failed ({e})"))?;
    for (name, path) in [("Left", left), ("Right", right)] {
        let bytes = fs::read(path).map_err(|e| format!("{name} capture read failed ({e})"))?;
        backup::verify(&bytes, &reference)
            .map_err(|e| format!("{name} verification failed ({e:?})"))?;
        println!(
            "{name} matches all {} package bytes and the final 256 bytes are erased",
            reference.len()
        );
    }
    Ok(())
}
