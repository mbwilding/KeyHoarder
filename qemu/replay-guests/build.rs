fn main() {
    if std::env::var("TARGET").as_deref() != Ok("thumbv7em-none-eabihf") {
        return;
    }
    // The included Neuron SPIS driver also builds with radio-trial outside this guest.
    println!(
        r#"cargo::rustc-check-cfg=cfg(feature, values("radio-trial", "rf-controller", "powered-dock"))"#
    );
    let board = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../firmware/boards/neuron-wireless");
    println!(
        "cargo::rerun-if-changed={}",
        board.join("memory.x").display()
    );
    println!("cargo::rustc-link-search={}", board.display());
    println!("cargo::rustc-link-arg=--nmagic");
    println!("cargo::rustc-link-arg=-Tlink.x");
}
