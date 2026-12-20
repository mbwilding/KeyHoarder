fn main() {
    println!("cargo::rustc-check-cfg=cfg(has_battery)");
    if keyboards::BOARD.features.battery {
        println!("cargo::rustc-cfg=has_battery");
    }
}
