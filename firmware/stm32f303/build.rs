use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo::rustc-check-cfg=cfg(has_audio)");
    if keyboards::BOARD.features.audio {
        println!("cargo::rustc-cfg=has_audio");
    }
    if env::var("TARGET").as_deref() != Ok("thumbv7em-none-eabihf") {
        return;
    }
    let board = keyboards::BOARD;
    let firmware = board
        .firmware
        .iter()
        .find(|f| f.package == env!("CARGO_PKG_NAME") && f.board == "stm32f303")
        .expect("KEYBOARD must declare an STM32F303 controller");
    for (name, enabled) in [
        ("rom-dfu", cfg!(feature = "rom-dfu")),
        ("ignition", cfg!(feature = "ignition")),
        ("expander-a7-high", cfg!(feature = "expander-a7-high")),
    ] {
        assert_eq!(
            enabled,
            firmware.features.contains(&name),
            "feature {name} must match keyboard.toml"
        );
    }
    let script = match (cfg!(feature = "rom-dfu"), cfg!(feature = "ignition")) {
        (true, false) => "rom-dfu.x",
        (false, true) => "ignition.x",
        _ => panic!("select exactly one STM32F303 bootloader"),
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::copy(script, out.join("memory.x")).unwrap();
    println!("cargo::rerun-if-changed={script}");
    println!("cargo::rustc-link-search={}", out.display());
    println!("cargo::rustc-link-arg=--nmagic");
    println!("cargo::rustc-link-arg=-Tlink.x");
}
