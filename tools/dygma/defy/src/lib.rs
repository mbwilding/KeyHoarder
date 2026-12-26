#![forbid(unsafe_code)]
pub mod scanner;

use firmware_tools::sha256;
use std::{env, fs, io, path::PathBuf};

fn directory(path: Option<std::ffi::OsString>) -> io::Result<PathBuf> {
    path.map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput,
            "Set DEFY_TEST_DATA to an absolute path containing the required firmware files (docs/harness.md)"))
}

pub fn file(name: &str) -> io::Result<PathBuf> {
    Ok(directory(env::var_os("DEFY_TEST_DATA"))?.join(name))
}

fn verified(bytes: Vec<u8>) -> io::Result<Vec<u8>> {
    if sha256(&bytes) != "ce6512eb2eea0f8669357e074ebb335ee3dc1698445ce0db55a467012924f25d" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Expected the Defy 2.6.0 keyscanner.bin in DEFY_TEST_DATA",
        ));
    }
    Ok(bytes)
}

pub fn scanner() -> io::Result<Vec<u8>> {
    let path = file("keyscanner.bin")?;
    verified(
        fs::read(&path)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_or_relative_paths() {
        for path in [None, Some("".into()), Some("somewhere".into())] {
            assert_eq!(
                directory(path).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
        let path = env::temp_dir();
        assert_eq!(directory(Some(path.clone().into())).unwrap(), path);
    }

    #[test]
    fn rejects_a_different_scanner_of_the_same_size() {
        assert_eq!(
            verified(vec![0; 220_928]).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}
