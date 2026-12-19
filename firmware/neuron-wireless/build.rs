fn main() {
    if std::env::var("TARGET").as_deref() != Ok("thumbv7em-none-eabihf") {
        return;
    }
    println!("cargo::rerun-if-changed=memory.x");
    if std::env::var_os("CARGO_FEATURE_FIRST_SAVE").is_some() {
        println!("cargo::rerun-if-env-changed=DEFY_SETTINGS_PIN");
        let pin = std::env::var_os("DEFY_SETTINGS_PIN").map(|path| {
            let path = std::path::PathBuf::from(path);
            assert!(path.is_absolute());
            println!("cargo::rerun-if-changed={}", path.display());
            let data = std::fs::read(path).expect("cannot read profile pin");
            assert_eq!(data.len(), 32);
            data
        });
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        std::fs::write(out.join("profile.pin"), pin.unwrap_or_default()).unwrap();
    }
    println!("cargo::rustc-link-search={}", env!("CARGO_MANIFEST_DIR"));
    println!("cargo::rustc-link-arg=--nmagic");
    println!("cargo::rustc-link-arg=-Tlink.x");
}
