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

**Brd+Sys.** Top left six are lighting keys: toggle lighting, toggle layer colours, next animation, pause animation, brightness down, brightness up. Left middle rows hold volume down, volume up, mute, then previous track, next track, stop, play. Three bottom row keys (C, V, B positions) are layer colour keys. Right half: Reset at the top right, PgUp Home Up End on the second row, PgDn Left Down Right on the third, and Prev Tab and Next Tab on the M and comma positions.

## In this repository

[`keyboards/zsa/voyager/keyboard.toml`](../keyboards/zsa/voyager/keyboard.toml) holds the layout and the three layers. Its matrix is logical, five rows of twelve with the thumb keys on the last row, so the 60 positions fit the engine's tables; a board crate will map the wiring (12 by 7 in the vendor's firmware) to it. The Configurator's Keyboard Manager offers a virtual Voyager built from the manifest.

Left out of the third layer because this firmware has no key for them yet: lighting brightness down and up, the plain colour mode, the layer colour toggle and the loader key. The palette and layer colours in the manifest are placeholders; the vendor's default lighting is an animation.

## The owner's unit

Device observations on 20 December 2026, read from sysfs with nothing sent. Running the vendor's firmware it enumerates as 3297:1977, product "Voyager", with three HID interfaces. After the owner pressed the reset button it enumerates as 3297:0791, "Voyager Bootloader", one DFU interface (class `fe/01/02`) whose memory string is `@Internal Flash   /0x08002000/124*0002Kg`. So it is the STM32 variant (the GD32 loader uses product 1791), the application area is 248 KiB in 2 KiB pages from `0x08002000`, and the loader keeps the first 8 KiB. The reset button reaches the loader without any firmware help. Not read: the chip's flash contents, crystal and option bytes.

## Other Rust firmware

RMK has no Voyager example of its own but lists a community port, `jpds/rmk-zsa-voyager` (Apache-2.0 or MIT), and has a `zsa_voyager_bl` feature for the vendor loader. A copy is under the ignored `official/rmk-zsa-voyager` at `69527d6` as a reference for hardware facts: it runs `embassy-stm32` with an 8 MHz crystal multiplied to 72 MHz, I2C at 400 kHz, and its own MCP23018 and IS31FL3731 drivers. Its linker script assumes 128 KiB of flash, less than the owner's loader advertises. Not tried on the owner's board.
