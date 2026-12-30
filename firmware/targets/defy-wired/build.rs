use dygma_device::defy::wired::{FLASH, SETTINGS_OFFSET};
use std::{env, fs, path::PathBuf};

fn main() {
    if env::var("TARGET").as_deref() != Ok("thumbv6m-none-eabi") {
        return;
    }
    assert!(
        keyboards::BOARD
            .firmware
            .iter()
            .any(|f| f.controller == keyboards::Controller::NeuronWired),
        "KEYBOARD must declare a Wired Neuron"
    );
    let script = include_str!("../../boards/neuron-wired/memory.x")
        .replace("@BASE@", &format!("{FLASH:#x}"))
        .replace("@START@", &format!("{:#x}", FLASH + 256))
        .replace("@LENGTH@", &format!("{:#x}", SETTINGS_OFFSET - 256));
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("memory.x"), script).unwrap();
    println!("cargo::rustc-link-search={}", out.display());
    println!("cargo::rustc-link-arg=--nmagic");
    println!("cargo::rustc-link-arg=-Tlink.x");
}
