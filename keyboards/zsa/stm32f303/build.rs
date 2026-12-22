fn main() {
    println!("cargo::rustc-check-cfg=cfg(moonlander)");
    if env!("CARGO_PKG_NAME") == "zsa-moonlander" {
        println!("cargo::rustc-cfg=moonlander");
    }
    if std::env::var("TARGET").as_deref() != Ok("thumbv7em-none-eabihf") {
        return;
    }
    println!("cargo::rerun-if-changed=memory.x");
    println!("cargo::rustc-link-search={}", env!("CARGO_MANIFEST_DIR"));
    println!("cargo::rustc-link-arg=--nmagic");
    println!("cargo::rustc-link-arg=-Tlink.x");
}
