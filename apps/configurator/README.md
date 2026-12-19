# Configurator

The Rune configurator for the Rust keyboard firmware, for the desktop and the browser. Bazecor is the visual reference only. Its palette values are reused, and none of its code or assets.

This is the browser access spike from the [plan](../../PLAN.md#shared-configurator-and-device-support). It does not use Focus or serial for editing.

* **Keyboard.** WebHID opens the vendor collection on usage page `0xFF00`, report ID 5. Browsers block the keyboard, mouse and consumer collections but allow this one. Layer Lens reports arrive on it from the current firmware, and settings edits will use the same channel once the HID configuration protocol exists.
* **Loader.** Web Serial opens the N2 loader port and sends one read only CRC compare. That proves the browser can drive the loader used for flashing. Enter the loader first. No erase or write is sent.

## Run in the browser

Use Chrome or Edge. `localhost` counts as a secure context for WebHID and Web Serial.

```sh
cargo web serve
```

Open <http://localhost:8000/>, press **Connect keyboard** and pick the DEFY. `cargo web build` writes the page to `target/web` without serving it. The build runs wasm-bindgen as a library, so no CLI install is needed.

## Desktop and tests

```sh
cargo run
cargo test
cargo clippy --all-targets -- -D warnings
cargo clippy --lib --target wasm32-unknown-unknown -- -D warnings
```

The desktop build renders the same views. Device access there comes later through hidapi and a serial port.

## Rune

Scaffolded with `rune new` and pinned to Rune `fce063c`, the revision daw uses. Keep the `[patch.crates-io]` list aligned with that revision's root `Cargo.toml`. The browser build disables Rune's default features and enables `embedded-fonts` and `webgl`. WebHID and Web Serial need `--cfg=web_sys_unstable_apis`, which `.cargo/config.toml` sets for wasm32.
