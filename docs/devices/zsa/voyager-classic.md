# ZSA Voyager Classic

> [!WARNING]
> Flashing firmware can permanently damage your keyboard or erase settings. Check your exact model, back up your layout and read the [firmware disclaimer](../../../DISCLAIMER.md) before installing or updating.

KeyHoarder supports the **wired STM32 Voyager Classic with the Ignition loader**. The GD32 version and the [Wireless Voyager](https://www.zsa.io/wireless-voyager) need different firmware. [ZSA’s model guide](https://www.zsa.io/go) distinguishes the two product lines. Check your model before resetting the keyboard. A running Voyager uses USB ID `3297:1977`.

## First installation

The browser uses WebUSB to access the Ignition loader. On Windows the loader needs a compatible [WinUSB driver](https://docs.rs/nusb/latest/nusb/). Leave the keyboard's normal HID driver in place.

1. Keep your [Oryx layout](https://configure.zsa.io/) so you can [return to stock](#return-to-stock). KeyHoarder starts with its factory layout and does not back up your original firmware.
2. Close other keyboard apps. Connect only the Voyager over USB. In [KeyHoarder](https://keyhoarder.com/), choose **Install firmware → ZSA → ZSA Voyager Classic → Get latest firmware**.
3. Press the reset button on top of the left half once. Choose **Check keyboard** and grant access to the USB loader if prompted. Stop if the model, revision or memory check fails.
4. For a first installation, tick **I accept the risks of flashing firmware**. Choose **Install KeyHoarder**. Keep the keyboard connected and the app open until verification and restart finish.
5. Choose **Connect ZSA Voyager Classic** and approve access to the running keyboard. If you cancel the browser prompt, use the same button to retry. Check typing on both halves, layers and lighting.

## Update KeyHoarder

Save or discard any pending edits and [export a backup](../../../apps/configurator/README.md#save-a-backup). Choose **Firmware Update → Continue to USB update → Get latest firmware**. Repeat the reset and verification steps above. The installer should offer **Update KeyHoarder** and confirm that your settings will be preserved. Stop if it offers a first installation instead. Check your layout after reconnecting.

## Return to stock

Use this procedure to restore ZSA firmware or recover if an interrupted installation leaves the keyboard unable to start.

1. Close KeyHoarder. Open your saved **Voyager** layout in [Oryx](https://configure.zsa.io/).
2. Press the reset button on top of the left half once. Flash the layout from Oryx, selecting the Ignition loader when prompted.
3. Keep USB connected until the keyboard restarts. Test both halves. If Oryx cannot find the loader, check the cable and close any other flashing tools before retrying.

## Hardware reference

The [DFU installer](../../../apps/configurator/installers/src/dfu.rs) expects loader ID `3297:0791` and 124 pages of 2 KiB starting at `0x08002000`. Ignition occupies the first 8 KiB of flash, outside this range. The installer checks the memory map and installed firmware, then rechecks the contents before erasing any pages. It writes only the pages needed by the application and verifies all exposed pages before restarting.

## Key order

The [Voyager Classic manifest](../../../keyboards/zsa/voyager-classic/keyboard.toml) follows the key and LED order in [ZSA’s Voyager firmware](https://github.com/zsa/qmk_firmware/tree/677f1bb8272a2ae591e95acde14afbc52b7c42fb/keyboards/zsa/voyager). Each half has four rows of six finger keys and two thumbs.

| Keys in Oryx | Positions |
| --- | --- |
| 0 to 23 | Left finger keys, top row first |
| 24 and 25 | Left thumbs |
| 26 to 49 | Right finger keys, top row first |
| 50 and 51 | Right thumbs |

## Geometry

The Configurator uses one column pitch as its drawing unit. The highest column is the fourth from the outside on each half. The right half mirrors the left. The thumb keys rotate 30 degrees clockwise on the left and anticlockwise on the right. The gap between the halves is for display only.

## Layers

The factory layout follows [ZSA’s Oryx revision B495Jd](https://configure.zsa.io/voyager/layouts/E5AmY/B495Jd/0). Transparent keys use the action from the layer below.

| Layer | How to use it |
| --- | --- |
| Main | Tap the top left key for `=` or hold it for Escape. The thumb keys double as layer and modifier keys. |
| Sym+Num | Hold Enter for symbols, function keys and the number pad. The space thumb types zero. |
| Brd+Sys | Hold Space for lighting, media, navigation and browser tab controls. The Flash key is at the top right. |

On **Brd+Sys**, the top left row controls lighting, effects and brightness. The C, V and B positions select red (`#ff0000`), green (`#42ff00`) and blue (`#000eff`). KeyHoarder starts with layer colours and provides its own [lighting effects](../../keyboards.md#lighting).

## In this repository

Choose **Add virtual → ZSA → ZSA Voyager Classic** to preview the layout. The [manifest](../../../keyboards/zsa/voyager-classic/keyboard.toml) defines the geometry, wiring, colours and all 156 factory assignments. The [scanner](../../../firmware/boards/zsa-stm32f303/wiring.rs) maps switches into five logical rows of twelve positions. The thumbs occupy columns 4 to 7 of the last row.

## Wiring

The hardware references are [ZSA’s QMK firmware](https://github.com/zsa/qmk_firmware/tree/677f1bb8272a2ae591e95acde14afbc52b7c42fb/keyboards/zsa/voyager) and [the community RMK Voyager port](https://github.com/jpds/rmk-zsa-voyager/tree/69527d634003f7e88fe4d7bfa84431ac5d8e4309). The following details apply to the STM32 build.

| Component | KeyHoarder configuration |
| --- | --- |
| Controller | STM32F303 with 32 KiB of RAM and 8 KiB of core coupled memory at `0x10000000` |
| Clock | 8 MHz crystal, 72 MHz system clock, 36 MHz APB1 and APB2, 48 MHz USB |
| USB | Full speed on PA11 and PA12. The firmware briefly drives PA12 low at startup so the host detects the new device. |
| Left matrix | PB10 to PB15 drive one row high at a time. PA0 to PA3, PA6, PA7 and PB0 sense closed switches as high. |
| Right matrix | MCP23018 at `0x20` on I2C1. PB6 carries clock and PB7 carries data at 400 kHz. PB8 is unused. |
| Expander | Port A bits 0 to 6 select columns low. Port B bits 0 to 5 use pull-ups and read low for a closed switch. Strobe `a` maps to column `6 - a` and sense bit `b` to row `11 - b`. |
| Status LEDs | PB5 and PB4 are active high. Expander port B bits 7 and 6 are active low. |
| RGB drivers | IS31FL3731 at `0x74` on the left and `0x77` on the right |
| Loader | Ignition uses PA8 and PA9 for entry from a physical Flash key. |

## Firmware crate

Run `cargo xtask firmware zsa/voyager-classic` to build the `zsa-voyager-classic` image from the [shared STM32F303 firmware](../../../firmware/targets/zsa-wired).

* [The linker script](../../../firmware/boards/zsa-stm32f303/memory.x) reserves 104 KiB for the application from `0x08002000` up to `0x0801C000`. The [settings store](../../../firmware/boards/zsa-stm32f303/store.rs) uses two alternating 8 KiB slots from `0x0801C000`. Flash erasure can pause scanning briefly during a save.
* [The scanner](../../../firmware/boards/zsa-stm32f303/scan.rs) debounces the whole matrix for 5 ms. A failed transfer, invalid key or failed configuration check releases the right half’s keys through the same debounce. The [expander driver](../../../firmware/drivers/src/mcp23018.rs) retries every 100 ms while the half is absent.
* [The lighting driver](../../../firmware/boards/zsa-stm32f303/lighting.rs) maps colours from the [shared renderer](../../../crates/keyboard-engine/src/lighting.rs) to the RGB channels.
* The [Flash key](../../keyboards.md#flash-key) requests Ignition from the keyboard. The host cannot request this through USB. Use the physical reset button for installation. The mapped key still needs verification on hardware.
