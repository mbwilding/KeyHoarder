use std::{env, fs, path::PathBuf};

fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("..");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let routes = fs::read_to_string(root.join("interrupts.x"))
        .unwrap()
        .replace(".text 0x1000 ", ".text 0x400000 ");
    fs::write(out.join("routes.x"), routes).unwrap();
    let link = root.join("link.x");
    for bin in ["startup", "settings"] {
        println!("cargo::rustc-link-arg-bin={bin}=-T{}", link.display());
    }
    println!(
        "cargo::rustc-link-arg-bin=routes=-T{}",
        out.join("routes.x").display()
    );
    println!("cargo::rerun-if-changed=../link.x");
    println!("cargo::rerun-if-changed=../interrupts.x");
    println!("cargo::rerun-if-env-changed=TRIAL_DIR");
    println!("cargo::rerun-if-env-changed=TRIAL_SYMBOLS");
}
