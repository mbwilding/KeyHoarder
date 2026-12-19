use std::{env, path::PathBuf};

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
}
