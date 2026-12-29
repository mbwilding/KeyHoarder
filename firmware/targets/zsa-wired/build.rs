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
        .find(|f| f.controller.mcu() == keyboards::Mcu::Stm32f303cc)
        .expect("KEYBOARD must declare an STM32F303 controller");
    for (name, enabled) in [
        ("rom-dfu", cfg!(feature = "rom-dfu")),
        ("ignition", cfg!(feature = "ignition")),
        ("expander-a7-high", cfg!(feature = "expander-a7-high")),
    ] {
        assert_eq!(
            enabled,
            firmware.features().contains(&name),
            "feature {name} must match keyboard.toml"
        );
    }
    let start = keyboards::zsa_stm32f303::application(firmware.controller.loader())
        .expect("select an STM32F303 bootloader");
    let length = keyboards::zsa_stm32f303::SETTINGS - start;
    let script = include_str!("../../boards/zsa-stm32f303/memory.x")
        .replace("@APPLICATION@", &format!("{start:#x}"))
        .replace("@LENGTH@", &format!("{length:#x}"));
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("memory.x"), script).unwrap();
    println!("cargo::rustc-link-search={}", out.display());
    println!("cargo::rustc-link-arg=--nmagic");
    println!("cargo::rustc-link-arg=-Tlink.x");
}
