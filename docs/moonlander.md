# ZSA Moonlander Mark I

Choose **Keyboard Manager → Add virtual → ZSA Moonlander**. Export a backup to keep edits. The attached keyboard reported `ZSA Technology Labs`, `Moonlander Mark I`, USB `3297:1969` on 22 December 2026. The [manifest](../keyboards/zsa/moonlander/keyboard.toml) supports the virtual editor. There is no Moonlander firmware target or installer yet.

## Oryx defaults

The source is [ZSA’s Moonlander Default Layout](https://configure.zsa.io/moonlander/layouts/default/latest/0), layout `xbJpL`, revision `x9m4dK`. The Configurator counts layers from one. The saved names retain Oryx’s numbering.

| Oryx name | Configurator | Defaults |
| --- | --- | --- |
| Layer 0 | L1 | QWERTY, Caps Word, Hyper, Meh and dual function keys. The two inner toggles select Layer 1. Hold grave or the outer bottom right key for Layer 1. Hold semicolon for Layer 2. |
| Layer 1 | L2 | Symbols, function keys, number pad and lighting. The right inner toggle passes through to Layer 0. |
| Layer 2 | L3 | Mouse, media, browser back, audio, music and reset. |

An empty action stays unassigned. Only explicit transparent actions pass through. Oryx assigns no static layer or key lighting colours. Its three colour actions select `#f50909`, `#37ce00` and `#0075ff`. The virtual editor retains these actions, brightness, layer colour toggle, solid mode, hue, audio, music and reset as preview codes `0xf000..=0xf00c`. They have no firmware handlers. A simulated press of a dual function layer key selects its hold action immediately.

## Geometry

The drawing uses Oryx’s column pitch as one unit. Rows are 1.03 units apart. The tallest column is the fourth from each outside edge. The thumb clusters rotate 30 degrees in opposite directions. Each has one shaped key above three tall keys.

The five rows of sixteen positions are a logical matrix. The first three rows have seven switches on each side. Row four includes the shaped keys. Row five includes the other six thumbs. The 72 LED indices follow Oryx key order, left 0 through 35 and right 36 through 71. Verify switch wiring and LED order before using these indices on hardware.

```sh
cargo config-desktop --snap target/moonlander.png --scene moonlander --settle --size 1500x950 --scale 1
KEYBOARD=zsa/moonlander cargo test --locked -p keyboard-engine the_factory_layer
```
