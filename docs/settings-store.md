# Settings store

The Rust firmware stores settings in its own versioned record. The stock 2.6.0 pages stay untouched, so rolling back to stock still finds the last stock-format settings.

## Record

`keyboard_settings::Model::encode_record` writes a sequence of tagged sections ([record](../crates/keyboard-settings/src/model/record.rs)). Each section has a 16 bit identifier, a 16 bit length and data padded to four bytes. The sections are multi-action entries, keys as user-facing key codes, macros, palette, colours, combos, LED mode, scalar settings in table order, layout (only custom, keyscan interval and default layer) and layer names. Superkeys come first so keys decode against their aliases. The scalars are stored by position, so a change to the table's order needs a new section identifier: they are section 11 since the tap-hold timing was merged, and section 7 from before is skipped.

`Model::decode_record` starts from defaults, skips unknown sections and keeps the default for any value outside its range. A newer firmware can therefore add sections without a migration. Layer names are up to 12 bytes of UTF-8 for each of the ten custom layers. The largest record is `MAX_RECORD`, under 8 KiB.

Host tests check range rejection, chunked key writes and table bounds. A configured model round trips, and a decoded record re-encodes to identical bytes.

## Slots

The [`settings-store`](../crates/settings-store/src/lib.rs) crate is vendor neutral. It keeps one record in two alternating slots. Each slot starts with a 24 byte header: magic, format, sequence, length, payload CRC32 and header CRC32. The payload follows at offset 32. Loading picks the valid slot with the newest sequence and checks both CRCs.

A save works in this order:
1. Erase the slot that does not hold the current record.
2. Write the payload.
3. Write the header.
4. Read both back.

The previous record stays valid until the new header is complete. A host test cuts power after every page erase and every word write of a full save. Each cut tears the interrupted operation, and every cut still loaded the old or the new record. Saving again afterwards also succeeded.

## Neuron layout

| Range | Use |
| --- | --- |
| `0x6F000..0x72000` | Slot A, three pages |
| `0x72000..0x75000` | Slot B, three pages |
| `0x75000..0x77000` | Stock 2.6.0 settings pages, never written by the Rust store |
| `0x77000` | Historical N2 loader |

The [board adapter](../keyboards/dygma/defy/neuron-wireless/src/nvmc/store.rs) is enabled by `first-save`. It accepts reads, writes and erases only inside `0x6F000..0x75000`. It erases a page in ten 10 ms partial erase slices and yields between slices, so each CPU stall stays bounded. It verifies that the page is blank afterwards. It writes only to erased words, and only while USB power is stable and the watchdog is stopped. The store is used only when the MBR and UICR agree on the loader at `0x77000`.

A stock update's sized erase reaches `0x72000` and clears slot A. That loses Rust settings only when stock firmware is deliberately reinstalled.

## Boot and save

At boot the firmware loads the newest valid record. Without one it starts from defaults and reports `ready`; the stock pages are never read for settings. Nothing is written until a save. Restore earlier settings with `cargo flash-neuron --restore` and `--save`.

`SaveStatus` reports `ready`, `loaded`, `saved`, `failed`, `pending` or `disabled`. `Save` works from any state except `disabled` and `pending`, and replies once the record has verified or failed.

## QEMU evidence

`cargo xtask alarm --first-save` runs 14 cases in the alarm guest with the real adapter. The guest maps flash as RAM and emulates partial page erase between executor turns. The profile is a synthetic fixture uploaded over the configuration interface. The fixture generator also writes a two-slot region built on the host with the same record and store code.

| Case | Setup | Result |
| --- | --- | --- |
| 42 | Blank store and stock pages, profile uploaded | Two saves verified, in slots A then B |
| 43 | Blank, defaults | First record verified |
| 44 | Profile in the stock pages | Defaults served, nothing migrated; save verified; stock pages unchanged |
| 45 | Preloaded record | `loaded`; readback matches; next save goes to slot B; slot A unchanged |
| 46 | VBUS lost during a save | `failed`; no header in slot A |
| 47 | A written word changed during a save | `failed` by read-back verification |
| 48 | Newer slot B with a corrupt payload | Falls back to slot A, `loaded` |
| 49 | Corrupt only record | `ready`; save replaces it in slot A |
| 50 to 52 | Loader word `0x75000`, mismatched UICR, or unknown loader | `disabled` |
| 53 | USB reset event during a save | `failed` |
| 54 | Preloaded record, VBUS lost while saving to slot B | `failed`; slot A unchanged |
| 55 | Three saves | Sequences 1, 2 and 3 alternate between slots A, B and A |

Every case also checks:
- exactly three pages were erased for each save;
- the stock pages and the words just outside the region did not change;
- NVMC was left read only.

## Image padding

The persistence trial build once ended exactly on a page boundary. Historical N2 programmes one word past a page aligned image, outside the requested erase. `neuron_inspect::elf::inspect` now appends one erased word in that case, so the erase covers the next page. `cargo xtask` and the trial guest apply the same rule. Previously pinned images were not page aligned, so their digests are unchanged.
