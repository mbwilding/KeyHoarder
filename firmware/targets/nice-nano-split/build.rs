use keyboards::{BOARD, Shield, nice_nano::*};
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rustc-check-cfg=cfg(corne_6col)");
    if env::var("TARGET").as_deref() != Ok("thumbv7em-none-eabihf") {
        return;
    }
    let side = if cfg!(feature = "left") {
        "left"
    } else {
        "right"
    };
    let profile = BOARD
        .firmware
        .iter()
        .find(|f| f.nice_nano() && f.board == side)
        .expect("KEYBOARD must declare this nice!nano half");
    if profile.shield == Some(Shield::Corne6) {
        println!("cargo:rustc-cfg=corne_6col");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("memory.x"), format!(
        "MEMORY {{\n FLASH : ORIGIN = {APPLICATION:#x}, LENGTH = {:#x}\n RAM : ORIGIN = {RAM:#x}, LENGTH = {:#x}\n}}\n",
        SETTINGS - APPLICATION, RAM_END - RAM
    )).unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rustc-link-arg=--nmagic");
    println!("cargo:rustc-link-arg=-Tlink.x");
}
