# Keyboards

Every keyboard lives in `keyboards/<vendor>/<model>/`. Its `keyboard.toml` manifest is the single description that the firmware build, the tools and [KeyHoarder](../apps/configurator/README.md) share.

Start with the [minimal wired fixture](../fixtures/keyboards/example/wired/keyboard.toml) for one matrix without lighting, the [Corne Mini (36 keys)](../keyboards/foostan/corne-mini-36/keyboard.toml) for a split keyboard with USB and Bluetooth or the [Voyager Classic](../keyboards/zsa/voyager-classic/keyboard.toml) for a complete STM32 example.

## Manifest

Keep setup instructions and source references in the device guide. In `keyboard.toml`, put identity and USB first, then the matrix, features, firmware, geometry, lighting and factory layers. Omit unused sections. Keep one physical key per line and align the two halves of split keymaps with a wider gap.

Set `keyboard.flash_instructions` to one short sentence explaining how to enter the loader. KeyHoarder shows it on Firmware Update. The instruction does not enable installation support.

```toml
schema = 1

[keyboard]
vendor = "dygma"
model = "defy-wireless"
device_model = "defy"
display_name = "Dygma Defy Wireless"
flash_instructions = "Tap the top left key on the left half."

[usb]
vendor_id = 0x35ef
product_id = 0x0012
manufacturer = "Dygma"

[matrix]
rows = 5
columns = 16

[features]
animations = true
audio = false
battery = true
bluetooth = true
caps_word = true
chords = true
lighting = true
macros = true
mouse = true
multi = true
rf = true
split = true

[[firmware]]
board = "neuron-wireless"
controller = "neuron-wireless"
artifact = "dygma-defy-neuron-wireless"

[firmware.first_install]
driver = "focus-n2"
hardware = "Defy-wireless"
loader_usb = [0x35ef, 0x0013]
description = "Wireless Neuron and both halves. Works by cable, wirelessly and docked."

[layout]
keys = [
  { at = [0, 0], x = 0.0, y = 0.6 },
  { at = [4, 3], x = 5.45, y = 4.78, w = 1.4, r = 15.0 },
]
```

