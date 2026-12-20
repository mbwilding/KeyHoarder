# Configurator

The Rune configurator for the Rust keyboard firmware, for the desktop and the browser. It follows the Bazecor screens and workflows. Bazecor is the visual reference only: its palette values are reused, and none of its code or assets.

It talks only the [HID configuration protocol](../../docs/config-protocol.md). There is no Focus and no serial port. Edits apply on the keyboard at once and last until it restarts. **Save changes** writes them to flash. **Discard changes** writes back the settings as the app last read them clean or saved, as live edits; it cannot know about unsaved edits made before it connected.

## Screens

| Screen | What it does |
| --- | --- |
| Keyboard Manager | Connect, disconnect, read the settings again, see the device, both halves and the event log |
| Layout Editor | Ten layers, the keyboard drawn from its manifest, rename, copy and clear a layer or restore its factory layer, switch the keyboard to a layer. The selected key shows its five actions (tap, hold, tap then hold, double tap, double tap then hold) above the picker; choose one, then pick what it does. A hold that is a modifier or a layer shift is stored as a tap-hold key code, anything more as a multi-action entry (a Superkey in the firmware, up to 70) that the app allocates and frees. Drag a key onto another to swap what they send and their colours. The Combos tab lists the combos: choose one to mark its keys, click keys to add or remove them and click its result to pick what it does. The Colours tab of the picker holds the palette and paint tools: click keys or underglow LEDs to paint them, fill all keys or a strip, and change a palette entry with a colour picker, a hex field and, on RGBW boards, a white level |
| Live | The keyboard as it is used: held keys light up and the legends follow the active layer. It changes no setting. On the simulated keyboard, click a key to hold it. Here and in the Layout Editor each key is tinted and outlined in the colour its layer's colour map gives its LED; the Layout Editor also draws the underglow |
| Macro Editor | Opened from a key: the Macros tab of the picker makes a macro for the selected key or opens the one it runs. Step timeline, typed text, delays, picked keys, move, change and delete steps, memory meter, run on the keyboard |
| Settings | Every scalar the firmware reports, default layer, LED effect, battery and radio, key scan interval, backup and restore |
| Firmware Update | Shows the running firmware and installs an application image chosen from disk through the loader: top left key, checks, erase, write, CRC32, start, then a settings comparison. Web Serial in the browser |

The key picker has tabs for keys and shortcuts, layers and modifiers (layer shift, move, one shot, and tap-hold where a key's actions are not shown), macros, media and LED, mouse and wireless. Tabs follow the `[features]` of the keyboard manifest.

A backup is the firmware settings record, the same file [`neuron-flash --backup`](../../docs/neuron-flash.md) writes. Restoring applies it as live edits and reads everything back; nothing reaches flash until it is saved.

## Structure

```
src/
  model/    settings as the editors see them: key codes, macros, Superkeys, combos, scalar labels
  device/   moving bytes: simulated keyboard, hidraw worker thread, WebHID
  app/      State, the request queue, loading and every edit
  ui/       theme, components (controls, surface, nav, keyboard, picker) and one module per page
```

The app queues encoded requests on a `Port`. Replies come back in order through a continuation, so the same logic runs over the hidraw thread, WebHID and the inline simulated keyboard. The simulated keyboard runs the firmware's own `keyboard_settings::Model`, so every request goes through the real protocol handler.

The keyboard drawing comes from the [`keyboards`](../../docs/keyboards.md) registry, matched on the vendor and model the device reports. An unknown keyboard falls back to a plain matrix grid.

## Run

```sh
cargo run
```

Press **Connect keyboard**, or **Use a simulated keyboard** to try every screen without hardware. Desktop device access is hidraw on Linux and needs read and write access to the keyboard's configuration interface.

### Browser

Use Chrome or Edge. `localhost` counts as a secure context for WebHID.

```sh
cargo web serve
```

Open <http://localhost:8000/>. `cargo web build` writes the page to `target/web`. The [Pages workflow](../../.github/workflows/pages.yml) runs that build on each push to `main` that touches the app, the shared crates or a keyboard, and publishes it to GitHub Pages at `https://mbwilding.github.io/keyboard/`; it can also be started by hand. It has not run: Pages must first be enabled for the repository with GitHub Actions as the source, which GitHub offers for a private repository only on a paid plan. The build runs wasm-bindgen as a library, so no CLI install is needed. The Nix shell provides the `wasm32-unknown-unknown` target.

## Checks

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo clippy --lib --target wasm32-unknown-unknown -- -D warnings
cargo test -- --ignored attached --nocapture
```

The tests drive the views with pointer events against the simulated keyboard and read the results back from its settings. The last command reads every setting from an attached keyboard through the desktop transport. It sends no write, save or loader request.

Snapshots render without a window:

```sh
cargo run -- --list-scenes
cargo run -- --snap layout.png --scene layout --settle --size 1360x900 --scale 1
```

The Nix shell puts the window system and Vulkan libraries on `LD_LIBRARY_PATH`, which the window and the snapshots both need on NixOS.

A debug build can also be driven in its real window through Rune's inspect socket, newline delimited JSON-RPC on a Unix socket:

```sh
cargo run -- --inspect-socket /tmp/configurator.sock --inspect-background
```

`find` looks an element up by `key` or `text`, `input` with `{"key": "connect-keyboard"}` taps it, `wait` blocks on a key, a text or `{"idle": true}` and `snap` writes the window to a PNG. Element keys are the ones the tests click, such as `nav/Layout`, `layer/9`, `key/17`, `pick/5` and `save`.

## Rune

The application icon is drawn by `build.rs` into a PNG and a multi size `.ico`. On Windows the `.ico` is embedded as icon resource 1 with `embed-resource` and the windows load it through `set_app_icon_resource`; elsewhere `main.rs` passes the PNG to `set_app_icon`. The sidebar draws the same mark in `ui/components/nav.rs` and the web build ships `assets/icon.svg` as its favicon. Change all three together.

Pinned to Rune `daff516`, which needs no `[patch.crates-io]` entries. Every Rune line must name the same revision. The browser build disables Rune's default features and enables `embedded-fonts`, `layer-effects` and `webgl`; without `layer-effects` the web renderer skips every shape, so keys and icons vanish. WebHID needs `--cfg=web_sys_unstable_apis`, which `.cargo/config.toml` sets for wasm32.
