use std::env;
fn main() {
    if env::var("TARGET").as_deref() != Ok("thumbv6m-none-eabi") {
        return;
    }
    let board = keyboards::BOARD;
    assert_eq!(
        (board.vendor, board.model),
        ("dygma", "defy-wired"),
        "select KEYBOARD=dygma/defy-wired"
    );
    println!("cargo::rerun-if-changed=memory.x");
    println!("cargo::rustc-link-search={}", env!("CARGO_MANIFEST_DIR"));
    println!("cargo::rustc-link-arg=--nmagic");
    println!("cargo::rustc-link-arg=-Tlink.x");
}