* `vendor` and `model` match the directory names. Use `device_model` if a directory move needs to preserve an existing ID in device reports and backups. Defy Wireless keeps `defy` this way.
* List previous device model IDs under `[keyboard]` with `aliases = [{ model = "old" }, { model = "old-usb", usb_only = true }]`. The latter disables battery and Bluetooth controls for the older USB firmware. Aliases must be unique within a vendor. Set `demo = true` on at most one manifest to choose the welcome screen preview.
* `name` defaults to the brand and device model in title case. The brand comes from `vendor`. A matching uppercase first word in the USB manufacturer preserves acronyms such as ZSA. The Configurator uses `display_name` when set and otherwise uses `name`. The Corne uses `name = "Corne Mini"` for USB and Bluetooth, with `display_name = "Corne Mini (36 keys)"` in the picker.
* `[usb]` holds the vendor ID, product ID and manufacturer string. Both [Moonlander](https://github.com/zsa/qmk_firmware/blob/677f1bb8272a2ae591e95acde14afbc52b7c42fb/keyboards/zsa/moonlander/reva/keyboard.json) and [Voyager Classic](https://github.com/zsa/qmk_firmware/blob/677f1bb8272a2ae591e95acde14afbc52b7c42fb/keyboards/zsa/voyager/keyboard.json) use `ZSA Technology Labs` and `0x3297`. Their product IDs differ. The [USB runtime](../crates/usb-composite/src/lib.rs) uses `name` as the product string. Builds with `ble-config` omit a matching manufacturer prefix.
* `[features]` says which editors and picker tabs KeyHoarder offers. List every feature alphabetically as `true` or `false`. The build checks the list. Set `caps_word = true` to include the key, engine and four settings. Caps Word starts off until enabled in Preferences. With `false`, the firmware omits the state and settings, and the Configurator hides the key and section. The `multi` flag enables the gesture strip and tap and hold settings. Without it, selecting an assignment replaces the whole key. The `chords` and `mouse` flags each control both the picker tab and its settings.
* Set `rf`, `bluetooth`, `battery` and `split` independently. The registry derives wireless lighting support from RF or Bluetooth. The flags describe capabilities. Actual transport drivers belong in the controller package. The shared S140 driver includes the [Bluetooth configuration service](config-protocol.md#interface) by default. Each Bluetooth host controller must advertise the service to pass the firmware release check. On split keyboards, only the controller that connects to the computer or phone needs the service.
* Set `audio = true` only for a controller with a supported speaker. The Moonlander revision A drives PA4 and PA5. Other boards omit the sound driver, music state and audio controls. Host media keys work independently.
* Each `[[firmware]]` entry describes one controller image. `board` is the reported name or half, `controller` selects a hardware profile and `shield` selects an optional PCB. The [registry](../crates/hardware-profiles) supplies the Cargo package, compilation target and features. Remove the former `package`, `target` and `features` fields from firmware entries when migrating a local manifest.
* To reuse a sibling model’s layout, set `layout_from` at the top of the file. The [wired Defy](../keyboards/dygma/defy-wired/keyboard.toml) uses `layout_from = "defy-wireless"`. At build time, `bluetooth = false` clears Bluetooth slot and clear actions, including those in multi actions and `battery = false` clears `Battery`. These are the only two automatic exclusions. They apply to factory keys and leave saved layouts alone. See the [Defy defaults](devices/dygma/defy.md#default-layout).
* Use `unassigned` for other keys to leave blank. It accepts a mix of names and numeric codes, for example `unassigned = ["Bluetooth", "Battery", "OSL(1)", 0x4300]`. Unknown names fail the build.
* Set `experimental = true` under `[keyboard]` to show the Experimental badge. Use `display_name` for a Configurator label that differs from the advertised USB or Bluetooth name.
* Optional `[firmware.first_install]` enables the [browser installer](architecture.md#firmware-and-installers). The hardware profile selects the driver. An explicit `driver` must match it. Use `focus-n2` for the compatible Wireless Neuron and sealed scanner build, `focus-uf2` for the experimental wired Defy with manual UF2 copying, or `stm32-dfu` for STM32F303 with the loader selected by the controller. Set `hardware` to the stock Focus model or stock USB product string, `loader_usb` to the loader vendor and product IDs, and `description` to the revision guidance for the picker. The two values in `loader_usb` are the USB vendor ID and product ID reported in bootloader mode. These can differ from the IDs in `[usb]` during normal use. The RP2040 ROM bootloader uses `2e8a:0003` on many boards, so those IDs alone cannot identify a Wired Neuron. Every target needs its own compatible build. New loader protocols require a driver in [firmware-installer](../installers/src/lib.rs).
* `[layout]` describes the physical keys. `at` is the matrix row and column, so the key's index in a layer is `row * columns + column`. `x` and `y` are the top left corner in key units, `w` and `h` the size (1 by default) and `r` a clockwise rotation in degrees about the key's centre. Matrix positions without a key are simply absent.

### Mirrored layouts

Set `mirror = true` in `[layout]` and list only the left keys. Use an even number of matrix columns. Each key at column `c` gets a partner at `columns - 1 - c` in the same row. Specify both `led` and `right_led` for lit keys so the wiring order can differ between halves. Factory layers still describe the full matrix.

The [manifest parser](../crates/keyboard-manifest/src/lib.rs) measures the innermost edge after rotation, inset and rounding using the same [keycap geometry](../crates/keycap-geometry/src/lib.rs) as KeyHoarder. It places the mirror axis half a key unit beyond that edge. This leaves one key unit between the thumb clusters on the Defy, Moonlander, Voyager Classic and Corne Mini. Rotation, shaped outlines and legend angles reflect across the axis. A mirrored underglow strip uses the same axis automatically.

```toml
[shapes]
thumb-lower-1 = [[0.40, 0.92], [1.31, 0.92], [1.36, 0.01], [0.00, 0.00]]

[layout]
mirror = true
keys = [
  { at = [4, 7], x = 2.97, y = 5.15, w = 1.36, h = 0.92, shape = "thumb-lower-1", led = 34, right_led = 69 },
]
```

For asymmetric layouts, list both sides and use `flip = true` to reflect individual shapes. Outline points start at the top left of the key box and include half the space to neighbouring keys. In `[legend_angles]`, give each shape's label rotation in degrees clockwise relative to the key. Flipping the shape reverses the angle. The Defy positions and thumb outlines were measured from Bazecor 1.14.0 at 66 px per key unit.

### Lighting

Set `lighting = true` under `[features]` to enable the lighting editor and firmware output. Setting it to `false` disables both. Rebuild KeyHoarder and the relevant firmware after changing the flag. For the Defy this includes the scanner images.

Set `animations = true` alongside `lighting = true` for Rainbow Wave, Rainbow, Key trail and the speed slider. Layer changes always take effect immediately. Without animations, layer colours, solid colours and Off remain available. The key to cycle effects skips disabled modes. Pairing and battery status indicators use the board's separate status display. The Defy and both ZSA boards enable animations. The Corne Mini enables Bluetooth and battery readings. Set `battery_settings = false` on boards that report battery levels without adjustable sleep or power saving.

`LayerColors` switches between layer colours and the last manual effect. The first switch selects Rainbow Wave when available or a solid colour otherwise. `SolidColor`, `HueDown`, `HueUp`, `LayerRed`, `LayerGreen` and `LayerBlue` change the current light output without editing the layer palette. Under `[leds]`, `presets` takes three RGB triples in red, green and blue order. See the [Voyager Classic manifest](../keyboards/zsa/voyager-classic/keyboard.toml). `LedDim` and `LedBright` change each brightness level by 17 on the 0 to 255 scale. These keys do not save to flash.

Under [settings](settings-store.md#record), separate brightness controls for underglow require strips. The wireless profile requires wireless lighting. Turning lighting off removes the palette, colour and mode sections and all lighting settings. You can retain the wiring and factory colours so the controller can shut down existing LED drivers. For an STM32 board without LEDs, keep `switch` on each key and omit `led`, `right_led`, `rgb`, `[leds]` and `[layers.colors]`.

`[leds]` describes what a layer's color map addresses. The map has `count` entries, one per LED, and each entry picks a palette color. A key names its LED with `led` in its layout entry. `strips` are the LEDs under no key. `palette` is the factory palette as `#rrggbb`, or `#rrggbbww` to drive a white LED too. Set `white = true` for RGBW LEDs; without it KeyHoarder offers red, green and blue only and writes the white level as zero.

```toml
[layout]
keys = [
  { at = [0, 0], x = 0.00, y = 0.61, led = 0 },
]

[leds]
count = 178
palette = ["#000000ff", "#ff0000", "#0055ff"]
white = true

[[leds.strips]]
name = "Left underglow"
first = 70
count = 53
segments = [[5.29, 10.49, 5.71, 10.32]]
```

For a closed strip, list one LED centre per entry in `outline`, in wiring order. Use `bends` to add points between LEDs. Each entry gives the preceding LED's offset within the strip, then the point's `x` and `y` coordinates. Use `mirror = { first = 70 }` to reflect the strip starting at LED 70.

For individual lines, give `segments` exactly `count` entries of the form `[x1, y1, x2, y2]` in key units. Omit geometry for LEDs with no position on the drawing.

The Defy numbers follow the stock color map: 0 to 34 are the left keys in matrix order, 35 to 69 the right keys mirrored, 70 to 122 and 123 to 175 the underglow and 176 to 177 the Neuron. An LED outside `count`, used twice or shared between a key and a strip is a build error.

### Controller profiles

| Controller | Board | MCU | Shield |
| --- | --- | --- | --- |
| `nice-nano-v2` | `left` and `right` | nRF52840 | `corne-5col` or `corne-6col` |
| `neuron-wired` | `neuron-wired` | RP2040 | Integrated |
| `neuron-wireless` | `neuron-wireless` | nRF52833 | Integrated |
| `stm32f303-rom-dfu` | `stm32f303` | STM32F303CC | Integrated |
| `stm32f303-ignition` | `stm32f303` | STM32F303CC | Integrated |

Use one manifest for both halves of a Corne. The [36 key model](../keyboards/foostan/corne-mini-36/keyboard.toml) and [42 key build fixture](../fixtures/keyboards/example/corne-42/keyboard.toml) use the same firmware. Both keep a logical 4 × 12 matrix. The smaller shield leaves the outer column on each half empty. Both use columns 3 through 8 for the thumbs. Set `split`, `bluetooth` and `battery` to true. The nice!nano profile selects the paired UF2 installer automatically.

```toml
[[firmware]]
board = "left"
controller = "nice-nano-v2"
shield = "corne-5col"
artifact = "foostan-corne-mini-36-left"

[[firmware]]
board = "right"
controller = "nice-nano-v2"
shield = "corne-5col"
artifact = "foostan-corne-mini-36-right"
```

For a [nice!view display](devices/foostan/corne-mini-36.md#optional-niceview-displays), add these fields to the existing `[[firmware]]` entry for each half with a screen. Leave both fields out on halves without a screen. Keep the same matrix shield.

```toml
display = "nice-view"
display_mode = "dark"
```

Dark mode shows light text on a black background and is the default when you omit `display_mode`. Set `display_mode = "light"` for black text on a white background. The [42 key fixture](../fixtures/keyboards/example/corne-42/keyboard.toml) uses dark on the left and light on the right. The build rejects a mode without a display or a display on an incompatible controller.

Run `cargo xtask firmware foostan/corne-mini-36` to build both halves using the manifest. Flash each half you changed.

For an existing controller and shield, add only the new manifest and device guide. For new hardware, follow the [hardware boundaries](architecture.md#hardware-boundaries) and register the combination before publishing images.

### STM32F303 wiring

The Moonlander and Voyager Classic list `switch = [row, column]` and `rgb = [red, green, blue]` on each left key. These are local switch coordinates and zero based PWM channels. The registry mirrors both fields and orders them by LED index. The shared STM32 scanner offsets the right row by six and reverses the seven columns. Each half has its own LED driver. Key counts come from the expanded layout. Without strips, the LED count defaults to the number of keys with an LED.

The [STM32F303 controller](../firmware/targets/zsa-wired) is available to any vendor with this hardware. Check the 8 MHz crystal, USB on PA11 and PA12, six left row outputs on PB10 through PB15, and inputs on PA0 through PA3, PA6, PA7 and PB0. The right MCP23018 at `0x20` and IS31FL3731 drivers at `0x74` and `0x77` use I²C1 on PB6 and PB7. The first half of the key LED indices belongs to the left side. This driver supports key LEDs only.

```toml
[[firmware]]
board = "stm32f303"
controller = "stm32f303-rom-dfu"
artifact = "example-split"
```

Older manifests can still use `moonlander` and `voyager-classic`. The `stm32f303-rom-dfu` profile uses ROM DFU at `0x08000000` and holds expander A7 high. The `stm32f303-ignition` profile uses Ignition at `0x08002000` with PA9 and PA8 for entry and holds A7 low. Both reserve two settings slots at `0x0801C000..0x08020000`. Confirm the wiring and loader before selecting a profile.

The build isolates shared package outputs in `target/controllers/<artifact>` and publishes each ELF at `target/<target>/release/<artifact>`. The [Voyager Classic](../keyboards/zsa/voyager-classic/keyboard.toml) and [Moonlander](../keyboards/zsa/moonlander/keyboard.toml) use different loader profiles. Their installation tools are specific to those devices.

### Overlay key

Use `Overlay` in a layout or a multi action entry. A dedicated key switches all desktop views off or restores their previous settings. To keep the current tap action, assign `Overlay` only to **Hold**. Releasing the key leaves the views in their new state. The controller resolves gestures before sending the [Overlay event](config-protocol.md) to the desktop app.

The [key names](../crates/hid-reports/src/names.rs) reserve `0xef00..=0xefff` for desktop actions. `Overlay` is `0xef00`. Keep the full code when storing multi actions. Board preview codes start at `0xf00d` and cannot use this range.

### Flash key

Assign `Bootloader` (`0xf00c`) on a key or one of its tap and hold actions. KeyHoarder calls it **Flash (enter bootloader)**. The factory Voyager Classic and Moonlander layouts place it at the top right of the third layer. The Defy has no default binding. Existing saved layouts retain their assignments.

Save edits before pressing Flash. The USB runtime accepts a fresh wired press and keeps its origin while a gesture resolves. A held key cannot repeat entry. USB session changes clear pending requests. The key requests the controller loader only. It does not install an image or select a half for recovery.

* Defy builds with `n2-reboot` use the existing [N2 checks and request page](devices/dygma/defy/memory.md). The host installer still uses its own confirmation sequence.
* The [Voyager Classic](devices/zsa/voyager-classic.md#firmware-crate) uses its Ignition loader. Update the firmware before trying the key.
* The [Moonlander](devices/zsa/moonlander.md) revision A enters the STM32 ROM loader on reset after a Flash key press.

For a new board, enable `usb-composite/loader-key`, supply the cabled matrix to `Events::wired_sample` before each scan and implement `Platform::enter_loader_from_key` if entry differs from the existing loader service. Virtual keyboards store the assignment without rebooting.

### Factory layers

Each `[[layers]]` entry is one factory layer. Write one line per matrix row in increasing column order. List only the physical switches in `layout.keys`, including their mirrors. The same rule applies to colour grids. Use `No` for an unassigned switch. Full matrix rows allow `__` or `Trans` in the gaps. Set `keys = "Trans"` to make every position transparent.

The [Defy](../keyboards/dygma/defy-wireless/keyboard.toml) uses Base, Navigation and FKeys from Bazecor’s [Wireless Defy reset file](https://github.com/Dygmalab/Bazecor/blob/d1760feba50b827e5d3eb7c988b3a5ad037f7f66/src/defaultBackups/Defy-wireless-backup.json) and [virtual keyboard](https://github.com/Dygmalab/Bazecor/blob/d1760feba50b827e5d3eb7c988b3a5ad037f7f66/src/api/hardware-virtual/DefyWireless.ts). Defy Wireless uses BT1 on the original Bluetooth key and keeps the battery binding. Its Navigation layer adds the five slot keys with matching clear actions on hold. [Defy Wired](https://github.com/Dygmalab/Bazecor/blob/d1760feba50b827e5d3eb7c988b3a5ad037f7f66/src/defaultBackups/Defy-wired-backup.json) leaves those positions blank. Both start with an empty macro list and the last right thumb key unassigned. The right thumb can select Navigation for one key. Hold the left layer key for FKeys. Only these three layers are defined. The remaining slots are available for your own layers. Existing saved settings take precedence.

The [Corne Mini (36 keys)](../keyboards/foostan/corne-mini-36/keyboard.toml) uses columns 1 through 10 for fingers and 3 through 8 for thumbs in a 12 column matrix. Each of the five layers contains 36 entries. The [middle thumbs](../apps/configurator/README.md#virtual-keyboards) each activate System from the other thumb’s layer. Other layouts can use `while_held = [2, 3]` to activate a fourth layer while the second and third layers are both held. Layer numbers start at one and must refer to two distinct earlier layers.

```toml
[[layers]]
name = "Qwerty"
keys = """
Esc   1     2    __    __   9     0      Backspace
LCtrl LGui  Space LShift    Right Enter  TO(1) End
"""

[layers.colors]
keys = 0
strips = [7, 7, 7]
```

Use a [key name](../crates/hid-reports/src/key.rs) such as `Esc`, a digit, `No` for an unassigned key or `Trans` to pass through to a lower layer. [Named actions](../crates/hid-reports/src/names.rs) include `BT1` through `BT5`, `ClearBT1` through `ClearBT5`, `Battery`, `VolUp`, `VolDown`, `MediaPlay`, `CapsWord` and `NextEffect`. Hexadecimal codes such as `0x4300` also work.

The short [QMK layer names](https://docs.qmk.fm/feature_layers) count from zero. The Defy’s Base, Navigation and FKeys layers are 0, 1 and 2. The Configurator displays them as 1, 2 and 3.

| Binding | Behaviour |
| --- | --- |
| `MO(2)` | Hold for FKeys |
| `OSL(1)` | Use Navigation for the next key |
| `TG(1)` | Toggle Navigation |
| `TO(0)` | Switch to Base |
| `LT(1,Enter)` | Tap for Enter, hold for Navigation |

`OSL` and `LT` support the first eight layers. Use no spaces inside a binding. Existing `Momentary(n)`, `OneShot(n)`, `Toggle(n)` and `MoveTo(n)` names still count from one. `Shift+1` and `Ctrl+Shift+Tab` hold modifiers with a key. `Enter/LShift` taps Enter or holds Shift.

With `multi = true`, separate up to five assignments with slashes in the order tap, hold, tap then hold, double tap and double tap then hold. The Defy uses `Ctrl+C/Ctrl+V/Ctrl+Shift+V/Ctrl+X` on its left thumb. Identical entries reuse one of the 70 slots. With `audio = true`, use `AudioToggle`, `MusicToggle` and `MusicMode` for the onboard speaker.

To supply factory macros, enable `macros` under `[features]` and set the top level `macros` array to the encoded macro bytes. Include the two final zero bytes within the 2,048 byte limit. Restoring a layer reuses identical programs and actions and allocates new slots for missing ones.

`[layers.colors]` lights the layer. `keys` is one palette entry for every key, or a block shaped like the layer's keys with one hexadecimal palette entry per position. Each entry in `strips` can be a palette index for the whole strip or a string with one hexadecimal digit per LED in wiring order. For example, `strips = [3, 3, "37"]` lights both Defy halves with palette entry 3 and the two Neuron LEDs with entries 3 and 7. Anything left out of a declared layer uses palette entry 0.

The firmware takes its factory key codes, palette and color maps from these tables at build time, through [`keyboard_engine::layout`](../crates/keyboard-engine/src/layout.rs), and uses them until settings are stored. KeyHoarder offers the same layer in the Clear layer dialog.

The schema and its validation are in [`keyboard-manifest`](../crates/keyboard-manifest/src/lib.rs). Unknown fields, keys outside the matrix, duplicate positions, empty layouts, unknown key names and palette entries outside the palette are build errors.

### Preview actions

Use `[preview]` for an external firmware action that has no native implementation. On the Corne Mini and Defy Wireless, use `BT1/ClearBT1` to select slot 1 on tap and clear it on hold. The legacy name `Bluetooth` selects BT1.

```toml
[preview]
Custom = { code = 0xf00d, top = "App", label = "1", description = "Application profile 1" }
```

Use the name `Custom` in a layer. KeyHoarder shows the legend and marks its description as preview only. Choose a stable code from `0xf00d..=0xfeff`, excluding the Bluetooth actions at `0xf011..=0xf019`. Lighting, audio and the bootloader use `0xf000..=0xf00c`. Names are local to the manifest and cannot replace built in key names. Codes are shared across the catalogue. Reusing one requires identical labels and descriptions. Actual actions need firmware support.

## Registry

The [`keyboards`](../crates/keyboards/src/lib.rs) crate reads the full catalogue on the host and just the selected manifest on embedded targets and generates one constant per keyboard, such as `keyboards::DYGMA_DEFY`, and `keyboards::ALL`, a `no_std` table of them. Use `keyboards::find(vendor, model)` with the ID reported by the device. For example, `keyboards::find("dygma", "defy")` resolves to Defy Wireless, whose build directory is `dygma/defy-wireless`. Firmware reads fields of its own constant so the key layout stays out of the image: the Neuron takes its `Describe` vendor, model and matrix size from `DYGMA_DEFY`, and `dygma-device` takes the USB vendor and product IDs from it. Nothing is parsed at run time.

```sh
cargo xtask keyboards
cargo xtask firmware
cargo xtask firmware dygma/defy-wireless
cargo xtask firmware dygma/defy-wireless/neuron-wireless
cargo xtask firmware dygma/defy-wired
```

`keyboards` lists what the registry holds. `firmware` builds every matching `[[firmware]]` entry in release mode. The `cargo neuron` alias selects `dygma/defy-wireless`. The [build command](../tools/xtask/src/firmware.rs) rebuilds `core` with the firmware profile and requires the matching Rust sources. The Nix shell includes them. With rustup, run `rustup component add rust-src`. `cargo xtask firmware zsa/voyager-classic` builds the [Voyager Classic's controller](devices/zsa/voyager-classic.md#firmware-crate). See the [device guides](devices/README.md) for installation and recovery.

## Add a keyboard

A supported keyboard needs one new file, `keyboards/<vendor>/<model>/keyboard.toml`. Rebuild the Configurator to include it.

Choose a compatible controller profile for each board. The profile supplies its components, image names, installation method and USB permissions. A new layout can share the same profile without adding a Configurator branch. Devices with the same USB identifiers remain separate catalogue entries. The Configurator resolves the model from `Describe` before loading its settings.

Use [the framework checks](../tools/check-keyboard.sh) to exercise a fictional manufacturer with two controllers. The script creates temporary manifests, edits and restores settings, checks the installer and device rules, then builds both images.

```sh
cargo keyboard new example/my-keyboard --rows 5 --columns 14
cargo keyboard check example/my-keyboard
cargo keyboard preview example/my-keyboard
```

The [manifest tool](../crates/keyboard-manifest/src/bin/keyboard.rs) creates a virtual keyboard with a rectangular grid, an editable base layer and no firmware. It refuses to overwrite a manifest. The preview writes an SVG labelled with matrix positions to `target/keyboard-previews/example/my-keyboard.svg`. Run `cargo keyboard check` to validate the whole catalogue, including previous model IDs and output filenames.

1. Adjust the layout, layers and features. For a variant, use `layout_from` to share a sibling's layout.
2. For a physical keyboard, set the real USB identity and select a compatible [controller profile](#controller-profiles), shield and optional display. Match the matrix and wiring to the hardware. Add stock installation metadata where required. The build derives image names for installable controllers. Set `artifact` explicitly to preserve an existing filename.
3. Run `cargo keyboard check` again. Once the manifest declares firmware, run `cargo xtask firmware example/my-keyboard`. Use `cargo xtask keyboards` to list build targets and `cargo xtask udev-rules` to generate Linux permissions.
4. Rebuild the app and choose **Add virtual**. Test key edits, backup and restore. The generated preview scene uses `<vendor>/<device_model>` and also accepts the model alone when unique. Check **Install firmware** for the selected hardware.

USB IDs identify candidates. The firmware's `Describe` response selects the known model and must match its matrix and settings table sizes. Multiple boards can share a USB ID.

For a new switch PCB, implement a [shield](../firmware/shields). New controllers need a [hardware profile](../crates/hardware-profiles) and a [board](../firmware/boards). Keep electrical interfaces in [drivers](../firmware/drivers), compose firmware in [targets](../firmware/targets), and add bootloaders in [installers](../installers). Proprietary protocols belong in vendor crates. Add a reusable editor when a new feature needs one.

[The acceptance test](../tools/check-keyboard.sh) temporarily adds a virtual grid and a fictional split keyboard, checks shared USB discovery, the picker, editing, backups, installation and permission rules, then builds both halves. It removes the temporary manifests on exit.

## Building for a board

The catalogue sets `keyboards::BOARD` from `KEYBOARD=<vendor>/<model>`. On the host the default is the manifest marked `demo = true`, or the first keyboard in catalogue order if none is marked. A fixture selection such as `KEYBOARD=example/corne-42` builds an isolated catalogue. Embedded builds require an explicit selection. `cargo xtask firmware` sets it for each target. An unknown selection fails the build.

The engine takes its rows, columns, factory key codes, palette and color maps from it, so a keymap index is `layer * rows * columns + row * columns + column` for whichever board is built. The live key bitmap supports up to 8 rows and 16 columns. The [large matrix fixture](../fixtures/keyboards/example/large-matrix/keyboard.toml) exercises the last position in that range.

Firmware sizes its tables for one board. Host tools use the largest capacity required by the catalogue for each table. Use `Model::for_board` and `Model::decode_record_for` with the connected keyboard to select its factory data, table lengths and settings. The [HID client](../crates/config-client/src/model.rs) checks these lengths and the settings schema before writing.

`KEYBOARD=zsa/voyager-classic cargo test -p keyboard-engine the_factory_layer` types every factory key of the Voyager Classic through the engine. Run the whole engine suite for every board.
