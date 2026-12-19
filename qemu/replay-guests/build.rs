fn main() {
    if std::env::var("TARGET").as_deref() != Ok("thumbv7em-none-eabihf") {
        return;
    }
    let board = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../keyboards/dygma/defy/neuron-wireless");
    println!(
        "cargo::rerun-if-changed={}",
        board.join("memory.x").display()
    );
    println!("cargo::rustc-link-search={}", board.display());
    println!("cargo::rustc-link-arg=--nmagic");
    println!("cargo::rustc-link-arg=-Tlink.x");
}
