use sha2::{Digest, Sha256};
use std::{env, fmt::Write, fs, path::PathBuf};

fn main() {
    println!("cargo::rerun-if-env-changed=KEYHOARDER_WEB_FIRMWARE");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut list = String::from("static IMAGES: &[(&str, &[u8])] = &[");
    let mut bundle = Sha256::new();
    if let Some(dir) = env::var_os("KEYHOARDER_WEB_FIRMWARE") {
        let dir = PathBuf::from(dir);
        let sums = dir.join("SHA256SUMS");
        println!("cargo::rerun-if-changed={}", sums.display());
        let sums = fs::read_to_string(sums).expect("run cargo xtask web-firmware first");
        let mut add = |name: &str| {
            let path = dir.join(name);
            println!("cargo::rerun-if-changed={}", path.display());
            let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{} {e}", path.display()));
            let mut expected = String::new();
            for b in Sha256::digest(&bytes) {
                write!(expected, "{b:02x}").unwrap();
            }
            write!(expected, "  {name}").unwrap();
            assert!(
                sums.lines().any(|line| line == expected),
                "Wrong firmware digest for {name}"
            );
            bundle.update(expected.as_bytes());
            fs::write(out.join(name), bytes).unwrap();
            writeln!(
                list,
                "({name:?}, include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{name}\"))),"
            )
            .unwrap();
        };
        for f in keyboards::ALL.iter().flat_map(|k| k.firmware) {
            if let Some(install) = f.first_install {
                add(&format!("{}.bin", f.artifact));
                if install.driver == keyboards::InstallDriver::FocusN2 {
                    add(&format!("{}-scanner.bin", f.artifact));
                }
            }
        }
    }
    list.push_str("];");
    writeln!(
        list,
        "const BUNDLE:[u8;32]={:?};",
        bundle.finalize().as_slice()
    )
    .unwrap();
    fs::write(out.join("images.rs"), list).unwrap();
}
