#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// The window and taskbar icon: the executable's own icon resource on Windows, the same picture
/// as a PNG elsewhere. build.rs draws both.
#[cfg(not(target_arch = "wasm32"))]
fn set_icon() {
    #[cfg(windows)]
    rune::set_app_icon_resource(1);
    #[cfg(not(windows))]
    let _ = rune::set_app_icon(&include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"))[..]);
}

fn main() {
    #[cfg(target_os = "linux")]
    rune::set_app_id("com.keyhoarder.configurator");
    #[cfg(not(target_arch = "wasm32"))]
    set_icon();
    configurator::start();
}
