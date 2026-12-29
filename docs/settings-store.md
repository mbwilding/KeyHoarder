# Settings store

KeyHoarder stores settings in its own versioned record. On the Defy the store leaves the original EEPROM pages untouched. A firmware installer can still erase settings. [Back up your layout](quick-start.md#first-installation) before changing firmware.

## Factory defaults

[Settings::DEFAULT](../crates/keyboard-settings/src/settings.rs) supplies the factory values for the Configurator and the firmware. It shares [tap and hold](../crates/keyboard-engine/src/gestures.rs), [mouse](../crates/keyboard-engine/src/pointer.rs), [shift](../crates/keyboard-engine/src/shift.rs), [idle](../crates/keyboard-engine/src/keyboard/idle.rs) and [brightness](../crates/keyboard-engine/src/lighting.rs) values with the engine. The manifests select the supported groups. Saved settings take precedence.

Both keys and underglow start at 255 wired and 128 wireless. Wired lights stay on. Wireless lights time out after five minutes, followed by five minutes before sleep on supported boards. Battery saving starts on. Auto Shift and Caps Word start off. The default Auto shift hold time is 175 ms. When enabled, Auto shift applies to ordinary letters, number row keys and punctuation without remapping. A short tap types the normal character. A longer hold types the shifted character. Keys with assigned hold actions keep those actions.

## Record

The [record encoder](../crates/keyboard-settings/src/model/record.rs) writes a 16 bit section identifier and a 16 bit length, followed by data padded to four bytes. Multi action entries come before keys so the decoder can resolve their aliases. The other sections contain macros, palette, colours, chords, lighting mode, settings, layout and layer names. The keyboard manifest controls which optional sections are saved.

Section 12 stores [typed settings](../crates/keyboard-settings/src/settings.rs). Each tag uses six bits for a stable field ID. The top two bits mean false, true, one byte or two little endian bytes, respectively. A reader can skip an unknown field without losing its place. Keep IDs unique and never reuse them. HID indices are local to the board and do not appear in flash. Earlier positional sections 7 and 11 are ignored. Back up any custom values with the matching client before an update.

The Wireless Defy writes 32 fields. ID 16 is retired. Five flags fit entirely in their tags. Fourteen values use one additional byte and thirteen use two. That makes 72 bytes of data plus the four byte section header. If a future group needs more IDs, give it a new section. The [capabilities](../crates/keyboard-settings/src/support.rs) also determine which struct fields are compiled for a device. A desktop or web build can model all boards.

`Model::decode_record` starts from defaults, skips unknown sections and keeps the default for any value outside its range. A newer firmware can therefore add sections without a migration. Layer names are up to 12 bytes of UTF-8 for each of the ten custom layers. The largest record is `MAX_RECORD`, under 8 KiB.

Section 13 stores the [LED map](../crates/keyboard-engine/src/lighting/colors.rs) in the same form used by the controller. Each LED selects one of 16 palette entries. The first index occupies the low four bits and the next occupies the high four. A full Defy map takes 890 bytes across ten layers. The RGBW palette retains all eight bits per channel. A larger palette would need a new map section. Section 5 is ignored.

Section 14 holds the [nice!view screen layouts](../firmware/shields/nice-view/src/layout.rs). The first byte identifies the format and default appearance. Version 2 stores 505 bytes per half. Each half has an enable flag, a background, a main page and optional overrides for startup and pairing. The left half also supports a Bluetooth slot page. Pages have up to 20 components each and share space with the image or animation for that half. Version 1 used 493 bytes per half. The firmware converts its combined connection bar into separate components on load. The right Corne controller also keeps its own copy in two alternating 4 KiB slots starting at `0x90000` on its own flash. Its payload starts with `NV1`. The left controller owns the authoritative settings record. The pairing key and Bluetooth bonds are separate.

The encoder omits only exact trailing padding. Macro bytes and packed colours end in zeroes, unused multi action words in `0xffff` and empty chord rows in six `255` words followed by three zeroes. Loading restores each tail even when replacing a longer live table. Interior padding stays intact. A full Defy record uses 6,976 bytes. Shorter records reduce the amount written, with no change to slot sizes or erase ranges.

[Host tests](../crates/keyboard-settings/src/tests.rs) check the full record, partial reads, truncated fields, unknown tags, edits spanning packed pairs and shorter records loaded over longer ones.

## Slots

The [`settings-store`](../crates/settings-store/src/lib.rs) crate is vendor neutral. It keeps one record in two alternating slots. The 24 byte slot header contains the magic number, format, sequence, length, payload CRC32 and header CRC32. The payload follows at offset 32. Loading picks the valid slot with the newest sequence and checks both CRCs.

Records end on a four byte boundary. The STM32F303 flash driver accepts writes in multiples of eight bytes. If the last write falls short, the store appends four erased bytes (`0xff`) to that write only. The recorded length, checksum and readback comparison exclude those bytes. Existing slots remain compatible.

The store commits a save in four steps.

1. Erase the slot that does not hold the current record.
2. Write the payload.
3. Write the header.
4. Read both back.

The previous record stays valid until the new header is complete. A host test simulates power loss during each page erase and word write. After each interruption the store must load either the old or the new record and accept another save.

The [Wired Neuron](../firmware/targets/defy-wired/src/lib.rs) uses two 16 KiB slots at flash offsets `0x1e0000` and `0x1e4000`. They sit above the application and below [Dygma’s EEPROM](https://github.com/Dygmalab/NeuronWired/blob/cb04c887d66ea3e283810bab6b6cee013143b323/memmap_mainProgram.ld).

See the [Wireless Defy flash map](devices/dygma/defy/memory.md#saving-settings) for page locations, power checks and erase timing. The [STM32F303 store](../firmware/boards/zsa-stm32f303/store.rs) handles the Voyager Classic and Moonlander.

## Boot and save

At boot the firmware loads the newest valid record. Without one it uses defaults and reports `ready`. Loading defaults leaves flash unchanged. To restore earlier settings, [open a backup](../apps/configurator/README.md#save-a-backup) in the Configurator and choose **Save changes**.

`SaveStatus` reports `ready`, `loaded`, `saved`, `failed`, `pending` or `disabled`. `Save` works from any state except `disabled` and `pending`, and replies once the record has verified or failed.

## Save tests

Run `cargo xtask alarm --first-save` with the [offline harness](harness.md). The [save tests](../qemu/alarm/save.rs) exercise the Neuron adapter using emulated flash and a synthetic profile.

| Case | Expected behaviour |
| --- | --- |
| Blank store or data in stock pages only | Load defaults and save to slot A without modifying stock pages |
| Repeated saves | Alternate slots and increment the sequence number |
| Corrupt newest record | Load the previous valid record, or defaults if neither is valid |
| Lost power, USB reset or changed data during a write | Report failure and keep any previous valid slot intact |
| Unsupported or conflicting loader addresses | Disable saves |

The emulator checks the 1 ms partial erase intervals, verifies that a completed save erases only the three pages of one slot and checks that the controller returns to read only mode.
