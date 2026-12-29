fn main() {
    println!("cargo:rerun-if-changed=../../boards/defy-half/layout.x");
    if std::env::var("TARGET").as_deref() == Ok("thumbv6m-none-eabi") {
        println!("cargo:rerun-if-changed=../../boards/defy-half/dock.x");
        println!(
            "cargo:rustc-link-arg-bin=dock-guest=-T{}/../../boards/defy-half/dock.x",
            env!("CARGO_MANIFEST_DIR")
        );
        for bin in ["half-layout", "half-budget"] {
            println!(
                "cargo:rustc-link-arg-bin={bin}=-T{}/../../boards/defy-half/layout.x",
                env!("CARGO_MANIFEST_DIR")
            );
        }
    }
}
