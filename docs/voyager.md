# ZSA Voyager layout measurements

Measured on 20 December 2026 from the drawing Oryx shows for the public layout `E5AmY` ("Voyager default layout"), read from the page's element positions. These are facts about the drawing, not copied code or assets. Nothing here has been checked against a physical board.

## Key order

Oryx numbers the keys 0 to 51: left half rows top to bottom (0 to 23, six per row), left thumbs (24, 25), right half rows (26 to 49), right thumbs (50, 51). This is the same order as the keymap and LED order in ZSA's firmware source.

## Geometry

One unit is the column pitch. A finger key is drawn 0.95 wide and 0.98 high. Rows are 1.024 apart.

| Column, left half from the outside | 0 | 1 | 2 | 3 | 4 | 5 |
| --- | --- | --- | --- | --- | --- | --- |
| Offset down from the highest column | 0.292 | 0.292 | 0.146 | 0 | 0.146 | 0.292 |

The right half mirrors the left. In the drawing the inner columns of the two halves are 5.90 apart, centre to centre, which is a drawing choice.

Thumb keys, as centres relative to the centre of the innermost bottom row key (B on the left), both turned 30 degrees clockwise on the left and anticlockwise on the right, mirrored in x on the right:

| Key | x | y | Width | Height |
| --- | --- | --- | --- | --- |
| Inner thumb (24, 51) | 0.148 | 1.352 | 0.89 | 0.94 |
| Outer thumb (25, 50) | 0.845 | 2.021 | 0.89 | 1.40 |

## Layers

The layout has three layers named Main, Sym+Num and Brd+Sys. A key that passes through shows the legend of the layer below and is not marked in the page, so take which keys are transparent from `keymaps/default/keymap.c` in the local `official/zsa-qmk_firmware` checkout.

**Main.** Tap and hold pairs are written tap/hold.

```
=/Esc  1      2  3  4  5        6  7  8  9  0      -
CapsWd Q      W  E  R  T        Y  U  I  O  P      \
Bsp/Sh A      S  D  F  G        H  J  K  L  ;      '/RSh
OS     Z/LAlt X  C  V  B        N  M  ,  .  //RAlt RCtl
        Enter/L1  Tab/LCtl    Bsp/Sh  Space/L2
```

**Sym+Num.**

```
Esc    F1     F2 F3 F4 F5       F6 F7 F8 F9 F10    F11
`      !      @  #  $  %        7  8  9  -  /      F12
(below) ^     &  *  (  )        4  5  6  +  *      Bsp
(below)(below) [  ]  {  }        1  2  3  .  =      Enter
        (below)   (below)     (below)  0
```

**Brd+Sys.** The top left six keys toggle lighting, toggle layer colours, select the next effect, switch to solid colour, dim the LEDs and brighten them. Left middle rows hold volume down, volume up, mute, then previous track, next track, stop, play. Three bottom row keys (C, V, B positions) select the red, green and blue presets. Right half: Reset at the top right, PgUp Home Up End on the second row, PgDn Left Down Right on the third, and Prev Tab and Next Tab on the M and comma positions.

## In this repository

[`keyboards/zsa/voyager/keyboard.toml`](../keyboards/zsa/voyager/keyboard.toml) holds the layout and the three layers. The STM32 scanner maps the physical switches to five rows of twelve logical positions with the thumb keys on the last row. KeyHoarder's Keyboard Manager offers a virtual Voyager built from the manifest.

All 156 assignments matched the [Oryx defaults at revision B495Jd](https://configure.zsa.io/voyager/layouts/E5AmY/B495Jd/0) in the December 2026 comparison. Tapping the top left key sends `=` and holding it sends Escape. The three presets are `#ff0000`, `#42ff00` and `#000eff`. KeyHoarder starts with layer colours and uses its own [effects](keyboards.md#lighting). The comparison covers assignments and preset values. Physical output still needs checking.

## The owner's unit

Device observations on 20 December 2026, read from sysfs with nothing sent. Running the vendor's firmware it enumerates as 3297:1977, product "Voyager", with three HID interfaces. After the owner pressed the reset button it enumerates as 3297:0791, "Voyager Bootloader", one DFU interface (class `fe/01/02`) whose memory string is `@Internal Flash   /0x08002000/124*0002Kg`. So it is the STM32 variant (the GD32 loader uses product 1791), the application area is 248 KiB in 2 KiB pages from `0x08002000`, and the loader keeps the first 8 KiB. The reset button reaches the loader without any firmware help. Not read: the chip's flash contents, crystal and option bytes.

