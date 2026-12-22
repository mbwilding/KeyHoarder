use sha2::{Digest, Sha256};
use std::{env, fmt::Write, fs, path::PathBuf};

fn main() {
    println!("cargo::rerun-if-env-changed=KEYHOARDER_WEB_FIRMWARE");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut list = String::from("static IMAGES: &[Asset] = &[");
    let mut bundle = Sha256::new();
    if let Some(dir) = env::var_os("KEYHOARDER_WEB_FIRMWARE") {
        let dir = PathBuf::from(dir);
        let sums = dir.join("SHA256SUMS");
        println!("cargo::rerun-if-changed={}", sums.display());
        let sums = fs::read_to_string(sums).expect("run cargo xtask web-firmware first");
        for artifact in keyboards::install_artifacts() {
            let name = format!("{artifact}.bin");
            let path = dir.join(&name);
            println!("cargo::rerun-if-changed={}", path.display());
            let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{} {e}", path.display()));
            let sha256 = Sha256::digest(&bytes);
            let mut expected = String::new();
            for b in sha256 {
                write!(expected, "{b:02x}").unwrap();
            }
            write!(expected, "  {name}").unwrap();
            assert!(
                sums.lines().any(|line| line == expected),
                "Wrong firmware digest for {name}"
            );
            bundle.update(expected.as_bytes());
            writeln!(
                list,
                "Asset {{ name: {name:?}, size: {}, sha256: {:?} }},",
                bytes.len(),
                sha256.as_slice()
            )
            .unwrap();
        }
    }
    list.push_str("];");
    writeln!(
        list,
        "pub(crate) const BUNDLE: [u8;32] = {:?};",
        bundle.finalize().as_slice()
    )
    .unwrap();
    fs::write(out.join("images.rs"), list).unwrap();
}
