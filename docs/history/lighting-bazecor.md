# Bazecor lighting and Layer Lens

This is an offline source trace of [Bazecor v1.13.0](https://github.com/Dygmalab/Bazecor/tree/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src). Paths below are relative to `src/`. The local checkout is sparse. Read omitted files with `git -C official/Bazecor show v1.13.0:src/lens/main/raw-hid-listener.ts`. No application or keyboard was opened.

## Effect keys

`api/keymap/db/ledeffects.tsx:21..48` assigns Next to 17152, Previous to 17153 and Toggle to 17154. `lens/renderer/keycodes.ts:163..164` also labels both directions. The [effect selection tests](../lighting-stock.md#effect-selection) load the first two codes through a custom map. The [LED toggle tests](../lighting-stock.md#led-toggle) exercise 17154 through the same path. The backup restore path uses numeric mode 0 independently.

## Lighting over USB serial

[Device.ts](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/comms/Device.ts#L218-L233) writes a Focus command, optional space separated arguments and LF. The serial parser splits on CRLF, resolves on a line ending in a full stop and trims the preceding result. The command cache can satisfy reads and suppress unchanged writes. An apparent success in the editor cannot establish that an LED changed.

* [LayoutEditor.tsx](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/renderer/views/LayoutEditor.tsx#L264-L334) reads `palette` then `colormap.map`. On Apply, lines 685 to 695 await `keymap.custom`, `keymap.onlyCustom`, `colormap.map` then `palette`. The map is flattened in layer order. The normal Defy table has ten layers of 178 decimal indices into 16 colours.
* `api/parsers/palette.ts` consumes 64 decimal values in groups of red, green, blue and white. `api/color/RGBWtoRGB.ts` adds white to each channel and clamps to 255 for display. `RGBtoRGBW.ts` extracts the smallest RGB channel as white and subtracts it from all three channels on save. RGB `40 60 90` becomes `0 20 50 40`. Equivalent screen colours can produce different saved channel values.
* `renderer/views/Preferences.tsx` reads and writes `led.brightness`, `led.brightnessUG` and `idleleds.time_limit`. Its wireless settings and `renderer/views/Wireless.tsx` include `led.brightness.wireless`, `led.brightnessUG.wireless`, `led.fade`, `idleleds.wireless`, `idleleds.true_sleep` and `idleleds.true_sleep_time`. These use individual decimal arguments. The wireless save path repeats the first four calls.
* `api/backup/Backup.ts` filters `led.mode`, `led.theme`, `led.at`, `led.setMultiple`, `led.getMultiple` and `led.setAll` from the help derived backup list. The restore path ends with an uncached `led.mode 0`. The `led.mode 1` call in `renderer/controller/DeviceChecks/actions.ts` is specific to Raise.

## Defy LED indices

[Wireless hardware metadata](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/hardware-dygma-defy-wireless/index.ts#L36-L54) supplies the array lengths for parsing and the ranges for bulk painting. [Keymap.jsx](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/hardware-dygma-defy-wireless/components/Keymap.jsx) draws individual targets. A layer has 80 matrix positions and 70 key LEDs. The right side reverses columns within each row. Matrix position 15 selects LED 35.

| Target | Individual targets in Keymap.jsx | Bulk selection in LayoutEditor.tsx |
| --- | --- | --- |
| Left keys | 0 to 34 | 0 to 34 |
| Right keys | 35 to 69 | 35 to 69 |
| Left underglow | 70 to 122 | 70 to 123 |
| Right underglow | 175 down to 123 | 124 to 177 |
| Neuron | 176 | Included in right underglow |
| Last slot | No individual target for 177 | Included in right underglow |

The mismatch follows from `api/arrayFillNum.ts` using an exclusive end and the editor filling from the first through last metadata entry. See `LayoutEditor.tsx` lines 810 to 844 against `Keymap.jsx` lines 389 to 403 and 1931 to 3877. Preserve index 177 on readback. The editor alone cannot establish its electrical purpose or the packet order sent to a half.

## Layer Lens over raw HID

`renderer/App.tsx` reads uncached Focus `version`. `renderer/utils/versionRules.ts` coerces it to a semantic version. `versionRules.json` requires Defy 2.3.0 for the Lens UI. The [prototype version](bazecor-focus.md) remains below this threshold. The raw listener matches devices independently. `lens/shared/constants.ts` lists vendor `35EF` and Defy product IDs `0010` and `0012` in hexadecimal.

The [listener](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/lens/main/raw-hid-listener.ts) opens a vendor collection on usage page `FF00`, preferring usage `01` and accepting other usages on that page when no strict match exists. It reads device input with `node-hid`. There is no Lens subscription write. The listener requires at least five bytes in the whole buffer. It accepts magic `AA` at offset zero or one, then reads a type byte and a value byte. USB normally prepends report ID `05`. The parser ignores the ID value and trailing data. Use the [stock descriptor](../defy-2.6.0.md#embassy-usb-comparison) to determine the full USB report length.

| Hex prefix including USB ID | Source | [Controller behaviour](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/lens/main/overlay-controller.ts#L434-L465) |
| --- | --- | --- |
| `05 AA 01 vv` | 54112, Lens gesture | `01` toggles, `02` starts hold, `00` ends hold. `03` double tap is ignored. |
| `05 AA 02 nn` | Layer change | Select index `nn`. Optional automatic display on leaving the default layer and dismissal on return. |
| `05 AA 03 01` | 54113, Lens tap | Toggle visibility. |
| `05 AA 04 02` and `05 AA 04 00` | 54114, Lens hold | Show if hidden. Release hides only a window opened by a hold. |

The listener debounces by packet source and event value. Release uses 80 ms, tap and hold 150 ms each and double tap 400 ms. Layer changes bypass that filter. `hw/overlay.ts` assigns the three key codes. `hw/rf.ts` also names 54112 as RF status. The key picker and `lens/renderer/keycodes.ts` interpret it as Lens. `renderer/modules/KeysTabs/LayerLensTab.tsx` hides 54112 inside Superkeys, permits 54113 in slots 0, 1 and 3, and permits 54114 in slots 1, 2 and 4.

`lens/main/overlay-controller.ts` loads the active board's latest backup through `lens/main/backup-reader.ts`. The model includes the default layer, keymap, palette, colour map, Superkeys and combos. `lens/renderer/DefyKeyboardView.tsx` uses separate key and LED indices from `geometry-defy.ts`. A stale backup can therefore display stale colours even when layer events arrive correctly. The HID packets carry events. Screen colours come from the saved model.
