fn main() {
    if std::env::var("TARGET").as_deref() != Ok("thumbv7em-none-eabihf") {
        return;
    }
    println!("cargo::rerun-if-changed=../../boards/neuron-wireless/memory.x");
    println!(
        "cargo::rustc-link-search={}/../../boards/neuron-wireless",
        env!("CARGO_MANIFEST_DIR")
    );
    println!("cargo::rustc-link-arg=--nmagic");
    println!("cargo::rustc-link-arg=-Tlink.x");
}
