# ZSA Moonlander

Only use this installer for the **Moonlander Mark I revision A**. A revision B Moonlander needs different firmware. Check your model before resetting the keyboard. The running USB ID is `3297:1969`.

## First installation

1. Keep your original [Oryx layout](https://configure.zsa.io/). KeyHoarder starts with its factory layout and does not make a backup of your original firmware.
2. Close other keyboard apps. Connect only the keyboard you want to flash over USB and open [KeyHoarder](https://keyhoarder.com/). Select **Install firmware → ZSA Moonlander → Get latest firmware**.
3. Press the recessed reset button on the left half. Choose **Check keyboard**. Grant USB access to the loader if prompted. Stop if the model, revision or memory check fails.
4. Choose **Install KeyHoarder**. Keep the keyboard connected until verification and restart finish.
5. Choose **Connect ZSA Moonlander** and approve access to the running keyboard. If you cancelled the browser prompt, use the same button to try again. Check typing on both halves and try changing layers.

## Update KeyHoarder

Save your changes and [export a backup](../apps/configurator/README.md#save-a-backup). Choose **Firmware Update → Continue to USB update**. Choose the firmware and repeat the reset and verification steps above with **Update KeyHoarder**. The installer preserves the two KeyHoarder settings slots. Confirm your layout after reconnecting.

## Return to stock

Close KeyHoarder and open your saved **ZSA Moonlander** layout in [Oryx](https://configure.zsa.io/). Press the recessed reset button on the left half. Flash the layout using Oryx, selecting the bootloader when prompted. Keep USB connected until the keyboard restarts. Test both halves.

## Hardware reference

The [DFU installer](../apps/configurator/installers/src/dfu.rs) expects `0483:df11` with 128 pages from `0x08000000`. This generic loader ID alone cannot identify the keyboard. Pages are 2 KiB. It checks the installed image and flash map before erasing any application pages, then verifies the exposed pages before restarting. KeyHoarder settings start at `0x0801C000`.

## Oryx defaults

The source is [ZSA’s Moonlander Default Layout](https://configure.zsa.io/moonlander/layouts/default/latest/0), layout `xbJpL`, revision `x9m4dK`. KeyHoarder counts layers from one. The saved names retain Oryx’s numbering.

| Oryx name | KeyHoarder | Defaults |
| --- | --- | --- |
| Layer 0 | L1 | QWERTY, Caps Word, Hyper, Meh and dual function keys. The two inner toggles select Layer 1. Hold grave or the outer bottom right key for Layer 1. Hold semicolon for Layer 2. |
| Layer 1 | L2 | Symbols, function keys, number pad and lighting. Tap either inner toggle again to return to Layer 0. |
| Layer 2 | L3 | Mouse, media, browser back, audio, music and reset. |

[Oryx](https://configure.zsa.io/moonlander/layouts/xbJpL/x9m4dK/1) reserves both inner toggle positions on Layer 1. Its layout data leaves the left position empty and marks the right one transparent. KeyHoarder uses **Transparent** for both so either key can turn the layer off. Other empty actions stay unassigned.

Oryx assigns no static layer or key lighting colours. Our firmware uses the category colours from the saved Voyager layout described below. The three Oryx colour actions select `#f50909`, `#37ce00` and `#0075ff`. Lighting and audio use native actions. Oryx Reset maps to the shared [Flash key](keyboards.md#flash-key) at the top right of Layer 2. On our revision A firmware hold semicolon and tap the top right key to request STM32 DFU. A simulated press of a dual function layer key selects its hold action immediately.

## Key colours

The [manifest](../keyboards/zsa/moonlander/keyboard.toml) assigns colours by function on each layer. The first eight palette entries remain available for existing layouts and the Oryx colour keys. Entries 8 through 14 use the saved Voyager colours. Transparent and unassigned keys stay dark.

| Colour | Keys |
| --- | --- |
| Purple | Letters and function keys |
| Green | Digits, brackets and slashes |
| Orange | Punctuation |
| Red | Operators and Flash |
| Blue | Editing, modifiers and thumb controls |
| Yellow | Navigation and mouse controls |
| Amber | Layers and lighting |
| Cyan | Media and audio |

The three colour keys show their respective red, green and blue. The lighting assignments are static. Remapping a key preserves its assigned colour.

## Geometry

The drawing uses Oryx’s column pitch as one unit. Rows are 1.03 units apart. The tallest column is the fourth from each outside edge. The thumb clusters rotate 30 degrees in opposite directions. Each has one shaped key above three tall keys.

The five rows of sixteen positions are a logical matrix. The first three rows have seven switches on each side. Row four includes the shaped keys. Row five includes the other six thumbs. The 72 LED indices follow Oryx key order, left 0 through 35 and right 36 through 71. The [shared scanner](../firmware/stm32f303/src/wiring.rs) derives the switch table from the [manifest wiring](keyboards.md#stm32f303-wiring).

```sh
cargo desktop --snap target/moonlander.png --scene moonlander --settle --size 1500x950 --scale 1
KEYBOARD=zsa/moonlander cargo test --locked -p keyboard-engine the_factory_layer
```

## Revision A firmware

The wiring reference is [ZSA QMK at 677f1bb](https://github.com/zsa/qmk_firmware/tree/677f1bb/keyboards/zsa/moonlander). The left matrix uses PB10 through PB15 with PA0 through PA3, PA6, PA7 and PB0. The right matrix uses an MCP23018 on PB6 and PB7. Each IS31FL3731 has 36 RGB keys. The keyboard starts with layer colours. The layer colour key switches to KeyHoarder’s [lighting effects](keyboards.md#lighting).

The onboard speaker uses PA4 and PA5. Music mode plays one note at a time. The mode key cycles through major, chromatic, guitar and violin intervals. Muting audio stops music. Host media volume works independently. The audio driver and new lighting keys still need a physical check.

The [linker script](../firmware/stm32f303/rom-dfu.x) places the application at `0x08000000`. The [settings store](../firmware/stm32f303/src/store.rs) uses two 8 KiB slots starting at `0x0801C000`. A physical Flash action sets a marker in retained RAM. Startup consumes it once and enters the ROM vector at `0x1FFFD800`. Revision B uses a different loader and is unsupported.
