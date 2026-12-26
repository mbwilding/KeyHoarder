#![forbid(unsafe_code)]
mod board;
mod cpu;
mod loader;
mod matrix;
mod monitor;
mod rf_boot;
mod rf_peer;
mod rf_replies;
mod stock;
mod wired;
use defy_tools::{file, scanner};
use std::{
    env,
    path::{Path, PathBuf},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        return Err("expected a replay suite".into());
    };
    let loader = || file("ks_bootloader_1.0.0.uf2");
    match command.as_str() {
        "rf-boot" => rf_boot::replay(
            &rf_boot::firmware(&file("rf_bootloader_1.0.0.hex")?),
            &scanner()?,
        ),
        "rf-replies" => rf_replies::replay(&scanner()?),
        "rf-peer" => rf_peer::run(rest),
        "monitor" if rest.len() == 1 => monitor::main(Path::new(&rest[0]), &loader()?),
        "cold-cable" if rest.len() == 1 => monitor::cold_cable(
            Path::new(&rest[0]),
            &loader::loader_image(&loader()?),
            "dock",
        ),
        "wired" if rest.len() == 4 => wired::replay(
            Path::new(&rest[0]),
            Path::new(&rest[1]),
            Path::new(&rest[2]),
            Path::new(&rest[3]),
        ),
        "service-loader" if rest.len() >= 2 => loader::service_loader(
            Path::new(&rest[0]),
            &rest[1..].iter().map(PathBuf::from).collect::<Vec<_>>(),
        ),
        _ => return Err("unknown suite or invalid arguments".into()),
    }
    Ok(())
}
