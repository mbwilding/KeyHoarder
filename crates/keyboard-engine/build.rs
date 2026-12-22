fn main() {
    println!("cargo::rustc-check-cfg=cfg(has_audio)");
    if keyboards::BOARD.features.audio {
        println!("cargo::rustc-cfg=has_audio");
    }
    println!("cargo::rustc-check-cfg=cfg(has_caps_word)");
    if keyboards::BOARD.features.caps_word
        || std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("none")
    {
        println!("cargo::rustc-cfg=has_caps_word");
    }
}