## Other Rust firmware

RMK has no Voyager example of its own but lists a community port, `jpds/rmk-zsa-voyager` (Apache-2.0 or MIT), and has a `zsa_voyager_bl` feature for the vendor loader. A copy is under the ignored `official/rmk-zsa-voyager` at `69527d6` as a reference for hardware facts: it runs `embassy-stm32` with an 8 MHz crystal multiplied to 72 MHz, I2C at 400 kHz, and its own MCP23018 and IS31FL3731 drivers. Its linker script assumes 128 KiB of flash, less than the owner's loader advertises. Not tried on the owner's board.

## Wiring

Read on 20 December 2026 from the two local reference checkouts for facts only: the vendor's QMK tree at `official/zsa-qmk_firmware/keyboards/zsa/voyager/` (`matrix.c`, `keyboard.json`, `config.h`, `voyager.c`, `voyager.h`, `rules.mk`, `ld/voyager.ld`) with its platform files, and the community port at `official/rmk-zsa-voyager` (`src/main.rs`, `src/mcp23018.rs`, `src/is31fl3731.rs`, `memory.x`). Nothing here has been tried on the owner's board.

| Fact | Value | Source |
| --- | --- | --- |
| Controller | STM32F303, application linked at `0x08002000`, 128 KiB of flash and 32 KiB of RAM assumed by both, 8 KiB of core coupled memory at `0x10000000` | `keyboard.json`, `ld/voyager.ld`; `memory.x` |
| Clock | 8 MHz crystal, PLL times 9 to 72 MHz, APB1 at 36 MHz, USB clock divided by 1.5 | `platforms/chibios/boards/GENERIC_STM32_F303XC/configs/{mcuconf,board}.h`; `main.rs` |
| USB | Full speed on PA11 and PA12. D+ has no switchable pull-up: the vendor's board file detaches by driving PA12 low as an output and attaches by handing it back to the USB function | `GENERIC_STM32_F303XC/configs/board.h`; `main.rs` holds PA12 low at start for the same reason |
| Left half | Rows PB10 to PB15 are outputs driven high one at a time; columns PA0, PA1, PA2, PA3, PA6, PA7 and PB0 are inputs with pull-downs, so a closed switch reads high (`ROW2COL`) | `matrix.c`, `keyboard.json`; `main.rs` |
| Right half | MCP23018 at `0x20` on I2C1, PB6 clock and PB7 data, 400 kHz, 5 ms timeout. Port A bits 0 to 6 strobe, low when selected; port B bits 0 to 5 sense with pull-ups, low when a switch is closed. Sense bit `b` is electrical row `11 - b` and strobe `a` is electrical column `6 - a` | `matrix.c`, `voyager.h`, `config.h`, `platforms/chibios/drivers/i2c_master.c`; `mcp23018.rs` |
| Expander setup | Registers `0x00` to `0x0d` as `00 3f 00 00 00 00 00 00 00 00 00 00 00 3f`; the vendor reads them back every 100 ms and treats a column with no switch as lost configuration | `matrix.c` |
| Key order | The 52 electrical positions in vendor key order, in [`keyboard.toml`](../keyboards/zsa/voyager/keyboard.toml). Two keys sit off the grid: key 23 is at row 4, column 4 and key 44 at row 10, column 2 | `keyboard.json`, `rgb_matrix.layout` |
| Debounce | 5 ms, one timer for the whole matrix (`sym_defer_g`), the QMK defaults; the board sets neither | `quantum/debounce/sym_defer_g.c`, `builddefs/common_features.mk` |
| Status LEDs | PB5 and PB4 light when high; the other two are port B bits 7 and 6 of the expander and light when low | `voyager.h`, `matrix.c`; `main.rs`, `mcp23018.rs` |
| LED drivers | IS31FL3731 at `0x74` (left) and `0x77` (right); function page `0x0b` through command register `0xfd`, shutdown register `0x0a` | `config.h`, `drivers/led/issi/is31fl3731.h`; `is31fl3731.rs` |
| Loader entry | The vendor's firmware charges a capacitor on PA8 through PA9 and resets; the loader looks for PA8 high for 100 ms at power on | `voyager.c` |
| Flashing | `dfu-util -d 3297:0791 -a 0 -s 0x08002000:leave` with a plain binary; the vendor's build adds only the DFU file suffix | `rules.mk` |

