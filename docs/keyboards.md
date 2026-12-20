# Keyboards

Every keyboard lives in `keyboards/<vendor>/<model>/`. Its `keyboard.toml` manifest is the single description that the firmware build, the tools and the [Configurator](../apps/configurator/README.md) share.

## Manifest

```toml
schema = 1

[keyboard]
vendor = "dygma"
model = "defy"
name = "Dygma Defy"

[usb]
vendor_id = 0x35ef
product_id = 0x0012

[matrix]
rows = 5
columns = 16

[features]
macros = true
superkeys = true
combos = true
mouse_keys = true
lighting = true
wireless = true
split = true

[[firmware]]
board = "neuron-wireless"
package = "dygma-neuron-wireless"
target = "thumbv7em-none-eabihf"
features = ["device"]

[layout]
keys = [
  { at = [0, 0], x = 0.0, y = 0.6 },
  { at = [4, 3], x = 5.45, y = 4.78, w = 1.4, r = 15.0 },
]
```

* `vendor` and `model` must match the directory names and what the firmware reports in `Describe`. The Configurator uses them to find the drawing.
* `[features]` says which editors and picker tabs the Configurator offers. A feature left out is off.
* Each `[[firmware]]` entry is one binary: the Cargo package, its target and the features of that package to enable.
* `[layout]` lists every physical key. `at` is the matrix row and column, so the key's index in a layer is `row * columns + column`. `x` and `y` are the top left corner in key units, `w` and `h` the size (1 by default) and `r` a clockwise rotation in degrees about the key's centre. Matrix positions without a key are simply absent.

Keys that are not rectangles take a named outline. `[shapes]` holds each outline as a list of points in key units from the top left of the key's own box, before its rotation. A key names one with `shape` and mirrors it left to right with `flip`, so the two halves of a split board share one definition:

```toml
[shapes]
thumb-lower-1 = [[0.40, 0.92], [1.31, 0.92], [1.36, 0.01], [0.00, 0.00]]

[layout]
keys = [
  { at = [4, 7], x = 2.97, y = 5.15, w = 1.36, h = 0.92, shape = "thumb-lower-1" },
  { at = [4, 8], x = 11.87, y = 5.15, w = 1.36, h = 0.92, shape = "thumb-lower-1", flip = true },
]
```

The outline includes half the gap to the neighbouring keys, like the box of a rectangular key. `r` turns the outline and the legend together. The Defy positions and thumb outlines were measured from the keyboard drawing in Bazecor 1.14.0 at 66 px per key unit and simplified to corner points.

The schema and its validation are in [`keyboard-manifest`](../crates/keyboard-manifest/src/lib.rs). Unknown fields, keys outside the matrix, duplicate positions and empty layouts are build errors. The manifest holds no LED map: per key colours are not edited.

## Registry

The [`keyboards`](../keyboards/src/lib.rs) crate reads every manifest in its build script and generates one constant per keyboard, such as `keyboards::DYGMA_DEFY`, and `keyboards::ALL`, a `no_std` table of them. Use `keyboards::find(vendor, model)` on the host. Firmware reads fields of its own constant so the key layout stays out of the image: the Neuron takes its `Describe` vendor, model and matrix size from `DYGMA_DEFY`, and `dygma-device` takes the USB vendor and product IDs from it. Nothing is parsed at run time.

```sh
cargo xtask keyboards
cargo xtask firmware
cargo xtask firmware dygma/defy
cargo xtask firmware dygma/defy/neuron-wireless
```

`keyboards` lists what the registry holds. `firmware` builds every matching `[[firmware]]` entry in release mode. For the Defy this is the same build as `cargo neuron`.

## Add a keyboard

1. Create `keyboards/<vendor>/<model>/keyboard.toml` with the identity, USB IDs, matrix, features and one layout entry per key.
2. Add one thin crate per firmware binary beside it, add it to the workspace members and name it in a `[[firmware]]` entry.
3. Make the firmware report the same `vendor` and `model` in `Describe`.
4. Run `cargo test -p keyboards`, `cargo xtask keyboards` and `cargo xtask firmware <vendor>/<model>`.

The Configurator needs no change: it draws the new layout and offers the editors the manifest enables.
