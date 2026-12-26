# KeyHoarder

[KeyHoarder](https://keyhoarder.com/) runs on desktop and in the browser. The app uses Rune with shared controls and a keycap mark.

Settings use the [USB configuration protocol](../../docs/config-protocol.md). In the browser, the Dygma installer uses Web Serial and the ZSA installer uses WebUSB. Desktop uses serial and USB directly. Defy restore on desktop requires Linux. Stock recovery uses [desktop Bazecor](../../docs/neuron-flash.md#return-to-stock-with-bazecor). Edits apply on the keyboard at once and last until it restarts. **Save changes** writes them to flash. **Discard changes** restores the last saved or loaded values in place. It sends only the changed parts and keeps the selected layer, key and tab. It cannot identify unsaved edits made before connection.

The regular Defy firmware needs USB for configuration. The [Bluetooth configuration trial](../../docs/connection.md#configurator-access) also supports editing and saving over Bluetooth. Keep both halves cabled to the Neuron and leave USB connected for power. Select the paired keyboard in Keyboard Manager. Firmware updates still need USB.

## Workspace

When a keyboard connects, the progress bar advances as its settings arrive. The percentage tracks the bytes received. Reconnecting in the same session skips the transfer if the keyboard reports the same settings. The Configurator still checks the active layer, save status and available battery readings. Keyboard Manager shows a separate bar for each keyboard still loading.

The build discovers [keyboard manifests](../../docs/keyboards.md#add-a-keyboard) automatically. Rebuild after adding a manifest. In **Keyboard Manager → Add virtual**, choose a brand and then a model, or search across brands. Each board has a preview scene such as `foostan/corne-mini`.

Choose **Keyboard Manager → Add virtual → Foostan → Corne Mini Choc** for the 36 key [Corne layout](../../keyboards/foostan/corne-mini/keyboard.toml). The preview follows the five layers of the [KeyboardHoarders Mini ZMK keymap](https://github.com/KeyboardHoarders/zmk-config-cornemini2/blob/HEAD/config/corne.keymap). The six unused outer positions are omitted.

Tap home row letters to type. Hold S or L for Shift, F or J for Ctrl, D or K for Alt, and A or semicolon for Super. The middle left thumb opens NavNum. The middle right thumb taps Tab and holds Symbols. Hold both for System. Select Extra manually to preview the mouse controls. The preview shows the assignments without emulating ZMK timing, chords or device commands.

The [Mini ZMK build](https://github.com/KeyboardHoarders/zmk-config-cornemini2/blob/HEAD/build.yaml) targets separate nice!nano v2 controllers with nice!view displays. Check your hardware before choosing firmware. Virtual edits stay in KeyHoarder. Live configuration and firmware installation are unavailable for this board.

The [ZSA Moonlander Mark I](../../docs/moonlander.md) is available under **Keyboard Manager → Add virtual → ZSA** with all three Oryx default layers. Use [STM32 DFU](../../README.md#zsa-moonlander) to install revision A firmware.

To assign the [Flash key](../../docs/keyboards.md#flash-key), select a physical key and choose **Media & LED → System → Flash (enter bootloader)**. Save your changes before pressing it. Entering the loader pauses typing. Installing an image is a separate step.

The Layout Editor stays open behind Keyboard Manager, Settings and Firmware Update. Select the keyboard name to switch keyboards or choose **Manage keyboards**. The menu is available even with just one keyboard. Select the logo to return to the KeyHoarder home screen without disconnecting. Each session keeps its own edits, active layer and live events. The manager shows the colors of each active layer. A virtual keyboard lasts until you remove it or close the app. Export a backup to keep its edits.

Drag a key to swap its assignment and color with another key. A small movement still selects the key. Once the drag starts, the keycap follows the pointer. The arrows show when you can drop, and the original position previews the key that will move back. Press Escape or release away from a key to cancel.

To swap across layers, hold the mouse button on a key, press a physical layer key and drop on the new layer. You can switch layers before or after you start moving the pointer. The floating key shows its original layer number. You can even swap the same position on two layers.

The lower panel keeps a consistent height across desktop tabs. On tall screens the keyboard and editor stay centered together. On short screens the panel scrolls independently. In Keys & Shortcuts choose QWERTY, Dvorak, Colemak or Workman above the number pad. This changes the picker only. The desktop app remembers the picker layout in the local keyboard-configurator settings folder. The browser uses site storage. Use **Save changes** to keep keyboard edits after a power cycle.

On phones and smaller tablets, pick a key group with **ABC**, **123**, **Fn**, **Nav** or **Pad**. Swipe up in the editor to reach more controls. On a phone in landscape, the keyboard stays beside the editor. The toolbar fits on one row at 720 pixels wide. On narrower screens, Save and Discard share the space beside the battery readings.

In **Colors**, select a palette entry. Drag the sliders or type channel values from 0 to 255. Voyager and Moonlander use RGB (`#RRGGBB`). Defy uses RGBW (`#RRGGBBWW`). On Defy, a six digit code keeps the current white level. Use `#000000ff` for white alone. The swatch previews the combined color. Editing a palette entry changes every layer that uses it.

Choose **HSL** to adjust hue in degrees, saturation and lightness in percent. The white LED remains independent. Switching views leaves the palette unchanged. Drag a slider or the color square to update the keyboard and its preview as you move. Escape restores the starting color. For typed values, press Enter or leave a valid field to apply the edit. Use **Save changes** to keep it after a restart.

**Paint** applies the selected color to the current layer. Each button shows the colors already used by its keys or LEDs. Choose **All keys**, a whole underglow strip or the Neuron, or click an individual key or underglow LED on the keyboard.

Brightness sliders cover all 256 settings from 0 through 255. The [Defy scanner trial](../../docs/defy-halves.md#underglow) caps underglow at 4, so higher values look the same on those halves.

On the Defy, Lighting settings control the wired and wireless idle timeouts. Battery settings control energy saving and True sleep separately. With True sleep enabled, the delay starts when the wireless lights turn off automatically. The controller requests sleep only when at least one half is wireless. The experimental half firmware simulates the lighting response. Physical sleep and wake still need hardware testing.

Choose **System**, **Dark** or **Light** in Keyboard Manager before connecting or under **Settings → Theme**. **System** is the default and follows your device. **Dark** is the original Bazecor look. **Light** pairs the pink and violet gradient with white panels and a lavender background. The app remembers your choice locally and opens older named themes in the corresponding light or dark mode. The theme leaves keyboard LED colors unchanged.

**Lighting** separates wired and wireless controls. Layers change immediately. Both brightness controls default to 255 wired and 128 wireless. **Animation speed** ranges from 25% to 200% for Rainbow wave, Rainbow and Key trail. The [animations flag](../../docs/keyboards.md#lighting) controls the effects and speed setting. Static lighting still supports layer colors, the four solid colors and Off. The Defy needs updated firmware on both halves and the Neuron to adjust animation speed.

**Radio** keeps transmit power as a saved preference. Wireless backups retain both RF power and channel hopping for the planned radio support. Neither value controls the current radio. The wired Defy scanner checks the matrix every millisecond independently of the original keyscan value.

## Screens

| Screen | What it does |
| --- | --- |
| Keyboard Manager | Choose an available keyboard, add a virtual model, check connection details, reload settings or disconnect |
| Layout Editor | Ten layers, the keyboard drawn from its manifest, rename, copy and clear a layer or restore its factory layer, switch the keyboard to a layer. The selected key shows its five actions (tap, hold, tap then hold, double tap, double tap then hold) above the picker; choose one, then pick what it does. A hold that is a modifier or a layer shift is stored as a tap-hold key code, anything more as a multi-action entry (up to 70) that the app allocates and frees. Held keys light up automatically. Selecting a layer switches the keyboard. The editor always follows physical layer changes. Held keys and edits stay live. Keyboard Manager always shows the active layer’s colors. Expand sits beside Settings and Firmware. It hides the editor for a live, read only keyboard view. Press Escape or use the collapse button to restore the editor. The keyboard and underglow scale together to fit the window. Each key is tinted and outlined in the color its layer gives its LED and the underglow follows each half. The preview blends colors between LED centers. Clicking the outline paints one LED at a time. Drag to [swap keys and colors](#workspace) within or across layers. The Chords tab lists the chords: choose one to mark its keys, click keys to add or remove them and click its result to pick what it does. Use **Colors** to edit the palette, paint individual keys or underglow LEDs and fill all keys or a strip |
| Macro editor | Open **Macros → New macro** without selecting a key. **Manage macros** opens existing macros. The keyboard stays visible above the timeline while you add recordings, text, keys, special actions and delays. |
| Settings | Keyboard, Mouse, Lighting, Battery, Radio and Backups follow the keyboard manifest. Keyboard includes the default layer and typing behavior. |
| Firmware Update | Shows the running version and available controller update. Select **Get latest firmware** or **Choose a file** for a Neuron or ZSA USB update. A Defy then offers its halves, and **Update halves only** skips the Neuron. |

The rename field shows the number of UTF-8 bytes used and caps input at the keyboard's limit, currently 12 bytes. Rename, Copy and Clear keep the target layer they opened on. Dropdowns close on focus loss or Escape. Notifications stay above dialogs. The line along the bottom counts down for four seconds, or eight for errors. Hovering restarts the timer and holds it until the pointer leaves.

Open **Layers** to see the factory layers and any layers you have edited. Choose **Show unused layers** to reach the remaining slots. A new Defy starts with Base, Navigation and FKeys. The keyboard still has room for ten layers.

Click the pencil on any row to rename it in place. Press Enter or click the tick to apply the name. The cross cancels the edit. Both leave the list open at the same scroll position. Press Escape or click outside to close it. Only selecting a layer by name switches the typing layer.

Choose Copy on the destination row to pick a source layer. Desktop previews show the current keys and colours, including unsaved edits. Small screens show a list. Choose the bin to disable all keys, make them transparent or restore the factory keys where available. Copy and Clear both preserve the destination colours.

In the macro editor, open the **Macros** dropdown to create a macro, check memory use or clone or delete a particular row. Choose **Back to keys** beside the timeline, select a key and assign the macro under **Macros**. Creating a macro leaves your keys unchanged. Editing a macro affects every key that uses it. Clone it first to make a separate version.

The key picker has tabs for keys and shortcuts, layers and modifiers (layer shift, move, one shot, and tap-hold where a key's actions are not shown), macros, media and LED, mouse and wireless. Tabs follow the `[features]` of the keyboard manifest.

**Media & LED** shows each media action once. Equivalent Bazecor and factory assignments highlight the same control and send the same HID usage. Screen brightness adjusts the host display where supported. LED brightness adjusts the keyboard. Layer colors switches between the saved layer colors and the last manual effect. Solid colors and presets leave the palette intact. Boards with a supported speaker also show audio and music controls.

The same modifier appears as **Super** on Linux, **Win** on Windows and **Cmd** on macOS. Keycaps, the picker and the shortcut bar follow the system running KeyHoarder. Tooltips use the full names. Switching systems leaves the saved key assignments unchanged.

An **R** marks a modifier on the right, as in **R Ctrl**, **R Shift**, **R Alt** and **R Super**. Some host layouts use **R Alt** for AltGr. Shifted numbers and punctuation show their US symbols, so **Shift+1** appears as **!**. Select the key to see the underlying assignment in the picker. A different system input layout can produce different characters.

With `multi = false` or omitted, the picker edits the entire key directly and the action strip is hidden. With `multi = true`, select a gesture in the action strip to edit it. For a tap and hold assignment, the hold appears above the tap. **Multi** means at least one additional gesture is assigned. Select the key to see all five actions.

The action strip keeps the selected key and gesture visible in **Colors** and **Chords**. Click an action to resume editing that key. Keys pressed together share the same chord number on their layer. Hover over a numbered key to see the combinations and results. The number identifies a group, so the keys can be pressed in any order. The default chord window is 30 ms. A saved window takes precedence.

Click the result of a chord to edit it. Pick the main key and modifiers in any order, or use **Type shortcut** and press them together. Check the preview and choose **Apply** once. **Cancel** discards the draft. **Save changes** persists the applied result.

Before saving, KeyHoarder reads back the key assignments and multi-action entries. A mismatch stops the save. Changes made while saving stay pending.

**Meh** holds Ctrl, Alt and Shift together. **Hyper** adds Super, Win or Cmd. Both include Shift, so the keycap shows the chord name once even when the stored base key is Left Shift. A shortcut with another key still shows it, for example **Hyper+A**.

A colored arrow on Firmware or a connected keyboard opens [the available update](../../docs/hosted-firmware.md#firmware-versions) for that controller. Updates are optional. Locally built apps check the published manifest by default. Build with `cargo build -p configurator --no-default-features` or `cargo config-web build --no-default-features` for local files only.

The desktop and web apps offer [Install firmware](../../docs/hosted-firmware.md#choose-firmware) in Keyboard Manager before connection. Select **Get latest firmware** or choose local files. The app detects the restarting Neuron automatically when it has access. If prompted, use **Connect Neuron** to grant access. The Defy Wireless installer reads and verifies the custom layout directly over Focus. After updating both scanners and the Neuron, it automatically restores, saves and verifies supported settings on the same chip. Keep the app or tab open until it finishes. The STM32 Voyager and revision A Moonlander installers verify all exposed flash pages without saving a firmware backup. After restart, select **Connect** for your model to open the editor. The browser requests access to the restarted keyboard separately from the firmware loader.

**Settings → Backups → Restore defaults** applies the [factory layout](../../docs/keyboards.md#factory-layers) for the selected keyboard. Confirm to replace all ten layers, names, lighting, macros, chords, multi actions and keyboard settings, including unsaved edits. The editor returns to the first layer. Choose **Save changes** to keep the defaults or **Discard** to return to the saved setup. The firmware, Bluetooth pairings and app preferences stay in place.

**Settings → Backups** also accepts Bazecor JSON exports for Defy Wireless with a compatible custom keymap. Keep the original export for Bazecor. The [import limits](../../docs/hosted-firmware.md#checks-and-limits) include pairing data and desktop names.

**Settings → Backups** saves the current settings, including unsaved edits, in a TOML file such as `dygma-defy-2026-12-22-21-05-37.toml`. The suggested name uses the local date and time. The file contains the keyboard identity, named settings, layers, key codes and tables. Lighting data follows the keyboard manifest. Only the used portions of macro, chord and multi action tables need storing. KeyHoarder fills trailing defaults during reconstruction.

The file groups settings under headings such as `[settings.tap_hold]`, `[settings.caps_word]` and `[settings.lighting.wired]`. Names carry units where applicable, such as `hold_ms` and `idle_timeout_s`. Caps Word has separate switches for digits and Backspace. Only file input and output depend on TOML. The live editor uses the same Rust settings types as the firmware. Use matching firmware and Configurator builds.

The Mouse picker names movement, clicks and scrolling separately. On a shared key, **Mouse ↑** identifies the direction while leaving the tap visible.

Restoring a backup checks the model, layout, setting ranges and file format before applying live edits. It preserves the keyboard’s original keyscan value and any settings excluded for that model. Choose **Save changes** to keep the edits on restart. The [firmware tool](../../docs/neuron-flash.md) and internal snapshots still use binary settings records.

To check a private backup offline, run `KEYHOARDER_BACKUP=/path/to/backup.toml cargo test -p configurator --lib private_backup_round_trip -- --ignored`. The test loads the matching virtual keyboard, exports it and compares the settings record after loading a second virtual keyboard. The file stays unchanged.

## Structure

```
src/
  model/    settings as the editors see them: key codes, macros, multi-action keys, chords, scalar labels
  device/   moving bytes: simulated keyboard, hidraw worker thread, WebHID and WebUSB
  app/      State, the request queue, loading and every edit
  ui/       theme, components (controls, surface, nav, keyboard, picker) and one module per page
```

The app queues encoded requests on a `Port`. Replies come back in order through a continuation, so the same logic runs over the hidraw thread, WebHID, WebUSB and the inline simulated keyboard. The simulator sizes key and color tables from the selected manifest and uses the firmware’s `keyboard_settings::Model` for the other settings.

The keyboard drawing comes from the [`keyboards`](../../docs/keyboards.md) registry, matched on the vendor and model the device reports. An unknown keyboard falls back to a plain matrix grid.

### Adding a theme

The [Bazecor palettes](src/ui/theme/bazecor.rs) define the colors for each mode. The [shared styles](src/ui/theme/style.rs) apply them to buttons, selected actions, tabs and backgrounds. To add a mode, define its palette, register it in [Theme](src/ui/theme.rs) and give it an [icon](src/ui/components/controls.rs). Keep saved names stable and match the [browser loading screen](assets/web/index.html) to the page colors. Run `cargo test --locked -p configurator theme` to check the picker, saved names and contrast.

## Run

```sh
cargo config-desktop
```

Desktop scans at startup. One keyboard opens directly in the Layout Editor. If several are connected, the app reads them concurrently and shows their previews in Keyboard Manager. Keyboard Manager updates when keyboards are plugged in or removed. A newly attached keyboard opens automatically if it is the only one available. An existing session or open virtual chooser stays in place. **Rescan** remains available if automatic detection fails. **Disconnect** returns to the list without reconnecting automatically. Choose **Add virtual** and select a model to edit without hardware. Desktop device access is hidraw on Linux and needs [read and write access](../../docs/linux.md) to the keyboard's configuration interface.

### Browser

Use Chrome or Edge over HTTPS or localhost. On Android, connect the keyboard directly to a phone with USB host support using a data cable. Tap **Connect USB** and grant access when prompted. Chrome on Android uses [WebUSB](https://developer.chrome.com/docs/capabilities/build-for-webusb) with the keyboard running KeyHoarder. A Bluetooth typing connection cannot carry these settings requests. If the chooser is empty, check that the phone powers the keyboard and recognizes keystrokes. If the keyboard appears but lacks the [bulk interface](../../docs/config-protocol.md#interface), install the latest KeyHoarder firmware on a computer. Physical Android testing is pending.

The browser uses WebHID when available and WebUSB otherwise. Each API has separate device permissions. Use **Connect USB** to grant access to a keyboard. On subsequent visits and when devices connect or disconnect, KeyHoarder checks for keyboards the browser still allows this site to use. It opens each approved keyboard automatically and shows the editor directly for a single match. New or revoked permissions require the chooser again.

```sh
cargo config-web serve
```

Open <http://localhost:8000/>. `cargo config-web build` writes the page, search and sharing metadata, robots.txt and sitemap.xml to `target/web`. The [artwork generator](xtask/src/branding.rs) creates the 1200 × 630 sharing image at `target/web/preview.png` and the Apple touch icon from the [app icon](assets/icon.svg). Check the [local preview](http://localhost:8000/preview.png) while the server is running.

The [Release workflow](../../.github/workflows/release.yml) runs that build on each push to `main` that touches the app, the shared crates or a keyboard, and publishes it to [keyhoarder.com](https://keyhoarder.com/) through GitHub Pages. You can also start it manually. The build runs wasm-bindgen as a library, so no CLI install is needed. The Nix shell provides the `wasm32-unknown-unknown` target.

## Checks

```sh
cargo test -p configurator
cargo clippy -p configurator --all-targets -- -D warnings
cargo clippy -p configurator --lib --target wasm32-unknown-unknown -- -D warnings
cargo test -p configurator -- --ignored attached --nocapture
```

The tests drive the views with pointer events against the simulated keyboard and read the results back from its settings. The last command reads every setting from an attached keyboard through the desktop transport. It sends no write, save or loader request.

### Screenshots

```sh
cargo xtask screenshots
```

The [screenshot task](examples/screenshots.rs) writes one 1360 × 900 PNG per [scene](src/lib.rs) to `docs/images/` at the repository root. It uses Dark mode, the virtual Dygma Defy and fresh preferences. It also captures the welcome screen, keyboard lists and installer. Firmware progress is simulated. No physical keyboard or open window is needed.

Running the command again replaces matching PNGs and leaves other files alone. To list scenes or capture one at a different size, run the desktop renderer directly.

```sh
cargo config-desktop --list-scenes
cargo config-desktop --snap layout.png --scene layout --settle --size 1360x900 --scale 1
```

The Nix shell puts the window system and Vulkan libraries on `LD_LIBRARY_PATH`, which the window and the snapshots both need on NixOS.

A debug build can also be driven in its real window through Rune's inspect socket, newline delimited JSON-RPC on a Unix socket:

```sh
cargo config-desktop --inspect-socket /tmp/configurator.sock --inspect-background
```

`find` looks an element up by `key` or `text`, `input` with `{"key": "connect-keyboard"}` taps it, `wait` blocks on a key, a text or `{"idle": true}` and `snap` writes the window to a PNG. Element keys are the ones the tests click, such as `nav/Layout`, `layer/9`, `key/17`, `pick/5` and `save`.

## Rune

Edit [icon.svg](assets/icon.svg) to change the desktop window icon, the seven sizes in the Windows `.ico`, the favicon, touch icon and sharing preview. Windows loads the embedded executable icon as resource 1. The [navigation bar](src/ui/components/nav.rs) and Keyboard Manager draw the mark with the current theme gradient. Run `cargo config-web build` to regenerate the site in `target/web`.

Pinned to Rune `daff516`, which needs no `[patch.crates-io]` entries. Every Rune line must name the same revision. The browser build disables Rune's default features and enables `embedded-fonts`, `layer-effects` and `webgl`; without `layer-effects` the web renderer skips every shape, so keys and icons vanish. WebHID and WebUSB need `--cfg=web_sys_unstable_apis`, which `.cargo/config.toml` sets for wasm32.


Battery indicators, settings and key actions appear only for keyboards declaring `battery = true` in their manifest. Battery models must support [HID battery updates](../../docs/config-protocol.md#battery-events). KeyHoarder subscribes and reads the initial battery state before completing the connection. Split keyboards such as the Defy show a battery icon for each half. Other keyboards with a battery show one icon. The fill changes from red through amber to green. A dash means no reading. Hover over the icon or open Battery settings for the exact percentage. The Voyager skips battery requests entirely. Radio controls use the separate `wireless` flag.