The two references disagree in three places. The community port drives PB8 high as an expander reset line; the vendor's firmware never touches PB8, and the four wire cable has no conductor for it, so this firmware leaves PB8 alone. The community port runs APB2 undivided where the vendor divides it by two; nothing here depends on it and the vendor's setting is used. The community port's notes speak of the GD32 controller and an internal pull-up, while the owner's unit reports the STM32 loader.

## Firmware crate

[`firmware/stm32f303`](../firmware/stm32f303) builds the `zsa-voyager` image with `cargo xtask firmware zsa/voyager`. See the [build and flash guide](../README.md#zsa-voyager) for the verified STM32 procedure.

* **Memory.** [`ignition.x`](../firmware/stm32f303/ignition.x) links the application at `0x08002000..0x0801C000` (104 KiB) and leaves `0x0801C000..0x08020000` (16 KiB, two slots of four pages) for the settings. The loader's first 8 KiB are outside the region. Everything stays inside the 128 KiB both references assume, although the owner's loader advertises 256 KiB. Statics and the stack share the 32 KiB of RAM. The settings (6,820 bytes) live in the 8 KiB of core coupled memory and are copied there from flash before the executor starts.
* **Start.** The reset code sets the stack pointer and vector table itself, then masks and clears every interrupt and the SysTick the loader may have left. The community port does the same and says the loader jumps without resetting them; the vendor's start-up code is in a submodule that is not checked out, so its handling is unread. D+ is held low for 20 ms so the host sees the loader's device leave.
* **Scan.** One pass drives the six left rows in turn and strobes the expander in step, by estimate 1.3 ms with the right half and 0.2 ms without, with a 0.5 ms pause between passes. I2C transfers block for at most 5 ms each and the task yields between strobes. The wiring is mapped to the manifest's logical matrix and debounced as above before `Events::scan_rows`.
* **Right half.** Any failed transfer, a failed readback every 100 ms, or a key that cannot exist marks the half absent: its keys are released through the debounce and set up is retried every 100 ms with one transfer per attempt while it is away.
* **Lighting.** The [lighting driver](../firmware/stm32f303/src/lighting.rs) passes the manifest positions and current scan to the [shared renderer](../crates/keyboard-engine/src/lighting.rs), then maps RGB values to driver channels. See [LED checks](#led-checks).
* **Saving.** [`store.rs`](../firmware/stm32f303/src/store.rs) keeps the Defy's record format in two alternating slots. A record loads straight from mapped flash and a save is written 256 bytes at a time, so neither needs a buffer for the whole record. Erasing a page stalls the chip, for up to 40 ms by the data sheet as recalled and not measured, so a very short key press during a Save could be missed.
* **Loader entry.** The [Flash key](keyboards.md#flash-key) follows ZSA’s `voyager.c` sequence. Drive PA9 and PA8 high for 500 ms, lower PA9 and reset. Only the physical key path uses these pins. Host loader requests remain unavailable. The ARM build passed. A physical test of the mapped key is outstanding.

**RAM.** Measured with `-Zemit-stack-sizes` on 20 December 2026: statics end at `0x20005168`, which leaves 11,928 bytes of stack. The main task's poll frame is 4,392 bytes and the deepest chain is about 5.6 KiB with an interrupt on top, summed from frame sizes and not traced or measured on hardware. The first build needed about 47 KiB; it fits because the key and color tables are sized for the board and `Configuration::new()` is a constant, so start-up copies the settings instead of building them on the stack.

## Live key highlights

The Voyager keymap has 12 columns. Each [live HID row](config-protocol.md) occupies 16 bits, including four unused high bits. Reading the report as a continuous sequence of keymap positions moved the highlights by four more positions per row. KeyHoarder and simulator now use the board dimensions and the existing row format. This needs no firmware update.

The [USB tests](../crates/usb-composite/src/config.rs) exercise the firmware event for each switch with `KEYBOARD=zsa/voyager cargo test -p usb-composite --lib`. The [Configurator tests](../apps/configurator/src/tests.rs) independently build the row bytes for each press and release and check the simulator against the same bytes. Another report sets the padding bits alongside two finger keys and all four thumbs.

## Startup stack check

The STM32 builds keep compiler stack records outside the flash image. The firmware task pins the USB connection and constructs the event state in a separate function. Returning the USB future directly removes an extra copy. Before packaging, the build checks that the two largest stack frames plus 1 KiB fit between static RAM and the stack start. This catches oversized temporaries but cannot bound every nested call or interrupt.

On 24 December 2026 the Voyager failed USB enumeration with error 71. Its main task reserved at least 14,400 bytes with only 9,256 bytes available. The corrected build booted, loaded ten layers and accepted typing. The two largest frames in the lighting build are 4,240 and 1,312 bytes with 9,296 bytes available.

## LED checks

The [Voyager manifest](../keyboards/zsa/voyager/keyboard.toml) follows the [Moonlander colour groups](moonlander.md#key-colours). The main layer highlights the Enter and Space layer holds in amber. Sym+Num groups digits and brackets in green and operators in red. Brd+Sys uses yellow for navigation and tab switching, cyan for media and amber for lighting. Transparent positions stay dark. The three colour actions keep the Voyager presets. These colours are assigned to positions and remain editable.

A blank settings store must apply the factory palette, colour indices, brightness and mode on the first scan. The physical Voyager reported full brightness and white keys through HID even when the engine had an empty palette. The factory lighting test checks what reaches the display before the first edit or save.

The [IS31FL3731 data sheet](https://lumissil.com/assets/pdf/core/IS31FL3731_DS.pdf) describes picture mode. Both halves use frame zero. The channel test checks all 156 offsets against the wiring in ZSA's `voyager.c` and `is31fl3731.h`. The right half reverses each row and the thumb pair. Brightness scales to the vendor's `keyboard.json` maximum of 175. The four indicators show the layer number in binary as in ZSA's firmware, starting at zero for Main.

Each scan services one RGB driver after reading the keys. It writes at most 16 PWM bytes, skips unchanged blocks and retries a failed driver from shutdown after 100 ms. Reconnecting the right half forces a full repaint. The Voyager declares USB bus power. Suspend, idle, manual disable, Off and zero brightness shut down the drivers and clear the indicators.

Layer mode reads 52 palette indices per layer and adds any white component to RGB with saturation. Layers switch immediately. Animation speed ranges from 25 to 200 per cent. Rainbow wave, Rainbow and Stalker are local effects. Red, Green, Blue and White use the same brightness limit.

On 20 December 2026 the build with shared lighting and the updated HID protocol occupied 81,144 bytes. Statics ended at `0x20005430`, leaving 11,216 bytes for the stack. The earlier stack depth estimate has not been repeated.

## Compact settings installation

### Saving edited layouts

On 23 December 2026 a Voyager running 0.1.5 reported a failed save. Two reads of the live layout matched. Its 3,724 byte record ended in a 12 byte write that the STM32 driver rejected. The [store](settings-store.md#slots) now writes 16 bytes for that last transfer and retains the original record length. The same layout saved and loaded identically in both simulated slots. The Moonlander uses the same driver.

The Voyager bootloader installed the 81,296 byte local build `fc2607bb` at `0x08002000`. All 253,952 exposed bytes verified, including the original 16,384 settings bytes. The incomplete slot matched the first 3,712 bytes of the backup. After restoring the changed key and multi actions, the physical keyboard returned Saved and two fresh reads matched the full layout. A power cycle after saving remains untested.

If you see this error on older firmware, leave the keyboard connected and use **Settings → Backups → Save a backup** to keep the live edits before restarting. After installing the corrected firmware, restore that file and choose **Save changes**.

### Earlier hardware checks

On 22 December 2026 the STM32 Voyager loader `3297:0791` installed 81,160 bytes starting at `0x08002000`. The readback matched SHA256 `f467ff42ac0b0aaa4d24fea754ea6187c0b1abbb2c50308f6be1ad00c5c7c11b`. Both settings slots matched all 16,384 original bytes before the first boot. USB returned as `3297:1977`.

The old LED map and scalar sections require conversion to the [compact record](settings-store.md#record). The first boot showed the factory white layer. Restoring and saving the owner's converted settings gave an exact 3,720 byte match on a fresh connection. The Configurator reported Saved, ten layers, one macro, seven multi actions and 24 fields. Physical checks remain for colours, typing during animation, idle wake, USB suspend, settings after a power cycle and current draw.
