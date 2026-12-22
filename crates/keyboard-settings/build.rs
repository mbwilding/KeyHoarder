#[path = "src/support.rs"]
mod support;

fn main() {
    let board = support::Support::for_board(&keyboards::BOARD);
    let all_boards = std::env::var("CARGO_CFG_TARGET_OS").unwrap() != "none";
    for (name, supported) in [
        ("caps_word", board.caps_word),
        ("chords", board.chords),
        ("multi", board.multi),
        ("mouse", board.mouse),
        ("lighting", board.lighting),
        ("animations", board.animations),
        ("underglow", board.underglow),
        ("wireless_lighting", board.wireless_lighting),
        ("wireless_underglow", board.wireless_underglow),
        ("battery", board.battery),
        ("wireless", board.wireless),
    ] {
        println!("cargo::rustc-check-cfg=cfg(settings_{name})");
        if all_boards || supported {
            println!("cargo::rustc-cfg=settings_{name}");
        }
    }
}
