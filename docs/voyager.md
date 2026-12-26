# ZSA Voyager

Only use this installer for the **STM32 Voyager with the Ignition loader**. A GD32 Voyager needs different firmware. Check your model before resetting the keyboard. The running USB ID is `3297:1977`.

## First installation

1. Keep your original [Oryx layout](https://configure.zsa.io/). KeyHoarder starts with its factory layout and does not make a backup of your original firmware.
2. Close other keyboard apps. Connect only the keyboard you want to flash over USB and open [KeyHoarder](https://keyhoarder.com/). Select **Install firmware → ZSA Voyager → Get latest firmware**.
3. Press the reset button on top of the left half once. Choose **Check keyboard**. Grant USB access to the loader if prompted. Stop if the model, revision or memory check fails.
4. Choose **Install KeyHoarder**. Keep the keyboard connected until verification and restart finish.
5. Choose **Connect ZSA Voyager** and approve access to the running keyboard. If you cancelled the browser prompt, use the same button to try again. Check typing on both halves and try changing layers.

## Update KeyHoarder

Save your changes and [export a backup](../apps/configurator/README.md#save-a-backup). Choose **Firmware Update → Continue to USB update**. Choose the firmware and repeat the reset and verification steps above with **Update KeyHoarder**. The installer preserves the two KeyHoarder settings slots. Confirm your layout after reconnecting.

## Return to stock

Close KeyHoarder and open your saved **ZSA Voyager** layout in [Oryx](https://configure.zsa.io/). Press the reset button on top of the left half once. Flash the layout using Oryx, selecting the bootloader when prompted. Keep USB connected until the keyboard restarts. Test both halves.

## Hardware reference

The [DFU installer](../apps/configurator/installers/src/dfu.rs) expects `3297:0791` with 124 pages from `0x08002000`. The first 8 KiB belong to Ignition. Pages are 2 KiB. It checks the installed image and flash map before erasing any application pages, then verifies the exposed pages before restarting. KeyHoarder settings start at `0x0801C000`.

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

[`firmware/stm32f303`](../firmware/stm32f303) builds the `zsa-voyager` image with `cargo xtask firmware zsa/voyager`.

* **Memory.** [`ignition.x`](../firmware/stm32f303/ignition.x) links the application at `0x08002000..0x0801C000` (104 KiB) and leaves `0x0801C000..0x08020000` (16 KiB, two slots of four pages) for the settings. The loader's first 8 KiB are outside the region. Everything stays inside the 128 KiB both references assume, although the owner's loader advertises 256 KiB. Statics and the stack share the 32 KiB of RAM. The settings (6,820 bytes) live in the 8 KiB of core coupled memory and are copied there from flash before the executor starts.
* **Start.** The reset code sets the stack pointer and vector table itself, then masks and clears every interrupt and the SysTick the loader may have left. The community port does the same and says the loader jumps without resetting them; the vendor's start-up code is in a submodule that is not checked out, so its handling is unread. D+ is held low for 20 ms so the host sees the loader's device leave.
* **Scan.** One pass drives the six left rows in turn and strobes the expander in step, by estimate 1.3 ms with the right half and 0.2 ms without, with a 0.5 ms pause between passes. I2C transfers block for at most 5 ms each and the task yields between strobes. The wiring is mapped to the manifest's logical matrix and debounced as above before `Events::scan_rows`.
* **Right half.** Any failed transfer, a failed readback every 100 ms, or a key that cannot exist marks the half absent: its keys are released through the debounce and set up is retried every 100 ms with one transfer per attempt while it is away.
* **Lighting.** The [lighting driver](../firmware/stm32f303/src/lighting.rs) passes the manifest positions and current scan to the [shared renderer](../crates/keyboard-engine/src/lighting.rs), then maps RGB values to driver channels.
* **Saving.** [`store.rs`](../firmware/stm32f303/src/store.rs) keeps the shared record format in two alternating slots. A record loads straight from mapped flash and a save is written 256 bytes at a time, so neither needs a buffer for the whole record. Erasing a page stalls the chip, for up to 40 ms by the data sheet as recalled and not measured, so a very short key press during a Save could be missed.
* **Loader entry.** The [Flash key](keyboards.md#flash-key) follows ZSA’s `voyager.c` sequence. Drive PA9 and PA8 high for 500 ms, lower PA9 and reset. Only the physical key path uses these pins. Host loader requests remain unavailable. The ARM build passed. A physical test of the mapped key is outstanding.
