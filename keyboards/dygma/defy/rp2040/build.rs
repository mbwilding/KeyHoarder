fn main() {
    println!("cargo:rerun-if-changed=layout/layout.x");
    if std::env::var("TARGET").as_deref() == Ok("thumbv6m-none-eabi") {
        println!(
            "cargo:rustc-link-arg-bin=half-layout=-T{}/layout/layout.x",
            env!("CARGO_MANIFEST_DIR")
        );
    }
}
