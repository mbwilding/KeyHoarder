# Defy Wireless Focus storage queries

The [Rust handlers](../crates/defy-core/src/focus/storage.rs) model the storage queries in the [2.6.0 release](defy-2.6.0.md#source-revisions). They compute the stock layout at compile time. They never read or write flash. The [original Rust client](https://github.com/mbwilding/dygma-focus/blob/c5fe46e7977a522d292b0e022c5195c177f890dc/crates/focus/src/api.rs#L394-L417) reads all three as strings and also exposes a raw contents setter. Bazecor [excludes these commands from its settings backup](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/backup/Backup.ts#L173-L264).

| Query | Rust body before `\r\n.\r\n` | Meaning |
| --- | --- | --- |
| `settings.crc` | `7418/0` | Calculated stock layout CRC, slash, zero for unsealed settings. No trailing space. |
| `eeprom.contents` | Empty | Zero logical bytes. Supplying arguments leaves all settings unchanged. |
| `eeprom.free` | `-6856 ` | Logical length minus allocated bytes, in signed decimal with a trailing space. |

The CRC pair is a prototype choice. It keeps the calculated stock reference visible and uses the [unsealed return value](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/plugin/EEPROM-Settings.cpp#L70-L75) for the absent stored CRC. `settings.valid?` remains false. A stock device with a matching sealed layout would return `7418/7418`. Neither value is a reading from this keyboard. A [previous observation](recovery.md#backup-evidence-on-17-december-2026) confirmed only the empty contents response.

## Why the length is zero

The [Defy keyboard manager](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.h#L172) uses `Flash<StorageProps>`. The [inherited properties](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/Base.h#L65) select [length zero](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/driver/storage/Base.h#L24-L51). The [EEPROM backend](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/EEPROM/EEPROM.cpp#L212-L242) separately allocates 8,192 bytes for two pages. Subtracting 6,856 from that physical size gives 1,336 bytes of arithmetic headroom. Focus never reports that figure. No bootloader or storage addresses can be inferred from these responses.

The released application passes `0x2000` to EEPROM setup at `0x48248` and reads the four byte header at `0x48252..0x48260`. The [contents loops](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/plugin/EEPROM-Settings.cpp#L218-L255) both disappear in the binary. The branch at `0x48514` goes straight to the end of line check at `0x48542`. At `0x48522..0x48532` the free query negates the allocation counter at `0x20009BC4` and prints it in base ten. The signed formatter emits the minus sign at `0x3D5E2`. Other builds can implement raw EEPROM writes. Do not send a setter to hardware to check this behaviour.

## Layout derivation

Addresses below refer to the decoded combined image starting at `0x27000` with SHA256 `1c84ea8e17a5e8d74a6e7885f63d924027bb403782a0e86d86d740449e0b7c06`. Follow the [plugin order and setup](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/mainDefy.cpp#L353-L425) through `0x3E900`, `0x443C4` and `0x3E7F0`. Each address in the table is a call or tail branch to the [slice allocator](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/plugin/EEPROM-Settings.cpp#L131-L151). The first argument holds the size.

| Allocation | Offset | Bytes | Call site |
| --- | ---: | ---: | --- |
| Header | 0 | 4 | Initial counter |
| Half specifications | 4 | 80 | `0x3F20C` |
| Superkey actions | 84 | 1548 | `0x47118` |
| LED fade | 1632 | 1 | `0x49210` |
| Idle lighting | 1633 | 16 | `0x48B1E` |
| Mouse | 1649 | 10 | `0x49CC0` |
| Battery saving | 1659 | 1 | `0x42020` |
| RF power | 1660 | 1 | `0x431AC` |
| BLE data | 1661 | 234 | `0x427E8` |
| Keyscan interval | 1895 | 1 | `0x442E8` |
| Brightness | 1896 | 5 | `0x442F4` |
| Ten custom keymaps | 1901 | 1600 | `0x47EEC` |
| Palette | 3501 | 64 | `0x40524` |
| Ten packed colour maps | 3565 | 890 | `0x40542` |
| Qukeys | 4455 | 5 | `0x4AE7E` |
| Superkey configuration | 4460 | 14 | `0x466EE` |
| Macros | 4474 | 2048 | `0x4604C` |
| Appended combos | 6522 | 326 | `0x45DAE` |
| Appended Auto Shift | 6848 | 4 | `0x44BDA` |
| Appended Caps Word | 6852 | 4 | `0x45112` |

At `0x482B0` the allocator updates the [layout CRC](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/plugin/EEPROM-Settings/crc.cpp) with each of the 16 regular sizes as a little endian 16 bit word. The header and appended slices are excluded. The appended allocator at `0x482E8` only advances the counter. The algorithm is CRC16/ARC with initial value zero, polynomial `0x8005`, reflected input and output and no final XOR. The routine at `0x48588` leaves 24,376 before bit reflection at `0x48560`, yielding 7,418. Changing a key or a setting leaves this calculation unchanged.

At `0x4829C` the stored CRC getter returns zero until sealed. The [seal routine](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/plugin/EEPROM-Settings.cpp#L100-L129) at `0x48394` finalises the calculated CRC. For version 1, a stored word of `0xFFFF` is replaced with the calculated value. A previous nonmatching word stays in place. At `0x48454..0x4847E` the firmware prints both decimal words separated by a slash.

Run `cargo test --locked -p defy-core focus::storage` for offline query and write isolation checks.
