fn main() {
    println!("cargo:rerun-if-changed=layout/layout.x");
    if std::env::var("TARGET").as_deref() == Ok("thumbv6m-none-eabi") {
        for bin in ["half-layout", "half-budget"] {
            println!(
                "cargo:rustc-link-arg-bin={bin}=-T{}/layout/layout.x",
                env!("CARGO_MANIFEST_DIR")
            );
        }
    }
}
