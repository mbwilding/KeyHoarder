# ZSA Moonlander

> [!WARNING]
> Flashing firmware can permanently damage your keyboard or erase settings. Check your exact model, back up your layout and read the [firmware disclaimer](../../../DISCLAIMER.md) before installing or updating.

KeyHoarder supports the **Moonlander Mark I revision A**. Revision B uses a different loader and needs different firmware. Check the revision before resetting the keyboard. A running Moonlander uses USB ID `3297:1969`.

## First installation

The browser uses WebUSB to access the STM32 loader. On Windows the loader needs a compatible [WinUSB driver](https://docs.rs/nusb/latest/nusb/). Leave the keyboard's normal HID driver in place.

1. Keep your [Oryx layout](https://configure.zsa.io/) so you can [return to stock](#return-to-stock). KeyHoarder starts with its factory layout and does not back up your original firmware.
2. Close other keyboard apps. Connect only the Moonlander over USB. In [KeyHoarder](https://keyhoarder.com/), choose **Install firmware → ZSA → ZSA Moonlander → Get latest firmware**.
3. Press the recessed reset button on the left half. Choose **Check keyboard** and grant access to the USB loader if prompted. Stop if the model, revision or memory check fails.
4. For a first installation, tick **I accept the risks of flashing firmware**. Choose **Install KeyHoarder**. Keep the keyboard connected and the app open until verification and restart finish.
5. Choose **Connect ZSA Moonlander** and approve access to the running keyboard. If you cancel the browser prompt, use the same button to retry. Check typing on both halves, layers and lighting.

## Update KeyHoarder

Save or discard any pending edits and [export a backup](../../../apps/configurator/README.md#save-a-backup). Choose **Firmware Update → Continue to USB update → Get latest firmware**. Repeat the reset and verification steps above. The installer should offer **Update KeyHoarder** and confirm that your settings will be preserved. Stop if it offers a first installation instead. Check your layout after reconnecting.

## Return to stock

Use this procedure to restore ZSA firmware or recover if an interrupted installation leaves the keyboard unable to start.

1. Close KeyHoarder. Open your saved **Moonlander** layout in [Oryx](https://configure.zsa.io/).
2. Press the recessed reset button on the left half. Flash the layout from Oryx, selecting the STM32 loader when prompted.
3. Keep USB connected until the keyboard restarts. Test both halves. If Oryx cannot find the loader, check the cable and close any other flashing tools before retrying.

## Hardware reference

The [DFU installer](../../../apps/configurator/installers/src/dfu.rs) expects loader ID `0483:df11` and 128 pages of 2 KiB starting at `0x08000000`. **Other STM32 devices use the same loader ID.** Disconnect other devices in DFU mode. The installer checks the memory map and installed firmware, then rechecks the contents before erasing any pages. It writes only the pages needed by the application and verifies all exposed pages before restarting.

## Oryx defaults

The factory layout follows [ZSA’s Moonlander layout at revision x9m4dK](https://configure.zsa.io/moonlander/layouts/xbJpL/x9m4dK/0). Oryx counts layers from zero. KeyHoarder counts them from one.

| Oryx | KeyHoarder | How to use it |
| --- | --- | --- |
| Layer 0 | Main | QWERTY with Caps Word, Hyper, Meh and dual function keys. |
| Layer 1 | Sym+Num | Use either inner toggle for symbols, function keys, the number pad and lighting. Tap again to return. Hold the grave key or the outer bottom right key for temporary access. |
| Layer 2 | Brd+Sys | Hold the semicolon key for mouse, media, browser back, audio and music controls. The Flash key is at the top right. |

Both inner toggles are transparent on **Sym+Num** so either can return to **Main**. Other empty actions stay unassigned. In the virtual keyboard, pressing a dual function layer key selects its hold action immediately.

## Key colours

The [Moonlander manifest](../../../keyboards/zsa/moonlander/keyboard.toml) assigns colours by function on each layer. Transparent and unassigned keys stay dark. Remapping a key preserves its assigned colour.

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

The three Oryx colour keys select red (`#f50909`), green (`#37ce00`) and blue (`#0075ff`). The keyboard starts with layer colours. The layer colour key switches to KeyHoarder’s [lighting effects](../../keyboards.md#lighting).

## Geometry

Choose **Add virtual → ZSA → Moonlander** to preview the layout. The tallest column is the fourth from each outside edge. The thumb clusters rotate 30 degrees in opposite directions. Each has one shaped key above three tall keys.

The [shared scanner](../../../firmware/boards/zsa-stm32f303/wiring.rs) uses the [manifest wiring](../../keyboards.md#stm32f303-wiring) to map 72 switches into five logical rows of sixteen positions. The first three rows have seven switches per side. The fourth includes the shaped keys and the fifth includes the other six thumbs. LED indices follow Oryx key order, 0 to 35 on the left and 36 to 71 on the right.

## Revision A firmware

Run `cargo xtask firmware zsa/moonlander` to build the `zsa-moonlander` image from the [shared STM32F303 firmware](../../../firmware/targets/zsa-wired). The wiring reference is [ZSA’s QMK firmware for revision A](https://github.com/zsa/qmk_firmware/tree/677f1bb8272a2ae591e95acde14afbc52b7c42fb/keyboards/zsa/moonlander/reva).

| Component | KeyHoarder configuration |
| --- | --- |
| Left matrix | PB10 to PB15 drive the rows. PA0 to PA3, PA6, PA7 and PB0 sense the columns. |
| Right matrix | MCP23018 on PB6 and PB7 with expander port A bit 7 held high |
| Lighting | One IS31FL3731 per half, each controlling 36 RGB keys |
| Speaker | PA4 and PA5 |
| Application | [The linker script](../../../firmware/boards/zsa-stm32f303/memory.x) places the application at `0x08000000`. |
| Settings | [The settings store](../../../firmware/boards/zsa-stm32f303/store.rs) uses two alternating 8 KiB slots from `0x0801C000`. |

With the factory layout, hold the semicolon key and tap the top right key to request the [Flash action](../../keyboards.md#flash-key). Firmware sets a marker in retained RAM. Startup consumes it once and enters the STM32 ROM loader at `0x1FFFD800`. Use the recessed reset button for installation.

Music mode plays one note at a time. The mode key cycles through major, chromatic, guitar and violin intervals. Muting audio stops music. Host media volume works independently. The speaker and lighting controls still need verification on hardware.
