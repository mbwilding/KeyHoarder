# Settings store

The Rust firmware stores settings in its own versioned record. The stock 2.6.0 pages stay untouched, so rolling back to stock still finds the last stock-format settings.

## Factory defaults

[Settings::DEFAULT](../crates/keyboard-settings/src/settings.rs) supplies the factory values for the Configurator and the firmware. It shares [tap and hold](../crates/keyboard-engine/src/gestures.rs), [mouse](../crates/keyboard-engine/src/pointer.rs), [shift](../crates/keyboard-engine/src/shift.rs), [idle](../crates/keyboard-engine/src/keyboard/idle.rs) and [brightness](../crates/keyboard-engine/src/lighting.rs) values with the engine. The manifests select the supported groups. Saved settings take precedence.

Both keys and underglow start at 255 wired and 128 wireless. Wired lights stay on. Wireless lights time out after five minutes, followed by five minutes before sleep on supported boards. Battery saving starts on. Auto Shift and Caps Word start off. The default Auto shift hold time is 175 ms. When enabled, Auto shift applies to ordinary letters, number row keys and punctuation without remapping. A short tap types the normal character. A longer hold types the shifted character. Keys with assigned hold actions keep those actions.

## Record

The [record encoder](../crates/keyboard-settings/src/model/record.rs) writes a 16 bit section identifier and a 16 bit length, followed by data padded to four bytes. Multi action entries come before keys so the decoder can resolve their aliases. The other sections contain macros, palette, colours, chords, lighting mode, settings, layout and layer names. The keyboard manifest controls which optional sections are saved.

Section 12 stores [typed settings](../crates/keyboard-settings/src/settings.rs). Each tag uses six bits for a stable field ID. The top two bits mean false, true, one byte or two little endian bytes, respectively. A reader can skip an unknown field without losing its place. Keep IDs unique and never reuse them. HID indices are local to the board and do not appear in flash. Earlier positional sections 7 and 11 are ignored. Back up any custom values with the matching client before an update.

The Defy writes 32 fields. ID 16 is retired. Five flags fit entirely in their tags. Fourteen values use one additional byte and thirteen use two. That makes 72 bytes of data plus the four byte section header. If a future group needs more IDs, give it a new section. The [capabilities](../crates/keyboard-settings/src/support.rs) also determine which struct fields are compiled for a device. A desktop or web build can model all boards.

`Model::decode_record` starts from defaults, skips unknown sections and keeps the default for any value outside its range. A newer firmware can therefore add sections without a migration. Layer names are up to 12 bytes of UTF-8 for each of the ten custom layers. The largest record is `MAX_RECORD`, under 8 KiB.

Section 13 stores the [LED map](../crates/keyboard-engine/src/lighting/colors.rs) in the same form used by the controller. Each LED selects one of 16 palette entries. The first index occupies the low four bits and the next occupies the high four. A full Defy map takes 890 bytes across ten layers. The RGBW palette retains all eight bits per channel. A larger palette would need a new map section. Section 5 is ignored.

The encoder omits only exact trailing padding. Macro bytes and packed colours end in zeroes, unused multi action words in `0xffff` and empty chord rows in six `255` words followed by three zeroes. Loading restores each tail even when replacing a longer live table. Interior padding stays intact. A full Defy record uses 6,976 bytes. Shorter records reduce the amount written, with no change to slot sizes or erase ranges.

[Host tests](../crates/keyboard-settings/src/tests.rs) check the full record, partial reads, truncated fields, unknown tags, edits spanning packed pairs and shorter records loaded over longer ones.

## Slots

The [`settings-store`](../crates/settings-store/src/lib.rs) crate is vendor neutral. It keeps one record in two alternating slots. Each slot starts with a 24 byte header: magic, format, sequence, length, payload CRC32 and header CRC32. The payload follows at offset 32. Loading picks the valid slot with the newest sequence and checks both CRCs.

Records end on a four byte boundary. The STM32F303 flash driver accepts writes in multiples of eight bytes. If the last write falls short, the store appends four erased bytes (`0xff`) to that write only. The recorded length, checksum and readback comparison exclude those bytes. Existing slots remain compatible.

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

The [board adapter](../firmware/dygma/defy/neuron-wireless/src/nvmc/store.rs) is enabled by `first-save`. Its boot buffer fits the slot payload so a longer record with unknown sections can still be checked. Saving only reserves the current maximum record size. It accepts settings reads, writes and erases only inside `0x6F000..0x75000`. It verifies each erased page and writes only to blank words while USB power is stable and the watchdog is stopped. The store is used only when the MBR and UICR agree on the loader at `0x77000`.

The Neuron erases each page in 100 intervals of 1 ms, keeping the cumulative 100 ms erase time. See the [nRF52833 flash specification](https://docs.nordicsemi.com/r/bundle/ps_nrf52833/page/nvmc.html?section=register.ERASEPAGEPARTIALCFG). A timer gives the wired scanners 1 ms to exchange data after each interval and before each batch of up to 16 words. A single executor yield could start another erase before a scanner retried. The separate Bluetooth peer store still uses ten 10 ms intervals. The [scanner replay](../firmware/dygma/defy/rp2040/src/board/tests.rs) checks both lighting and typing during saves.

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

The [save replay](../qemu/alarm/save.rs) advances the virtual RTC to each alarm. It requires at least 33 ticks between partial erases, checks the 1 ms duration register and applies a page erase after the hundredth interval. Each enabled save must erase exactly the three pages of one slot. All cases check that the stock pages and adjacent words are unchanged and that NVMC returns to read only mode.

## Image padding

The persistence trial build once ended exactly on a page boundary. Historical N2 programmes one word past a page aligned image, outside the requested erase. `neuron_inspect::elf::inspect` now appends one erased word in that case, so the erase covers the next page. `cargo xtask` and the trial guest apply the same rule. Previously pinned images were not page aligned, so their digests are unchanged.
