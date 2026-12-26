use std::{env, path::PathBuf};

fn main() {
    println!("cargo::rustc-check-cfg=cfg(packaged_firmware)");
    println!("cargo::rerun-if-env-changed=KEYHOARDER_WEB_FIRMWARE");
    let Some(dir) = env::var_os("KEYHOARDER_WEB_FIRMWARE") else {
        return;
    };
    let dir = PathBuf::from(dir)
        .canonicalize()
        .expect("firmware directory");
    let release = firmware_manifest::Manifest::verify_directory(&dir).expect("verified firmware");
    for name in release.files() {
        println!("cargo::rerun-if-changed={}", dir.join(name).display());
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    std::fs::copy(dir.join("manifest.json"), out.join("manifest.json")).unwrap();
    println!("cargo::rustc-cfg=packaged_firmware");
}
