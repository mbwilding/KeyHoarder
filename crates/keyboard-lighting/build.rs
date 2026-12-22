fn main() {
    println!("cargo::rustc-check-cfg=cfg(has_animations)");
    if keyboards::BOARD.features.animations {
        println!("cargo::rustc-cfg=has_animations");
    }
}
