use std::{env, fs, path::PathBuf};

fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let script = if env::var_os("CARGO_FEATURE_IRQ_REPLAY").is_some() {
        "interrupts.x"
    } else {
        "link.x"
    };
    println!(
        "cargo::rustc-link-arg=-T{}",
        root.join("..").join(script).display()
    );
    println!("cargo::rerun-if-changed=../{script}");
    println!("cargo::rerun-if-env-changed=CONNECTION_TEMPLATE");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("public-template.txt");
    match env::var_os("CONNECTION_TEMPLATE") {
        Some(path) if env::var_os("CARGO_FEATURE_BAZECOR_TEMPLATE").is_some() => {
            fs::copy(&path, &out).expect("CONNECTION_TEMPLATE");
            println!("cargo::rerun-if-changed={}", PathBuf::from(path).display());
        }
        _ => fs::write(&out, "").unwrap(),
    }
}
