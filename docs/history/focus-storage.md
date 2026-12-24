# Defy Wireless Focus storage queries

The [Rust handlers](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/storage.rs) model the storage queries in the [2.6.0 release](../defy-2.6.0.md#source-revisions). They compute the stock layout at compile time. They never read or write flash. The [original Rust client](https://github.com/mbwilding/keyboard-focus/blob/c5fe46e7977a522d292b0e022c5195c177f890dc/crates/focus/src/api.rs#L394-L417) reads all three as strings and also exposes a raw contents setter. Bazecor [excludes these commands from its settings backup](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/backup/Backup.ts#L173-L264).

| Query | Rust body before `\r\n.\r\n` | Meaning |
| --- | --- | --- |
| `settings.crc` | `7418/0` | Calculated stock layout CRC, slash, zero for unsealed settings. No trailing space. |
| `eeprom.contents` | Empty | Zero logical bytes. Supplying arguments leaves all settings unchanged. |
| `eeprom.free` | `-6856 ` | Logical length minus allocated bytes, in signed decimal with a trailing space. |

The CRC pair is a prototype choice. It keeps the calculated stock reference visible and uses the [unsealed return value](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/plugin/EEPROM-Settings.cpp#L70-L75) for the absent stored CRC. `settings.valid?` remains false. A stock device with a matching sealed layout would return `7418/7418`. Neither value is a reading from this keyboard. A [previous observation](../recovery.md#backup-evidence-on-17-december-2026) confirmed only the empty contents response.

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

## Host settings images

The [host model](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image.rs) accepts an 8,192 byte RAM buffer. It is excluded from ordinary firmware builds and available to the explicit ARM replay. The query table above describes the firmware and a fresh host session. No image was read from the Neuron.

```rust
use defy_core::focus::{Focus, image};

fn cold_start(focus: &mut Focus) -> Result<Focus, image::Error> {
    let mut bytes = [0xff; image::SIZE];
    image::save(focus, &mut bytes)?;
    image::restore(&bytes)
}
```

* `seal` only initialises the header. Byte zero packs the default layer and the high bit for custom layers only. Version 1 and the little endian layout CRC follow. An incompatible header stops the save before any bytes change.
* `save` finishes pending role conversions and overlays committed settings. It preserves half specifications, BLE data, padding, unrelated role fields and the unused tail in the supplied buffer. Keep that buffer between saves. A fresh buffer cannot reconstruct those bytes.
* `restore` validates the header, scalar fields and combo structure before returning a fresh session. It rebuilds aliases and transparency, caches the [scan interval](focus-hardware.md#hardwarekeyscaninterval) and marks keyboard and lighting settings for application. Only an explicit interval setter queues command 11. Incomplete commands, active gestures and transient layer changes disappear.
* After save and restore, `settings.crc` returns `7418/7418`. The model sets `settings.valid?` true on explicit save and false on a fresh load. The [stock validity flag](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/plugin/EEPROM-Settings.cpp#L26-L129) starts clear and is set by an update. Matching an existing CRC alone does not set it. Neither query establishes payload integrity.

The [byte tests](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/tests.rs) cover two cold starts, keymap flags before codes, little endian Superkeys, inverted RGBW, packed palette indices, millisecond timers and appended records. The [Bazecor fixture](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/tests/bazecor.rs) restores 42 of 43 synthetic settings. In libraries revision `10edd2a`, `RF_manager/Radio_manager.cpp:109..121` leaves `wireless.rf.channelHop` in RAM. It resets to zero. The private export also passed in memory. These tests exercise the Rust model against source expectations. Stock boot repairs and arbitrary corrupted table contents remain unverified.

## Interrupted rewrites

[Stock EEPROM](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/EEPROM/EEPROM.cpp#L328-L523) marks a dirty commit pending and restarts its timer. The [main loop](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/mainDefy.cpp#L439) supplies 1,000 ms. The [reset path](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/mainDefy.cpp#L505-L518) also flushes pending data. Update requests erasure of both [settings pages](../memory.md) before writing the RAM buffer. Both pages belong to one image.

The offline test erases a disposable buffer and tries every ascending four byte prefix through 8,192 bytes. For this fixture the strict reader rejects every cut before byte 6,856. With legacy defaults enabled, all 513 prefixes from 4,472 through 6,520 bytes pass despite losing the final macro byte and a changed combo window. Only use `restore_legacy` with independent evidence of an older backup. The simulation assumes ordered whole words. It cannot establish actual programming order, detect all corruption or recover erased settings.

```sh
cargo test --offline --locked -p defy-core --lib focus::image
cargo test --offline --locked -p defy-core --test bazecor
```

## Deferred commits and reset

The [stock replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/eeprom.rs) keeps the working buffer separate from two simulated pages. The [Bazecor replay](#focus-commit-requests) feeds it one completed command at a time.

A changed buffer sets the dirty flag. A dirty commit marks an update pending and restarts the timer. On startup and after a periodic check expires, the next loop sample starts a fresh period. [Kaleidoscope time expiry](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/Runtime.h#L121-L125) uses unsigned subtraction and a strict greater than comparison. At 1,000 ms nothing happens. At 1,001 ms the next poll can request an erase. Tests cross the 32 bit timer wrap. A pending update writes the current buffer, including edits since the last commit. Success clears the pending flag but leaves the dirty flag set until a fresh boot, so another commit can schedule a redundant rewrite.

| Injected result | Stock control flow in the host replay |
| --- | --- |
| Write request rejected after erase | Pages remain erased. RAM stays pending for the next timer period or immediate reset flush. |
| Write request rejected during reset flush | Reset proceeds without a second attempt. The pending RAM copy disappears. |
| Erase request rejected | The code still requests a write. Assuming programming can only clear bits, a successful callback can leave stale yet structurally valid settings. |
| Accepted operation with a failed callback | The [error path](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/EEPROM/EEPROM.cpp#L171-L205) leaves the completion flag clear. The replay reports a blocked wait. |

The [failure tests](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/tests.rs) model control flow with injected outcomes. They do not predict flash contents after a callback error, watchdog timing or actual hardware behaviour. For production, stop on erase failure, bound waits, verify written bytes and avoid acknowledging a durable save or initiating a planned reset on failure.

## Focus commit requests

The [host replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/eeprom.rs) records accepted setters after an explicit image save or restore. Call `Eeprom::capture` after each completed frame. Its return value reports a commit request. Only a dirty buffer schedules an update. The model serialises the current settings into a copy of the buffer and retains unrelated bytes. It combines multiple commits within one command at the same simulated loop timestamp.

The following references use [Kaleidoscope revision 9b1fc45](https://github.com/Dygmalab/Kaleidoscope-Dygma/tree/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/plugin) and [WirelessLibs revision 10edd2a](https://github.com/Dygmalab/NeuronWirelessLibs/tree/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136).

| Bazecor setters | Count | Source of commit |
| --- | ---: | --- |
| Default layer and custom layers only | 2 | `EEPROM-Settings.cpp:78..98,161..165` updates header validity |
| Custom keymap and Superkey map | 2 | `EEPROM-Keymap.cpp:143..157`, `KeyRoleManager.cpp:364..367,599..600,654..671` includes remapping |
| Superkey timing and Qukeys | 9 | `SuperkeysHandler.cpp:103..106,414..482`, `Qukeys.cpp:534..605` |
| Combos, Auto Shift and Caps Word | 8 | `CombosDygma.cpp:797..843,854..883,989..1027` saves each entry then count. `AutoshiftDygma.cpp:422..437`, `CapsWordDygma.cpp:235..256` |
| Brightness, fade, palette and colour map | 7 | `device/dygma/keyboardManager/KeyboardManager.cpp:267..308`, `LEDControlDefy.cpp:408..422`, `LED-Palette-Theme.cpp:122..179` |
| Idle and sleep | 4 | `IdleLEDsDefy.cpp:176..257` |
| Macros and mouse | 8 | `DynamicMacros.cpp:313..315`, `MouseKeys.cpp:203..330` |
| Battery saving and RF power | 2 | `Battery_manager/Battery.cpp:162..163`, `RF_manager/Radio_manager.cpp:98..103` |
| RF channel hopping | 1 | `RF_manager/Radio_manager.cpp:109..121` changes RAM only |

The image replay also covers `hardware.keyscanInterval` outside the backup list (`KeyboardManager.cpp:273..282`). RF power uses the [low byte and accepts zero through two](../connection.md#rf-startup-and-focus-power). Stock checks the **previous** `superkeys.waitfor` value against 2,000, so a write of 2,000 can prevent subsequent edits. The [wait guard](#superkey-timing-setters) applies to live and image sessions. A query, transient action or final `led.mode 0` leaves the deadline alone.

The [backup tests](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/tests/bazecor.rs) follow [Bazecor ordering](bazecor-focus.md#backup-and-restore) with synthetic 10 ms intervals. At each of 43 synthetic and 35 private settings, independent copies simulate a planned reset and a pause past the deadline. Both yield identical pages. The uninterrupted run keeps the original pages until the final timeout. A power cut before a flush loses pending changes. A long pause can persist just the completed prefix of a restore.

The Rust parser stages an unfinished keymap line without changing the buffer or delaying a previous save. [Stock FocusSerial](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/plugin/FocusSerial.cpp#L35-L55) dispatches after reading the command name and handlers consume arguments from serial. The replay does not establish stock behaviour inside a stalled line, exact scalar coercion, or physical write timing.

## Cooperative settings writer

The [Rust writer](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/writer.rs) models an alternative to the stock update loop on disposable host pages. Open a valid image, feed the embedded Focus parser and poll after each frame. A caller must also poll on each timer, completion or requested yield. No flash driver, physical address or reset instruction is involved.

* The writer keeps a single 8,192 byte snapshot alongside Focus. It waits for more than 1,000 ms of quiet, or starts preparation immediately on a planned reset request. Preparation yields after each remap step, four scalar lookups, 64 key words, 64 palette components or colour pairs, 256 macro bytes or eight combo records. It compares up to 256 bytes per poll and skips unchanged saves.
* A newer edit can restart preparation before the first erase request. After submission the snapshot stays fixed. Further edits stay in Focus for a subsequent save. Reset readiness requires all pending work to finish.
* The caller erases both simulated pages. The writer verifies all erased bytes, supplies 32 body writes of at most 256 bytes, checks the body and erased header, then supplies the four byte header and verifies all 8,192 bytes again. The layout CRC stays compatible. An interruption can still destroy the only copy. This design provides no rollback or protection against later corruption.
* Prototype limits are three attempts with a 50 ms retry delay and a 500 ms timeout per request. These are simulation choices. Rejection, confirmed callback failure or a readback mismatch retries from erase. A timeout stops further work because the previous operation may still be active. Stale and duplicate completions are ignored. A terminal fault blocks planned reset.

[Fault injection](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/writer/tests.rs) covers both callback orders at timeout, timer wraparound, bad erase, body and final readback, repeated rejection and interrupted preparation. All 34 erase and program requests were interrupted by an edit and reset request under success, rejection and failed completion, giving 102 cases. For an ordered rewrite with both pages already erased, the strict reader rejected all 2,048 incomplete word prefixes before the header. This does not model a torn header word, interrupted erase or the stock boot repair path.

## Cold starts over emulated USB

The [CDC tests](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/persistence.rs) pass a host Focus session through the Embassy transport, stop that transport, drive the writer and open a fresh session from the verified bytes. The transport and storage polls run in separate phases. A blocked acknowledgement followed by bus reset preserves the accepted edit and drops the unprocessed second command. An incomplete keymap replacement leaves the previous map active after a simulated cold start.

The [two socket test](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired.rs) checks both cable assignments, the palette, ten layers of key and underglow colours per hand, brightness and a custom Ctrl+P chord in both release orders. The private backup test checks 35 entries after USB reset and again after a simulated cold start in memory. No private fixture is stored by the tests.

```sh
cargo test --offline --locked -p defy-core --lib focus::image
cargo test --offline --locked -p dygma-neuron-wireless --test usb persistence
```

When the halves connected before USB configuration the original replay sent a blank palette. At `e03c196` the replay applies the restored settings before starting USB. With both cable assignments, the halves now get the saved palette and layer tables while brightness is off. Connecting USB enables saved brightness and layer 2. Layer Lens reports layer 2, a held key on that layer reaches HID, and a second USB reset restores the hold without duplicating the layer notification. This is a mock startup sequence.

## ARM settings replay

The [QEMU example](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/settings.rs) runs against disposable RAM under the `settings-replay` feature. Ordinary firmware builds exclude the image module. The replay pends two interrupts, polls one writer step and services both SPI status polls. The measurements count guest instructions from injection to each socket rearm. The simulated erase, program copy and completion callback run after both rearms. This does not measure NVMC stalls, radio contention, time in microseconds or simultaneous CDC traffic.

| Workload | Before alias batching at `67dc9ab` | After batching at `98f9285` | After scalar indexing at `a675157` | Final polls |
| --- | ---: | ---: | ---: | ---: |
| Idle | 479 / 873 | 479 / 873 | 479 / 873 | 1 |
| Unchanged brightness | 3,499 / 3,893 | 3,499 / 3,893 | 2,313 / 2,707 | 97 |
| Changed brightness | 3,499 / 3,893 | 3,499 / 3,893 | 2,313 / 2,707 | 203 |
| 800 converted keys, one alias | 5,989 / 6,383 | 3,499 / 3,893 | 2,497 / 2,891 | 295 |
| Same keys, 70 eligible aliases | 8,296 / 8,690 | 3,499 / 3,893 | 2,383 / 2,777 | 303 |

Both final runs agreed across 899 paired polls. The initial attempt to open a writer from a returned Focus value used stack below the application RAM boundary. Loading the fresh Focus directly and isolating writer construction fixed the overlap. The final instruction trace sampled SP down to `0x2000FB78` with a linked floor of `0x2000941C` and top of `0x20020000`. The standalone replay used 66,696 bytes of stack with 26,460 bytes spare. Its stack includes simulated pages, writer, Focus and bridge. This is a different allocation from the firmware. Do not infer that another writer fits alongside the running application.

### Repeat the ARM checks

Run in the development shell. Keep the replay ELF off hardware.

```sh
set -eo pipefail
cargo build --offline --locked --release -p neuron-inspect --example focus-trace
cargo build --offline --locked --release --target thumbv7em-none-eabihf \
  -p dygma-neuron-wireless --features settings-replay --example focus-replay
elf=target/thumbv7em-none-eabihf/release/examples/focus-replay
objcopy -I elf32-little -O binary --only-section=.vector_table "$elf" target/settings-vectors
floor=$(nm "$elf" | sed -n 's/ .* _stack_end$//p')
guest=(qemu-system-arm -machine mps2-an386 -kernel "$elf" -nographic -monitor none
  -serial none -nic none -no-reboot -accel tcg,one-insn-per-tb=on
  -device loader,file=target/settings-vectors,addr=0,force-raw=on -D /dev/stdout)
timeout 90s "${guest[@]}" -d exec,nochain | target/release/examples/focus-trace --settings
timeout 90s "${guest[@]}" -d cpu,exec,nochain | target/release/examples/focus-trace --settings-stack "$floor"
```

## Concurrent USB and storage

After erase submission, [the writer](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/writer.rs) can lend Focus to CDC and the frozen snapshot to a separate transfer poller. The transfer can finish but cannot authorise reset. Poll the joined writer again to collect newer edits and start their quiet timer or flush a requested reset. Preparation still needs exclusive access to Focus.

The [dual socket replay](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/tables.rs) starts saving brightness 62, accepts 94 with blocked CDC and HID writes, handles staggered Ctrl and P and resets the USB bus. It then drives 84 colour map upload and 84 readback turns with dense typing, 84 macro taps and three checked HID reports per turn. The simulated clock advances 4 ms per turn. Success and a rejected erase followed by retry each preserve the first snapshot, then flush the new brightness and colours before reset. Losing the callback after erase leaves blank pages. USB continues, the late callback is ignored and reset stays blocked.

Repeating the separate ARM benchmark at `a67605e` gave maxima of 476 / 870 for idle, 2,320 / 2,714 for either brightness case, 2,494 / 2,888 for one alias and 2,380 / 2,774 for 70 aliases. Poll counts were unchanged. Minimum SP was `0x2000FB70`, with 66,704 bytes used and 26,452 spare. The concurrent test checks host ordering only.

## Torn headers and staged recovery

The [interruption tests](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/writer/tests.rs) at `9893b45` show why writing the header last is insufficient. With intended flags zero, 25 other byte values pass strict startup. These include layer sentinels and the custom layout bit. The other three header bytes each require their exact value. Erasing either whole page failed validation. All 511 cumulative aligned four byte cuts inside the macro table still passed, with changed macro data.

The [offline journal](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/journal.rs) at `298d213` keeps the stock 8,192 bytes intact. It assumes two extra staging pages and a separate erase page for a single decision bit. It copies and checks the candidate before selecting staging, replaces and checks the primary copy, then erases the marker. A restart completes a selected staging copy before another save. Unchanged images skip the copy. The journal exercises the protocol independently of the cooperative writer.

Every one of 8,194 simulated boundaries selected the entire old or new image. Restarting at the switch also passed all 4,097 recovery boundaries. The synthetic and private Bazecor replays compared whole images after every boundary for each changed command. A cut during a multi-command restore can still leave an earlier complete command saved.

This model assumes erasure affects only the target, marker reads resolve to one of two reliable states, and verified bytes stay intact. Erase steps are synthetic four byte increments. Stock firmware cannot follow this marker. No extra pages have been identified or reserved. Do not deploy this scheme or assume that the arithmetic tail of a stock image is free.

## Stock startup repairs

The [host comparison](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/boot.rs) at `44d4283` takes an explicitly sealed image. It returns the running Focus settings and a separate simulated EEPROM buffer. It never changes its input. Ordinary restoration and the writer still use strict decoding. The comparison covers Focus fields only. It leaves pairing, half specifications and opaque bytes alone. It omits the timing of startup commits and requires the repaired values to fit the Rust representation.

In Kaleidoscope `9b1fc45`, check these paths under `src/kaleidoscope` against the [release disassembly](../lighting-stock.md).

* `plugin/MouseKeys.cpp:337..400` tests the speed byte when deciding whether to reset the speed limit. `driver/storage/Flash.h` accepts one byte in update. At `0x49D9E..0x49DAC` the speed delay default is loaded as a halfword and passed through a byte temporary. Starting with erased delays gives 1, 64 and 50 ms at runtime but leaves the high bytes erased. A second boot from that buffer loads 65,281, 65,344 and 65,330 ms.
* `plugin/Qukeys.cpp:611..649` accepts up to 60,000 ms. At `0x4AE9E..0x4AEA8` and `0x4AEFE..0x4AF0C` the repair again writes one byte. An erased timeout becomes `0xFFFA` so startup keeps using 250 ms.
* `device/dygma/keyboardManager/KeyboardManager.cpp:240..265` compares a halfword with 255 at `0x44312..0x44318`. A scan interval of 255 resets to 15 only when the first brightness byte is zero. A nonzero brightness flag then resets all four brightness values.
* `plugin/IdleLEDsDefy.cpp:162..172`, `LEDControlDefy.cpp:165..179` and `SuperkeysHandler.cpp:89..101` use the wired timer, fade and hold start sentinels. WirelessLibs `10edd2a` checks specifically for 255 in `Battery_manager/Battery.cpp:229..236` and `RF_manager/Radio_manager.cpp:37..49`.
* `plugin/CombosDygma.cpp:929..981` keeps a valid window when replacing incompatible entries. An excessive count alone clears only the count. `AutoshiftDygma.cpp:398..418` and `CapsWordDygma.cpp:207..232` repair individual out of range fields.

Both Bazecor fixtures produced unchanged buffers and matching readbacks through two starts. In contrast, the [word cut sweep](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/boot.rs) at `0fc739a` explicitly applies header initialisation and sealing before comparing plugin repairs. With either header order, 2,046 of 2,048 body prefixes passed, including 1,628 missing the final macro byte. The two failures at offsets 1,644 and 1,648 reflect torn millisecond timers that Rust cannot represent. Stock reads 32 bit milliseconds and divides by 1,000 for Focus. An erased header lost custom mode and default layer 3 in every accepted case. This is a source model of the Focus fields, not evidence that a physical keyboard boots successfully. Never use resealing as a recovery check.

## Split timing setters and reset during remapping

Kaleidoscope `9b1fc45` reads the low and high bytes separately in `Qukeys.cpp:530..552` and the three delay setters in `MouseKeys.cpp:211..310`. `FocusSerial.h:72..84` narrows a parsed integer to the destination width. In contrast, Bazecor `9ec3931` sends a single decimal value from `Preferences.tsx` and restores text in `Backup.ts:437,556`. The Rust client `c5fe46e` also sends a single number in `api.rs:909,989`.

Rust at `2a93973` accepts both forms for these four fields. It preserves a single 16 bit decimal value and rejects oversized byte pairs and extra arguments. Stock can truncate a single value over 255 or use the last extra byte. The [CDC test](../../firmware/dygma/defy/neuron-wireless/tests/usb/lighting/tap_hold.rs) restores both `1 2` and `513` as 513 ms. A key pressed at 1 ms emits no Ctrl at 514 ms, emits Ctrl at 515 ms and releases cleanly.

The [dual socket test](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/tables.rs) at `68e6901` resets USB with the acknowledgement blocked or after each of nine alias batches. Each case either flushes immediately or reconnects first. All 20 runs checked all 800 big endian key words, cold readback and a subsequent replacement. Both sockets service status polls during the interrupted session. The flush uses simulated pages after ending that session.

## Live preparation and blocked replies

The [CDC replay](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/saves.rs) through `d17fc2e` polls the writer on USB reads, while sending an empty acknowledgement and while waiting for a configured bus. The host drives the clock. A second poller can advance an already submitted transfer when the parser is borrowed for a table reply. The harness permits one storage step per turn and requires both sockets to rearm.

* A brightness change after 35 preparation steps restarts the quiet interval. At exactly 1,000 ms nothing is erased. One millisecond later the accepted edit saves without a partial macro upload. Terminating the upload causes a second save. A bus reset discards the incomplete line.
* A blocked acknowledgement allows the frozen snapshot and then a second edit to finish before reset. The trailing command remains unprocessed. A blocked keymap read still allows the frozen transfer to finish. Preparation of a fresh image needs access to Focus and can wait for a long table reply.
* Reset, suspend and VBUS loss each allow an accepted edit to save before reconnect, with a blocked acknowledgement or an incomplete following command. The model assumes continued processor power. Loss of processor power is covered separately by the interruption tests.

The standalone ARM trace at `dd96eac` kept the same 899 paired polls, 66,704 stack bytes and 26,452 bytes spare. Brightness maxima fell by one instruction to 2,319 / 2,713. Other maxima were unchanged. The live USB tests use host mocks and immediate successful storage callbacks. No simulated success authorises a physical write.

## ARM USB and settings together

The [combined example](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/settings_usb.rs) uses the Embassy transport, mock endpoints, one parser, two status interrupts and a RAM image. At `3eac1b8` the USB future also reserved a default parser. The trace used 88,480 stack bytes and left 4,676 spare. Sharing the writer parser at `ea5fe07` used 66,856 bytes and left 26,300 spare. The matched comparison at `060dbff` used 66,912 bytes and left 26,244 spare. These figures include replay infrastructure and do not estimate the running firmware stack.

The host sends a brightness edit and waits through preparation and simulated erase. Each measured turn then runs one USB poll and at most one storage step. The measurement includes RAM program copies, verification and callbacks. It excludes the simulated erase and physical flash latency. Each run checks all 33 program requests, the original brightness snapshot, unchanged saved colours and the CDC byte count. The colour upload changes live settings while the first snapshot remains frozen.

The [analyser](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/neuron-inspect/examples/focus-trace.rs) checks equal poll counts. Combined service injects both interrupts before USB and rearms after storage. Split service polls both sockets between USB and storage and again after storage. The same replay runs twice with arrivals before USB and before storage. Values are peak guest instructions to each socket rearm.

| Workload | Turns | Combined at `09b3f10` | Combined at `060dbff` | Split USB | Split storage |
| --- | ---: | ---: | ---: | ---: | ---: |
| Idle | 129 | 2,703 / 3,097 | 1,319 / 1,713 | 820 / 1,214 | 983 / 1,377 |
| Macro read | 129 | 5,996 / 6,390 | 4,611 / 5,005 | 4,089 / 4,483 | 983 / 1,377 |
| Colour read | 129 | 5,996 / 6,390 | 4,564 / 4,958 | 4,089 / 4,483 | 983 / 1,377 |
| Colour upload | 170 | 5,436 / 5,830 | 4,063 / 4,457 | 3,563 / 3,957 | 983 / 1,377 |

The 16 byte comparison cut total combined work from 2,647,532 to 2,098,056 instructions. Four and eight byte trials took more total work. Special handling for a short tail saved 27 instructions at the macro peak but increased total work. The simpler tail comparison stays. All 32,768 single byte changes were detected across four verification phases. Split service took 2,276,639 instructions with arrivals before USB. Prefer it for latency when a transfer is active. Neither policy is installed on hardware.

The standalone replay at `060dbff` repeated all 899 paired polls with 26,452 stack bytes spare. Both brightness peaks fell to 1,240 / 1,634. Other peaks were unchanged.

To repeat the combined check, set `export DEFY_SETTINGS_USB=1` before the [ARM commands](#repeat-the-arm-checks), use `--settings-usb` instead of `--settings` and allow 180 seconds for the stack trace. Unset the variable and rebuild for standalone measurements.

## Dense typing during ARM saves

The [USB replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/settings_usb.rs) alternates paired grants with 278 paired key transfers. Both matrices switch between 40 and 80 held positions in total. Each data turn advances the keyboard by one millisecond, with a 140 tap macro on usage 100. The storage clock advances independently before each save. Setup, erase and final drain are outside the timing window.

Peak guest instructions to rearm the second socket follow. At each turn the comparison takes the slower split result for each socket separately. Both sockets improved on all 557 turns with and without the stall. Only two arrival points were sampled. The upload includes turns after storage finishes, when the combined path still checks for work. Guest instruction counts do not establish physical latency.

| Workload | Combined at `d649c8e` | Split USB | Split storage | Combined with HID stall build at `2a687c5` | Split USB | Split storage |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Idle | 3,446 | 2,993 | 1,961 | 3,445 | 2,993 | 1,960 |
| Macro read | 6,781 | 6,233 | 2,023 | 6,780 | 6,233 | 2,022 |
| Colour read | 6,712 | 6,233 | 1,961 | 6,711 | 6,233 | 1,960 |
| Colour upload | 6,359 | 5,859 | 2,023 | 6,358 | 5,859 | 2,022 |

Only upload polls 11 through 58 block HID writes. The 16 report playback window slows the macro while physical input continues. After draining queued reports without advancing the keyboard clock, 235 macro edges had arrived versus 278 normally. Advancing the keyboard clock completed all 280 edges and releasing both halves cleared the keyboard. The shorter measured workload during the stall excludes deferred macro work.

A separate audit compares keyboard bytes, report presence, CDC packet counts and cumulative reply lengths on every USB poll across schedules. With a stall it also checks against a fourth run without blocking. This comparison masks usage 100 and collapses consecutive identical physical states. Physical changes matched in order and CDC progress matched on every poll. The macro and physical keys can appear together differently. The audit does not compare CDC payload bytes.

Set `DEFY_SETTINGS_TYPING=1` alongside `DEFY_SETTINGS_USB=1` for the ARM build. Add `DEFY_SETTINGS_HID_STALL=1` to block HID. Use `--settings-usb` for timing. Rebuild with `DEFY_SETTINGS_AUDIT=1` for delivery checks, using `--settings-stall` when both stall and audit are enabled. Keep audit instrumentation out of timing and stack comparisons. The timed typing build at `d649c8e` used 67,048 bytes of stack with 26,108 spare. The stall build at `2a687c5` used 67,056 bytes with 26,100 spare.

## Saving during blocked reads

The [live USB tests](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/saves.rs) through `821fa39` cover the earlier preparation stall. While CDC holds a table response, the writer borrows the same immutable settings and keymap. It consumes the pending commit flag separately. A remap still needs exclusive access and advances in bounded steps on the empty acknowledgement path. If an edit lands after this turn's storage step, the driver records the time immediately and requests a fresh poll to schedule the next deadline.

* Block the first packet of keymap, macro, theme and brightness replies. An earlier edit saves after 1,001 ms. A reset drops the command after the read. Resuming instead returns the full response then applies that command without changing the completed snapshot.
* Block after three packets during keymap, macro and colour reads with preparation already underway. Resumed bytes match an uninterrupted read. All three edited tables match after a simulated cold start. A blocked rejection of a binary half write also lets the earlier edit save. Embedded commands remain inert.
* Delay each of 34 callbacks separately during a second edit with a blocked acknowledgement and a wrapping clock. Success at 499 ms finishes the frozen snapshot. A failed callback at 499 ms permits a retry after 50 ms. Both paths retain the second edit and its original deadline. The trailing command stays unread.
* Withhold each callback for 500 ms while a colour reply is blocked. The writer reports a timeout, ignores late success and issues no more requests. The running Focus session still accepts changes after a USB reset. The mock applies the memory change before withholding the callback. Only the final header case leaves a restorable image in this experiment. A timeout cannot prove what reached physical storage.

The host clock checks the requested deadlines and cooperative wakes. The driver still needs a hardware timer and a verified backend. Each host turn includes both SPI polls. The callback tests do not model processor stalls during physical flash operations.

At `d214612` the new borrowing path raised peak split delay on the second socket during colour readback from 6,233 to 6,761 instructions in the [stalled workload](#dense-typing-during-arm-saves). Splitting once per session and borrowing the response reduced it to 6,488. Separating the view before the first yield brought it to 6,427. Borrowing the input to the wait future brought it to 6,243 at `1db75b1`. The final replay at `bd8dd49` measured 6,244. The first packet was no longer the peak. The corresponding upload fell from 5,859 to 5,708. Both sockets improved in all 557 matched turns relative to combined service. The timed replay used 67,048 stack bytes and left 26,108 spare. The separate four run delivery audit passed.

## Reserved writer in the ARM replay

At `de15c3a` both ARM replays use [reserved writer storage](../memory.md#settings-startup-in-reserved-ram). The timed HID stall replay repeated the instruction counts and delivery checks at `bd8dd49`. It used 37,968 stack bytes with 26,112 spare. Reserving the writer shifted memory from stack to static RAM. Total headroom grew by only four bytes. The standalone replay completed 899 paired turns with 37,664 stack bytes and 26,416 spare. Its second socket peaks were 874, 1,668, 1,668, 2,918 and 2,735 instructions for idle, unchanged, brightness, remap and dense respectively.

## Cooperative journal recovery

The [journal session](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/journal/cooperative.rs) through `4791e03` uses the cooperative writer to program and verify the inactive copy. The marker selects staging only after verification and validation. The same frozen snapshot then replaces the primary copy. Recovery starts with the selected image and finishes any outstanding primary replacement before processing later edits or releasing a reset. A fully matching primary needs only marker retirement.

The [validator](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/journal/validation.rs) checks at most four scalar values or eight combos per poll and ends with the header and flags. Fourteen polls replace a full decode into another Focus parser. Acceptance agreed with strict cold boot after complementing each of 8,192 byte positions separately, and with all 256 values at each of six header, combo and brightness positions. This checks representability. Arbitrary macro changes can still pass. The separate byte comparison and stable storage assumptions remain essential.

* The synthetic and private Bazecor replays paused after each setting. At every poll the selected image matched the complete previous or next image. The final bytes agreed with the deferred EEPROM model.
* Restarting at every cooperative poll retained the complete old or new snapshot. Damaging either destination once or twice triggered successful retries. A third failure preserved the selected copy and blocked reset. A damaged header immediately before the switch also blocked reset.
* The [two socket USB replay](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal.rs) interrupted a save during a blocked macro read. It interrupted the next recovery at each of 132 boundaries with a pending brightness acknowledgement. Cold restart discarded the uncommitted change. A USB reset at turn 48 instead retained the accepted change, discarded the trailing command and allowed a later save and recovery.

These simulations assume immediate successful RAM callbacks and one erase request per image. The [word interruption model](#torn-headers-and-staged-recovery) covers finer synthetic cuts separately. Three extra pages remain unassigned. Stock firmware cannot recover staging and there is no device journal.

## ARM journal replay

The [journal workload](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/settings_journal.rs) at `0277f40` saves brightness 42, interrupts the primary replacement after 64 turns following its erase, discards the volatile writer and reopens the selected staged image. The model requires a verified primary and retired marker before reset. Both independent traces matched across 412 paired status polls. The values below count guest instructions from arrival injection to rearm.

| Phase | Paired polls | Socket one peak | Socket two peak |
| --- | ---: | ---: | ---: |
| Preparation | 72 | 1,314 | 1,708 |
| Staging erase in RAM | 1 | 3,683 | 4,077 |
| Staging write and verification | 129 | 1,003 | 1,397 |
| Validation and switch | 14 | 907 | 1,301 |
| Primary erase in RAM | 1 | 3,666 | 4,060 |
| Interrupted primary replacement | 64 | 932 | 1,326 |
| Recovery erase in RAM | 1 | 3,666 | 4,060 |
| Recovery write, verification and retirement | 130 | 1,004 | 1,398 |

The three erase turns each fill 8,192 bytes in RAM. No physical erase latency, marker programming time, callback delays or USB workload are represented. Opening the writer happens outside these groups. Building the default journal in its own frame reduced peak replay stack from 62,272 to 47,888 bytes with 16,176 spare. The workload requires both copies in RAM.

Set `DEFY_SETTINGS_JOURNAL=1` before the [ARM build](#repeat-the-arm-checks) and use `--settings-journal` in place of `--settings`. Leave the memory mode unset. Use the same stack command.

## Journal callbacks and updater overlap

At `55e0139` the [USB replay](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal.rs) held each of 68 callbacks separately while a second brightness edit waited for a blocked acknowledgement. Each RAM operation takes effect before the callback. Success at 499 ms or a failure followed by a 50 ms retry retained the edit through both copies. Timeout at 500 ms stopped further requests and rejected late completion. The live session retained the new edit after USB reset. Cold restart selected the old settings on tickets 1 through 34 and the first brightness edit on tickets 35 through 68. Ticket 68 had already finished writing the primary bytes. Cold restart compared both whole copies and skipped rewriting them. Both ARM traces repeated with 16,176 stack bytes spare. The peak outside simulated erases was 1,709 instructions on socket two.

The [offline verifier](../../tools/neuron-inspect/src/layout.rs) at `d75c081` compares stock and Rust image lengths, page rounding and the [tagged storage layouts](../recovery.md#why-the-updater-is-still-blocked). With either Rust build the larger stock image rounds up to `0x53000`. This leaves an arithmetic gap of 27 pages below the provisional `0x6E000` limit if only image pages are erased. The vendor sized erase through `0x72000` consumes that entire gap under both models. It also overlaps two FDS pages with the lower bootloader. The historical unsized erase covers all five tagged storage pages. Installed behaviour and independent erasure on entry remain unresolved.

The [rollback replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/journal.rs) at `04ff09d` assumes both staging pages and the marker are erased and the primary pair survives. This models losing the extra pages during an update without assigning them addresses. Across the 132 primary recovery boundaries, one retained the old image, 34 held the complete new image and 97 had an incomplete primary. Strict restore rejected those 97. The stock startup comparison accepted all 97 after explicit header resealing. Every one lost default layer 3 and 50 lacked the first three new macro bytes. These are counts for the fixture and poll schedule, not probabilities. Losing just the staged header with its marker still selected also stops strict recovery. Never rely on a stock rollback to recover an unfinished journal.

## Offline export replay

Run `CARGO_NET_OFFLINE=true cargo check-recovery --replay <export.json>` with a local Bazecor export and cached dependencies. This mode opens only the supplied file. It skips pairing, checks the required table sizes and accepts only numeric settings from the 43 command backup list. The test compares that list with the pinned help capture.

The replay applies Superkeys before the custom map, selects lighting mode zero and checks each supplied setting before and after flushing the RAM journal. It checks strict restore followed by two modelled stock starts, including changes to bytes outside the queried fields. RF channel hopping returns to zero on startup. The checker reports absent command names and the first mismatch without printing values. The private export passed all 35 supplied settings. The eight absent settings cover combos, Auto Shift and Caps Word. A synthetic export covered all 43. A fade value of 255 passed live readback but changed at the first modelled stock start.

This starts from factory defaults. It cannot establish the identity of a Neuron, retain omitted customisations from a previous install, verify pairing or prove physical recovery. Keep the original export and a separate private copy.

## Simulated reboot during a save

The [USB journal tests](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal.rs) opt into a host only CDC backend. It accepts the exact confirmed reboot command, waits for the endpoint write to finish, then suspends further input and polls storage with a temporary reset request. It never invokes a bootloader. The test observes readiness and drops the session. A fault leaves the simulated CDC session blocked until cancellation. Endpoint write completion cannot prove the host received the reply.

* A blocked acknowledgement followed by bus reset kept the normal 1,001 ms save delay. An accepted acknowledgement bypassed the delay. An interrupted previous copy required 34 extra requests before the 68 for the new edit. A trailing edit in the same packet never ran.
* Holding each of the 68 submissions in turn kept reset unavailable until successful completion at 499 ms. Timeout at 500 ms prevented reset even after late success.
* At each submission, bus reset, suspend and VBUS removal separately cancelled the reboot. All 204 runs finished the accepted edit while disconnected, retained it across restart and restored the ordinary delay on reconnect. Both SPI sockets polled every turn. VBUS loss assumes the MCU stays powered.

The physical N2 path has no settings backend. Before connecting it, handle storage faults, cancellation and fresh power checks after storage completes. A RAM simulation does not certify a safe reboot or erase range.

## Restore over an existing profile

Use `CARGO_NET_OFFLINE=true cargo check-recovery --replay <target.json> --over <previous.json>` to test two successive restores. Both profiles go through the full save and startup checks. The first starts from factory defaults. The second starts from the first saved image. All omitted settings must match their previous cold readback. The private export passed twice. No file is modified.

A synthetic complete profile followed by a 35 setting restore retained prior combo, Auto Shift and Caps Word settings. Patterned bytes for half specifications, BLE data, padding, unused role fields and the tail survived both saves. This only checks preservation of supplied bytes. Neither export contains those bytes. A synthetic profile with `superkeys.waitfor` already at 2,000 blocked a later change to 100, consistent with the [stock setter guard](#focus-commit-requests). The target alone passed.

## Legacy Bazecor tables

The offline export checker follows [Bazecor restore](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/backup/Backup.ts#L389-L422) for two older table formats. Conversion happens in memory before validation. It never changes the source export or the live recovery checks.

* For a [48 field palette](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/parsers/palette.ts#L59-L72), subtract the smallest RGB intensity from each channel and put that amount in white. The checker rejects out of range intensities even though Bazecor clamps them.
* For a [225 field combo table](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/parsers/combos.ts#L55-L94), append two unused positions to each record and change layer 255 to layer zero. The old behaviour across all layers cannot be represented. Flags and 16 bit actions survive.

The checker announces both assumptions. Length alone cannot distinguish a legacy table from a modern table truncated to that exact size. Inspect the original export if the conversion is unexpected. The replay targets Defy dimensions only.

## Interrupted export replay

The checker also spaces commands two seconds apart, lets each accepted edit save after 1,001 ms and simulates a cold restart at every command boundary. Whenever the journal publishes a changed snapshot, it also restarts with recovery still pending. Each restart discards the parser, resends the whole export, checks readback and compares all 8,192 saved bytes with the uninterrupted restore. The spaced restore itself must also match. This does not assume that a partially applied export is atomic.

The private export originally passed 61 cases from factory settings and 35 when repeated over the same profile. See [coupled overlap](#byte-setters-and-coupled-overlap) for the revised counts. The second run published no changed snapshots. Both use disposable RAM and assume the journal survives interruption.

## Interrupted USB restores

The [journal replay](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal.rs) sends each prefix of a backup through mocked Embassy CDC in packets up to 64 bytes. Both sockets poll on every turn. The final setter lacks its newline in one run. The other run delivers the newline but blocks the acknowledgement. At 1,001 ms the simulation runs until publication or idle, then drops the whole session.

The selected bytes matched an independent synchronous save of exactly the terminated commands at all 16 synthetic cuts and 70 private cuts. Each fresh session retried the full export while pending repairs ran, checked every supplied value, requested a simulated reboot and checked cold readback. All final images matched uninterrupted USB restores. Initial Layer Lens reports now check the selected layer in the simulated header, including synthetic layer three. The private case is part of `private_backup_over_emulated_cdc`. Use only a local trusted export.

## BLE metadata at startup

The separate [BLE replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/ble.rs) models the [manager layout](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Ble_manager/Ble_manager.h#L37-L107) and [initialisation](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Ble_manager/Ble_manager.cpp#L127-L202) in a disposable buffer without a device name override. It reports slot occupancy from peer references only. [Peer Manager](https://github.com/Dygmalab/Ble_composite_dev/blob/01ea9aba4c13bea9608f2b2acc0683850249f431/Ble_composite_dev.c#L380-L388) loads bonding data separately. No identities, names or addresses are returned. The ordinary Focus startup comparison still leaves these bytes alone.

| Offset | Bytes | Use |
| --- | ---: | --- |
| 1661 | 200 | Five slots containing a two byte peer reference, six address bytes and 32 name bytes each |
| 1861 | 32 | Keyboard name |
| 1893 | 1 | Selected channel from zero through four |
| 1894 | 1 | Force BLE on next startup |

The pinned combined release at `0x427E8..0x42844` loads 234 bytes, checks the channel for 255 and walks five records in steps of 40. An erased channel alone triggers initialisation. The helper at `0x421AE` fills the first eight bytes of each slot with 255 and clears the name. Both control bytes become zero. The name copy uses `Defy-BLE` at `0x50E43` through its terminator, leaving the tail intact. The model rejects unknown channels, invalid boolean values and unterminated keyboard names. Those are Rust checks. The released selection path at `0x42336..0x42346` uses the stored channel directly. Tests cover all channel bytes and every possible peer occupancy mask.

At all 132 simulated primary recovery boundaries, selecting the journal retained the five synthetic references and both controls. Without staging, 40 states had an erased channel and initialised all five slots. One of those already contained three complete records. These results use 256 byte programming chunks. They describe loss of the reference table only. They establish nothing about actual bond survival or safe physical writes.

## BLE peer reconciliation

After the initial metadata load, [BLE initialisation](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Ble_manager/Ble_manager.cpp#L46-L125) obtains a Peer Manager list and scans five slots for each reference. The released application at `0x4222E..0x422E8` inserts missing references in the first unused slot before clearing stale records. It also requests a commit for every unoccupied slot. The EEPROM model ignores these requests when the whole buffer is clean and unchanged.

The explicit host replay accepts a complete synthetic list. It assumes successful enumeration. A failed enumeration must never be treated as an empty bond store. The tests vary the five occupied positions, retained subset and number of new references up to five total. In 405 of 1,053 cases, at least one new reference had no room until stale slots were cleared. A second pass with the same list filled all gaps. A third pass changed no bytes. This is an exhaustive count for those inputs, not a probability of data loss. Adding a reference cannot restore the previous channel assignment, cached address or name.

## BLE edits during Focus saves

The [host writer](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/writer.rs) queues the latest channel and force flag separately. It validates the current metadata and channel argument before restarting the save timer. The first edit to an erased slice runs the stock metadata initialisation. Ordinary Focus saves leave that slice untouched. Preparation can restart before the first erase submission. After submission the frozen image must complete both copies before a queued edit can change the snapshot.

A flush request bypasses debounce without requesting a reboot. A regression test caught a forced comparison that found no changes and left the next edit eligible for an immediate save. The writer now clears that request at the last comparison or the first erase submission. An edit on the next turn waits 1,001 ms again.

The [journal test](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/journal/cooperative.rs) checks the entire selected image after every poll across two saves. Each boundary selected the original, the first complete edit or the second complete edit. The [USB test](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal.rs) held each of 68 callbacks in turn while both sockets ran and a CDC acknowledgement was blocked. Two channel changes and a force flag edit survived alongside the accepted brightness change. Synthetic peer records and the keyboard name were byte identical. The following blocked command was never applied. All writes are to disposable RAM.

## Peer lists during an active save

The host writer queues up to five slot resets. Each new list uses the pending IDs when present, so successive passes before one save reproduce the stock order. Records for retained IDs keep their address and name. The journal requires a successful enumeration with the expected number of IDs. A missing list, a count mismatch, a duplicate or an invalid ID leaves existing edits alone. A confirmed empty list clears the synthetic references. This input validation is a Rust precaution.

All 3,159 single passes matched stock in QEMU. Two queued passes matched two separate updates in all 1,053 occupancy cases. The [dual socket test](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal.rs) queued two passes and cleared force during each of the 68 callbacks in a channel save. Two of five IDs changed in the full table. The first pass freed their slots and the second filled them. After the delayed save all 8,192 bytes matched the expected image. The lists were synthetic and no Peer Manager records were read or modified.

## Interrupted RF settings delivery

The [RF and USB replay](../../firmware/dygma/defy/neuron-wireless/tests/usb/rf.rs) cuts the RAM journal at every one of 136 submissions across two saves. Both RF queues see the new interval and battery saving mode before the blocked acknowledgement drains. A trailing command stays unread and a simulated bus reset separates the two saves. A submission changes the RAM page before the callback is withheld.

Every cut restored the expected 8,192 bytes before and after repair. Cuts 1 through 34 kept the defaults, 35 through 102 selected the first edit and 103 through 136 selected the second. After restart each hand received only its selected mode alongside the handshake traffic. Interval readback matched the selected image without a reconnect broadcast. This checks the disposable journal and mock gateway only.

## Side defaults during journal recovery

[QEMU](../../qemu/connection-guest/src/hardware.rs) calls the released Battery setup at 0x42018 and KeyboardHands setup at 0x4425C. It redirects initialisation of the two hands, callback registration and cleanup, allocation, packet output and commits. The original reads and updates run on simulated EEPROM. All 262,144 starts matched the expected cache and buffer bytes, commit counts and dirty flag, with no interval broadcasts. Every interval and adjacent brightness byte was paired with matching or inverted battery values and both valid and invalid brightness flags.

Mode 255 becomes zero. Interval 255 becomes 15 only when the first brightness byte is zero, even when a later brightness repair changes that byte. Each repair requests a commit. An invalid brightness flag restores 255, 255, 125, 125 and flag zero.

The explicit [open_with_side_defaults](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/boot.rs) host path accepts only strictly valid journal images. It applies the battery and interval rules in the running parser, leaving the recovery snapshot unchanged. It combines the edits under the usual save delay. Ordinary open still restores exact bytes. The wider startup comparison handles invalid brightness separately.

The [RF replay](../../firmware/dygma/defy/neuron-wireless/tests/usb/rf.rs) interrupts each of 102 submissions with brightness zero and one. All 204 starts sent corrected battery mode on connection, exposed the expected interval without sending it, and kept the original selected bytes until the replacement was validated. Reopening after each cut converged on the expected full image. A further 36 boundary cases checked the timer through wrap, including no save for unchanged settings. No device storage was accessed.

## ARM startup repairs

Run `cargo xtask connection --replay startup` in the development shell. The [Cortex M4 guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/rf-replay/startup.rs) creates the selected staging image through three Focus setters and the ordinary cooperative RAM writer. Both simulated halves connect on each restart. The guest checks exactly one zero battery mode frame per side, no pending interval notification and the interval response over emulated CDC. It delays CDC writes for the first eight turns while both RF queues deliver battery samples.

All 204 interruptions passed. With brightness zero and one, cuts 1 through 34 interrupted the prior copy and 35 through 68 interrupted staging the corrections. Those cuts kept the old selected fields. Cuts 69 through 102 selected the corrected fields while the primary copy was incomplete. Another boot finished each repair. The ARM assertions cover the affected fields. The host test above compares the whole image. Use `TRACE_STACK=1` for the six boundary cuts per brightness or `TRACE_STACK=all` for all cuts.

The full stack trace at `fd347f2` covered all 204 repairs with a lowest sampled SP of 0x20011F00. The guest used 57,600 stack bytes and left 13,008 bytes above static data.

## Timing repairs over successive starts

The [stock QEMU guest](../../qemu/connection-guest/src/timings.rs) runs MouseKeys setup at 0x49CB4 and Qukeys setup at 0x4AE78. It supplies fresh runtime defaults each pass, redirects the mouse initialiser and slice allocator and counts commits. It preserves the simulated EEPROM between passes. For all 65,536 timing words, both passes matched runtime caches, buffer bytes, dirty flags and zero commit requests. The other byte fields vary with the timing input. The test does not cover every combination of independent settings.

The optional [open_with_plugin_defaults](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/boot.rs) applies the [startup rules](#stock-startup-repairs) after strict journal validation. Erased fade, RF power and Superkey hold start request saves alongside side defaults. Mouse and Qukey setup alone edits the running state and waits for another commit. On the next save, the encoder retains the original high bytes of repaired timing words until a successful setter explicitly replaces that field. Invalid setters and queries leave them alone. A Superkey reset clears the unused delayed time word and preserves the role storage metadata.

[Host tests](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/boot/timings.rs) compare 208 combinations through two starts, exercise each timing setter in both wire formats and interrupt 136 operations across a startup save and a subsequent timing edit. Cuts 1 through 34 kept the initial profile, 35 through 102 selected the repaired bytes, and 103 through 136 selected the explicit edits. Each restart verified runtime timings and the entire final image. This path accepts only valid journal images and leaves ordinary exact restoration available.

## Stock timing writes and backup replay

The [release guest](../../qemu/connection-guest/src/timings.rs) calls the Focus handlers at 0x499C0 and 0x4ACAC. It substitutes parsed integers and end of line checks, leaving the original byte conversion, cache updates, EEPROM writes and commit requests in place. It checks all 65,536 words with each of four commands and three argument shapes. All 786,432 cases matched. One integer keeps only its low byte. Two byte arguments set the low and high halves. A third integer replaces the high byte with its low eight bits. Each write requested a commit, even if the stored bytes were already equal.

The [offline replay](#offline-export-replay) now checks split timing arguments against a single combined readback, rejects extra or oversized byte arguments and warns by command name when the stock setter would truncate a single integer. It first exercises Rust with the supplied text. For affected exports it repeats the complete restore in RAM using low then high bytes, checks all supplied readbacks and requires identical saved images. It leaves existing byte pairs, smaller values and unrelated words intact. Two synthetic exports using `513` and `1 2` respectively gave identical Rust images. The private export passed alone and over itself without truncation warnings.

## Interrupted ARM timing edits

Run `cargo xtask connection --replay timings --trace-stack all` to exercise [170 interruption points](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/rf-replay/startup.rs). The Cortex M4 guest starts with an unfinished primary copy. Battery mode and keyscan require repair. Two mouse delays and the Qukey hold timeout start at 65535. After the next staging erase the guest submits two edits and blocks the first CDC acknowledgement until the staging writes finish. Both simulated RF pipes deliver battery frames on each turn.

| Cut | Selected data | Cold CDC speed delay, hold timeout, acceleration delay in ms |
| --- | --- | --- |
| 1 through 68 | Initial | 1, 250, 64 |
| 69 through 136 | Repaired low bytes | 65281, 250, 65344 |
| 137 through 170 | Both explicit edits | 1, 306, 65344 |

All cuts converged after a fresh boot. The full timing trace used 57,784 stack bytes and left 12,816 spare. The 204 side defaults and 68 macro interruption checks also passed, with stack tracing restricted to boundary cuts in those two runs. The guest uses RAM only.

## Superkey timing setters

The [QEMU guest](../../qemu/connection-guest/src/timings.rs) invokes the released handler at 0x46A98 with all 65,536 parsed values for each setter and a second pass for the wait guard. All 393,216 calls matched the cached configuration, 14 simulated EEPROM bytes, active timing fields, dirty flag and commit count. The guest substitutes token input, end of line, help handling and commit recording. Bazecor `9ec3931` sends these preferences as single decimals.

* The previous wait of 1,999 accepts an edit. A previous wait of 2,000 blocks it without a commit. This now applies to volatile and image sessions alike.
* Repeat and overlap keep the low eight bits. All byte values persist. Timeout and hold start keep both bytes.
* Hold start 65,535 causes a second commit at 0x4665C. It immediately resets wait, timeout, repeat, hold start and overlap to 500, 144, 20, 236 and 80. The delayed time word becomes zero. The storage metadata stays intact. Rust combines the requests at the same logical time.

[USB tests](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/persistence.rs) exercise both sessions, reset the group, change the wait again and verify the saved bytes and cold readback. An all ones overlap byte is valid. The explicit legacy importer rejects an entirely erased four byte word spanning hold start, repeat and overlap when the extensions are absent. This keeps the previously rejected cuts at 4,460, 4,464 and 4,468 bytes out of the legacy path.

## Byte setters and coupled overlap

The [QEMU LED replay](../../qemu/connection-guest/src/brightness.rs) invokes the stock Focus handler at 0x49314 with 65,536 parsed integers per command. All 327,680 calls kept the low byte in RAM and EEPROM. Each brightness edit sent one frame. All four payload bytes matched the Rust selection for the simulated connector, Bluetooth and lighting state. Fade sent no brightness frame and passed a boolean to the effect. Each setter requested a commit even if the stored value was unchanged.

The [timing guest](../../qemu/connection-guest/src/timings.rs) checked 458,752 mouse and Qukey byte writes. Each kept the low byte. At 0x4AE1A a minimum hold write calls 0x467F4, which copies the byte into Superkey overlap and saves the Superkey configuration. Two commits were seen on each such write. The Rust journal combines both changes in one snapshot. The Qukey overlap threshold accepts any byte while running. Plugin startup resets values above 100 to 80.

The [CDC tests](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/persistence.rs) check both command orders, saved bytes and independent restore. Bazecor `9ec3931` in `Preferences.tsx:462..472` writes the minimum hold before Superkey overlap. An export with the opposite order can silently change Superkey overlap. The [replay checker](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/neuron-inspect/src/recovery/replay/tests.rs) rejects a final mismatch, including an omitted field which should have been retained. The synthetic profile now publishes two extra intermediate snapshots when each command has time to save. The private export passed with 60 interruptions from factory settings and 35 when repeated.

## Interrupted minimum hold changes

The [dual socket test](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/overlap.rs) spaces minimum hold and Superkey overlap beyond the save delay. It withholds each of 136 callbacks in both command orders. The second acknowledgement stays blocked with a trailing command unread. After every restart both sockets service status polls on each USB turn.

All 272 interrupted sessions selected the expected complete image before and after repair. Cuts 1 through 34 kept the original pair. Cuts 35 through 102 kept the first command, including its side effect when applicable. Cuts 103 through 136 kept both commands in their original order. Two further resets between acknowledgements confirmed that a correction waiting behind a blocked acknowledgement only takes effect once parsed.

## Staged RAM operations

[Controller::poll_request](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/journal/cooperative.rs) leaves a simulated erase or program pending with a ticket. Use [pending](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/journal/pending.rs) to apply a range of pages or words, then submit the completion separately. A program only clears bits. The previous poll_deferred shortcut applies the whole operation immediately and still waits for a callback. These APIs affect only the inactive RAM copy. Publication and retirement still use atomic simulated marker changes.

The tests restarted from both copies before each request and after each unit, in ascending and descending order within each request. All 8,336 checks recovered the expected full image. Rejection left the target untouched. Timeout across clock wrap invalidated a pending ticket. False success with a missing erase page, last body word or header word failed readback and prevented reset after three attempts on either copy. This does not simulate electrical behaviour within a single word or page.

The earlier 412 turn wired QEMU trace now reaches 4,164 guest instructions on socket two for a simulated erase and 1,716 elsewhere. The previous compact trace reached 4,079 and 1,709. Sampled stack stayed at 45,856 bytes with 24,744 spare. Both device hashes remain unchanged.

## Partial operations with two sockets

[USB pressure tests](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/partial.rs) withheld the erase, first body chunk or header of either copy with a subsequent Qukey edit blocked on CDC IN. In all 18 cases the writer retried after 50 ms, including rejections without mutation, failures with partial effects and false success after partial writes. The accepted edit survived and the trailing command remained unread. Six timeouts at 500 ms ignored a late callback and recovered exactly the prior selection. Both SPI sockets serviced status polls throughout.

To repeat the [ARM journal replay](#arm-journal-replay), set `DEFY_SETTINGS_WORDS` to the program batch size before building. Each simulated page erase, program batch and callback gets its own paired arrival. The instruction trace samples socket waits from injection, including the RAM mutation. Counts repeated twice per build.

| Words per batch | Paired arrivals | Total guest instructions | Peak socket two | Peak outside erase | Peak write and verify |
| --- | ---: | ---: | ---: | ---: | ---: |
| Unset, immediate RAM operation | 412 | 836,223 | 7,289 | 1,730 | 1,478 |
| 64 | 617 | 1,148,845 | 3,944 | 1,720 | 1,404 |
| 32 | 713 | 1,290,829 | 3,944 | 1,720 | 1,404 |
| 16 | 905 | 1,574,797 | 3,944 | 1,720 | 1,404 |
| 8 | 1,289 | 2,142,733 | 3,944 | 1,720 | 1,404 |

The 64 word variant minimised turns among split cases. Applying bits one byte at a time had raised its write peak to 2,399. Four byte chunks brought it back below the preparation peak. All five traces used 45,856 sampled stack bytes with 24,744 spare. Rebuilding with the new harness changed the immediate erase cost substantially. Use the matched baseline in this table. The measured erase is a RAM fill and gives no bound on hardware latency.

## Journal marker callbacks

Use `poll_transaction` to submit publication and retirement separately. Each save issues 70 tickets. Ticket 35 programs one word to publish verified staging. Ticket 70 restores the erased marker after verification of primary. The simulated erase only fills four bytes. Physical erase would require an isolated page. No extra pages are assigned on the device.

Core and dual socket tests each cover 16 combinations of marker, effect present or absent, and rejection, failure, success or timeout. They check cold selection, delayed callbacks and stale completions across clock wrap. A missing effect cannot confirm a save. A lost callback after publication can leave a recoverable new image even when the running controller reports failure.

Build the ARM journal replay with `DEFY_SETTINGS_WORDS=64` and compare with and without `DEFY_SETTINGS_MARKERS=1`. Two runs per variant gave 617 and 621 paired arrivals respectively, both peaking at 3,947 guest instructions on socket two. Outside erase the peak rose from 1,719 to 1,721. Both used 45,856 sampled stack bytes with 24,744 spare. These are matched RAM simulations. Firmware settings remain volatile.

## RF traffic across marker changes

Run `cargo xtask connection --replay markers --trace-stack`. The Cortex M4 guest keeps HID blocked through a complete save while both simulated pipes deliver telemetry. It checks the 2,048 byte macro table over CDC, then drains both queued keyboard reports in order. Each of eight uninterrupted runs used 70 callbacks. Submission, page erase, programming up to 64 words, marker mutation and completion run on separate turns.

All 142 cuts after submission or mutation passed. Cuts 1 through 70 kept the old table. Cuts 71 through 141 selected staging and cut 142 selected the verified new primary. Each restart reopened the journal, serviced both key pipes through recovery and checked the entire encoded table. The stack trace sampled the eight uninterrupted runs and cuts 70, 71, 141 and 142. Peak stack was 58,528 bytes with 12,072 spare. This uses simulated pipes, USB and RAM storage.

## Raw journal restart

The host constructor `Journal::from_parts` validates the marker before decoding the selected image. It allows torn bytes in the inactive copy and refuses an invalid selected header even if the other header looks usable. All 8,336 restart checks now construct a fresh journal from the two buffers and marker.

The initial marker at `92bef2a` had a single decision bit. Flipping that bit silently switched copies when both were valid. The [redundant marker](#redundant-marker) addresses this fault.

## Complete backup transaction cuts

`cargo check-recovery --replay` now also models applying all setters before the save. Every request is submitted separately. Each page erase, batch of up to 64 words and marker change advances the clock one millisecond before completion. After submission and each mutation the check cold starts a copy and compares all 8,192 bytes against the previous or expected profile. Immediately before publication it also retries the entire export. This complements the check that pauses after individual setters.

The private fixture passed 142 boundaries and 60 paused restore retries from factory settings. Over itself it needed no transaction writes and passed 35 paused retries. Neither run accesses the device. Synthetic tests also reject a mismatched expected image.

## Pending callbacks during later edits

The dual socket replay holds each of 70 requests for 499 milliseconds. It accepts a minimum hold edit and a later independent Superkey overlap edit both before and after the held mutation, with normal debounce or an acknowledged simulated reboot. All 280 runs waited for a second save, including a separate hold at its publication. Normal debounce followed the last edit. Simulated reboot skipped that delay and required the final callback. Both paths issued 140 requests, retained the first brightness change and matched all 8,192 expected bytes.

## Wired journal under USB traffic

Run `cargo xtask journal` in the development shell. Repeat with `--n2`. Set `--trace` for the 490 paired arrivals and `--trace-stack` for the stack sample. The [wired guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/settings_journal.rs) and RF guest share the same split request scheduler. The mock USB driver reads the macro table during a brightness save. Both sockets alternate status requests with dense matrix frames. The final release also needs a status request before each half sends its empty matrix. A bare data frame outside the grant left held keys in this replay.

Both ARM builds matched all 452 keyboard reports byte for byte with and without 48 blocked HID polls. The last release moved from drain poll 49 to 97. The guest also checked 4,106 CDC bytes by length including the setter acknowledgement, 142 journal boundaries and verified primary brightness. The guest keeps events on the stack and the settings runtime and journal in static RAM.

| Build | Peak guest instructions to rearm sockets one and two | Total in measured turns | Stack bytes | Spare bytes |
| --- | ---: | ---: | ---: | ---: |
| Default | 6,273 / 7,028 | 6,435,385 | 29,792 | 24,416 |
| N2 | 6,279 / 7,034 | 6,436,124 | 29,800 | 24,408 |

Both peaks occurred on turn 60. With N2, `focus-trace --profile 1 60` attributed 2,934 instructions to memcpy and 1,472 to decimal formatting. These instruction counts cover the guest workload. Hardware USB timing, flash latency and nested interrupts remain unmeasured.

## Macro snapshot copy experiments

At `7bba47a` the [wired replay](#wired-journal-under-usb-traffic) used a single slice copy for each 256 byte macro chunk. The following trials kept every USB and storage turn in place. The image test fills all 2,048 macro bytes and checks the complete output, adjacent guards and cold readback at all four destination alignments.

| Copy variant | Peak socket two | Peak turn | Total guest instructions |
| --- | ---: | ---: | ---: |
| Original | 7,028 | 60 | 6,435,385 |
| Groups of 4 or 8 bytes | 6,740 | 62 | 6,431,969 |
| Groups of 16 | 8,893 | 60 | 6,450,305 |
| Groups of 32 | 7,917 | 60 | 6,442,497 |
| Original with macros first in replay settings | 7,022 | 60 | 6,435,441 |

Grouping bytes moved the bottleneck at best and increased total work for larger groups. Retain the simple slice copy and measure changes to concurrent CDC formatting separately.

## SPI service before pending journal work

Run `cargo xtask journal --split --trace` with and without `--n2`. The same ELF runs three schedules. The first polls USB and storage together. The other two defer only a pending mutation or callback until after a socket poll. They inject both arrivals immediately before USB or immediately before that deferred work. CDC still records edits during its turn. Preparation, verification and submission remain inside the USB poll. The analyser compares the slower split phase at each matched turn against the combined result. Each schedule sends the same 452 keyboard reports in the same order with and without the stall.

| Build | Combined peak one / two | Split peak one / two | Combined instructions | Split instructions across 490 turns |
| --- | ---: | ---: | ---: | ---: |
| Default | 5,428 / 6,183 | 4,229 / 4,984 | 6,310,583 | 6,356,705 to 6,356,706 |
| N2 | 5,424 / 6,179 | 4,230 / 4,985 | 6,309,360 | 6,355,482 to 6,355,483 |

On both sockets and builds, 142 turns improved, 347 tied and one increased by two instructions. The peak moved from turn 290 to turn 60. An earlier trial that always polled both sockets twice added roughly 155,000 instructions and slowed 348 turns. Polling again only for pending work added about 46,000 instructions. These RAM effects are explicitly stepped by the harness. An actual driver would also need completion wakeups, deadlines and ownership of the hardware.

## Queued edit after blocked CDC

Run `cargo xtask journal --split --later --trace` with and without `--n2`. The first 581 CDC bytes reached the mock host before it blocked until publication. The guest then finished the macro response, accepted brightness 61 while copying brightness 42 to primary and returned the new live value. Each audit checked all 4,119 bytes and the same 452 keyboard reports with and without blocked HID. Primary still held 42 after the first save. A second 490 turn save after debounce left 61, with 140 completed requests and 284 boundaries overall. The byte audit runs separately from the instruction trace.

| Peak wait on socket two | Default together | Default split | N2 together | N2 split |
| --- | ---: | ---: | ---: | ---: |
| First save with queued edit | 7,578 | 7,035 | 7,542 | 7,001 |
| Second save with status polls | 4,497 | 4,133 | 4,495 | 4,133 |

The first peak occurred on turn 343 as the brightness edit was accepted. In the first save 170 turns improved on both builds. Six turns on default and seven on N2 increased by up to 376 instructions. During the second save 142 turns improved and one increased by two instructions.

Another 48 dual socket host cases interrupt blocked input with bus reset, suspend or simulated VBUS removal during publication or retirement. They vary whether the marker already changed, whether the edit preceded the blocked response and whether confirmation beat the 500 ms deadline. Reconnection kept the accepted RAM edit and discarded trailing input. Cold restart after timeout used the last published image.

## Two interrupted saves on ARM

Run `cargo xtask journal --split --cuts 1` and repeat with `--n2`. The guest runs the [queued edit](#queued-edit-after-blocked-cdc) from factory settings and interrupts it after each of 284 submissions or effects. It repeats every cut in three schedules, with USB and storage together or with SPI arrivals before USB or before deferred storage work. The first isolated repair guest at `3f4330f` passed 852 restarts per build.

Cuts 1 through 70 kept factory brightness 255. Cuts 71 through 212 selected 42. Cuts 213 through 284 selected 61. Recovery used staging at cuts 71 through 141 and 213 through 283. Each case discarded the runtime, checked the entire selected image before and after recovery and read brightness through the fresh parser. The initial replay used an isolated service for cold repair. The test assumes the journal bytes survive intact and gives no evidence for physical erase or bootloader recovery.

## USB and SPI during cold repair

The same `cargo xtask journal --split --cuts 1` command now restarts the mock USB driver, Focus parser and both socket tasks during repair. Both builds passed 1,704 restarts each. Every boundary and scheduling variant runs twice with opposite release orders.

The host requests brightness during startup. CDC remains blocked for 16 turns. During the last eight the guest also blocks HID, presses Ctrl on one half, presses P on the other, then releases both in the chosen order. The guest requires four exact keyboard reports including a neutral final report, one complete CDC response for the selected brightness and the full expected primary image after repair. Each restart creates fresh volatile state. This is a RAM simulation with stock wire frames.

## Power cuts during cold repair

Use `cargo xtask journal --split --cuts repeat` and repeat with `--n2`. The [recovery guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/settings_journal/recovery.rs) interrupts each of the two original saves after publication, after one primary page erase, midway through programming, after writing the header or before retirement. In the first three cases it interrupts each of 71 recovery boundaries. In the other two, primary already matches staging and only the two retirement boundaries remain.

Each build passed 2,604 double interruptions across the three arrival schedules and both final key release orders. Each restart recreates the volatile state and checks the selected 8,192 bytes. Only the retirement effect may switch selection back to primary during repair. A final uninterrupted repair must restore the full primary, send the expected brightness and release both keys. Both single interruption suites still passed 1,704 cases each.

## Interrupted export repair

Append `--repeat-cuts` to either offline export replay command, after any `--over <previous.json>`. For every interrupted save with a published staging copy, the checker interrupts recovery again at each request submission and mutation. It checks all 8,192 selected bytes before and after another cold repair. Recovery may retire the marker but must never publish a new one.

The private export passed 142 save boundaries, 4,903 second interruptions and 60 setter retries from factory defaults. Of the 71 first interruptions with staging selected, 69 required 71 repair boundaries each and two needed only the two retirement boundaries. Restoring the same 35 settings again needed zero writes and passed 35 setter retries. These are RAM checks only.

## Edits during cold repair

Use `cargo xtask journal --split --cuts edit` and repeat with `--n2`. Interrupt the first save midway through primary programming or the second immediately after publication. During repair, set brightness to 83 and read it back. Both CDC replies must arrive by turn 24 while the previous image still needs repair. Keep the same blocked CDC and HID intervals, both sockets, three arrival schedules and both release orders.

Each build exercises 1,752 cases. Each starting state and schedule includes an uninterrupted run, three cuts in repair and all 142 boundaries of the subsequent save. Check the entire image, then restart with the opposite release order and query brightness. The acknowledged edit is volatile until publication. Earlier cuts recover 42 or 61 and later cuts recover 83.

## Redundant marker

In the disposable journal, an erased word selects primary and `0xa5a5a5a5` selects staging. The patterns differ in 16 bits. Programming needs one word, retirement still needs an isolated erase page and stock settings bytes are unchanged. No deployed journal needs migration.

With two different valid settings images, the reader rejected all 64 single bit flips, the all zero word and all 65,534 intermediate values formed by changing a strict nonempty subset of the 16 bits in either direction. An incomplete marker can prevent startup. Guessing between two valid copies risks reverting an acknowledged save. This test assumes stable reads. It cannot detect corruption within the selected settings, a whole erased marker page or a fault that produces the other exact pattern.

## Opening raw buffers on ARM

Run `cargo xtask journal --parts` and repeat with `--n2`. The [reserved runtime](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/journal/cooperative.rs) accepts two borrowed buffers and a marker. It checks the marker, opens only the selected settings in the existing parser and copies both buffers directly into the reserved journal. An invalid marker or selected image leaves the runtime available for a retry. Opening a second valid image while active fails.

Both ARM builds refused a damaged marker and an erased selected primary, then repaired the erased primary from staging. The guest checks all 8,192 bytes before accepting reset readiness. Both sampled 16,960 bytes of stack with 29,056 bytes spare, including an extra 8,192 byte static fixture. Factory startup sampled 16,896 bytes. The buffers are synthetic and no physical storage address is involved.

## Released EEPROM timing

Run `cargo xtask connection` offline with the pinned HEX. The [QEMU guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/eeprom.rs) calls stock commit at `0x3F640`, periodic polling at `0x3F7B8`, manual update at `0x3F700` and the event handler at `0x3F470`. It substitutes a cycle clock, storage address, busy check, logging and storage requests. Two simulated pages erase together and programming only clears bits. No physical address or timing is inferred.

All 256 base schedules matched the [shared Rust model](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/eeprom/model.rs) on pending state, active timer, requests, wait counts and 8,192 stored bytes. The schedules vary clock wrap, first poll, repeated commit, an additional edit, periodic or manual flush, both request rejections and callback delays. The guest seeds the dirty flag alongside changed RAM bytes. Rejected erases still lead to a write attempt. Rejected writes leave the update pending.

A manual success restarts an active timer using the completion cycle clock. The previous model retained the commit time. Use `finish_at` when execution continues after a manual update. A periodic expiry still leaves the next poll to restart the timer.

An unsuccessful event left the stock completion flag clear through eight waits. The guest then supplied a synthetic success to leave the loop. There is no timeout in the observed loop. The model reports a blocked operation on the error alone. The cooperative Rust writer retains its bounded timeout.

## Stock yield during EEPROM updates

The [service probes](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/eeprom/services.rs) execute the released yield routine at `0x3ECF4` and replace the callees for USB and Bluetooth. The watchdog call at `0x40D44` immediately returns in this image. Each yield calls CDC flush, optionally Raw HID flush when Bluetooth is connected, then HID access, last report service and USB task dispatch. Bluetooth service requires both initialisation and a wireless keyboard. The routine has no direct call to the main keyboard scan.

The guest varies the storage busy delay from zero to three waits before each erase and write. It runs each base schedule with all eight combinations of the three Bluetooth conditions. All 2,048 schedules passed with 56,320 ordered yields, including 15,360 busy waits and 40,960 callback waits. This measures dispatch order and counts. Endpoint progress, radio activity and physical latency are outside this test.

## BLE metadata deadlines

The [stock timer guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/eeprom/metadata.rs) runs the released connection timer at `0x42524` and name timer at `0x426C0` with the 2,000 ms interval from `0x42970`. It records calls to the two save routines without touching bonds or storing peer data. Each cycle runs both timers before the periodic EEPROM poll as in the pinned application.

All 128 schedules matched the Rust EEPROM replay. They cover every combination of triggers at 0, 500 and 1,000 ms, both normally and across clock wrap. Retriggering restarts only the requested timer. Each active timer postpones periodic EEPROM updates, including the cycle that first exceeds 2,000 ms. With a pending brightness edit, a connection trigger at zero, a name trigger at 500 and a connection retrigger at 1,000, the saves become due at 2,501 and 3,001 ms. The periodic erase can start at 4,002 ms in that schedule. The metadata save hooks leave the pending brightness edit as the only changed byte.

## Cooperative metadata waits

The host journal and EEPROM model share the two timers. Run `Controller::metadata_cycle` before storage polling for each enabled BLE manager cycle. An active timer moves the deadline for a waiting edit, including on expiry. The caller receives the due flags. The timers alone never request a write, alter a frozen snapshot or postpone an explicit flush or planned reset.

The [dual socket test](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal.rs) held each of 68 erase and program requests in turn, accepted a later brightness edit with CDC blocked, then reset USB. All cases retained 77 and discarded the unprocessed 99. After reconnection, restarting only the name timer postponed the second save until 5,103 ms. Core tests also cover clock wrap and both immediate flush paths. These tests use RAM and simulated triggers.

## Peer record saves

The [peer guest](../../qemu/connection-guest/src/peers.rs) calls `0x423B0` and `0x425C0` with synthetic connected device data. All 820 calls matched on the cached and EEPROM copies of the 234 byte slice, adjacent guard bytes, dirty flag and commit count. Each channel varies one of the 40 record bytes or leaves every byte unchanged. Each save runs twice. The connection comparison covers the reference and six address bytes. The name comparison includes all 32 bytes, including bytes after an embedded zero.

The host writer queues full records for up to five slots. Later edits use the then selected channel. Repeated identical field values leave the pending deadline alone. Reconciliation can reset a pending record and a subsequent edit starts from that reset. All 68 blocked callback cases saved both channels and the accepted brightness byte, leaving the other bytes intact. This models cached metadata only. It cannot create or recover a bond.

## Channel changes before metadata expiry

The [channel guest](../../qemu/connection-guest/src/channels.rs) starts a connection timer, a name timer or both, invokes the stock channel switch handler and runs both released timers again at 2,000 and 2,001 ms. The handler's delay, advertising, disconnect, commit and flush operations are recorded. The synthetic peer ID, address and name can each stay at the original value or refresh to the destination value. Every slot starts occupied with unique synthetic metadata.

In all 480 cases the stock RAM and EEPROM buffers matched the Rust replay across all five records. No metadata commit occurred at 2,000 ms. At 2,001 ms the routines used the selected channel and current getter values. In 340 schedules at least one old field replaced a destination field. In 160 cases the ID and address came from different slots. These are deliberately constructed combinations. No bond was accessed and the test cannot establish which event orders occur on a keyboard.

The [pinned BLE implementation](https://github.com/Dygmalab/Ble_composite_dev/blob/01ea9aba4c13bea9608f2b2acc0683850249f431/Ble_composite_dev.c) stores the address at connection, updates the peer ID at security success and obtains the name separately. Disconnect clears the connected flag and handle. The three getter buffers remain available. Preserve this comparison before testing any [future safeguard](../../IMPROVEMENTS.md#ble-peer-reconciliation).

## Shorter cached device names

The [name replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/peers/names.rs) passes synthetic name responses to the released event handler at `0x321C4`. The callback at `0x42130` starts the name timer. It simulates a disconnect, a second response at 1,500 ms and timer polls at 3,500 and 3,501 ms. Empty response lists trigger no update.

All 1,089 pairs of lengths from zero through 32 matched the Rust cache, timer behaviour, final metadata and commit count. In all 528 pairs where the second response was shorter, bytes from the first response persisted in the saved suffix. This test supplies synthetic events directly. It makes no claim about which lengths a real peer sends. Rust refuses a response longer than the cache and leaves the previous bytes untouched.

## Interrupted channel and record saves

The [USB replay](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/metadata.rs) forces a channel switch save before the connection timer expires, then accepts a blocked brightness setter, connection data and a shortened name. It interrupts both saves before and after each of the 70 simulated request effects, with the previous or refreshed peer reference. Both sockets remain active during each USB turn.

At all 560 restarts the full 8,192 byte image matched the original, the channel switch alone or the complete later edit. The trailing blocked brightness command never ran. Cold recovery also checks that expired or interrupted metadata timers do not fire again. Atomic publication preserves the bytes supplied to the writer, including stale references if given stale input.

## Macro prefix uploads

The [release guest](../../qemu/connection-guest/src/tables.rs) calls reserve at `0x46048` and the Focus handler at `0x462EC`. It supplies parsed numeric arguments and records decimal output and separators. Stock updates the simulated EEPROM buffer, requests one commit and rebuilds the first entries of the index cache. The guest checks dirty state, adjacent bytes, the prefix and untouched suffix, cache positions and all 2,048 readback fields. No macro runs.

The [Rust replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/tests.rs) uses actual Focus lines and checks all 8,192 saved bytes plus the complete decimal reply after each cold start. Both passed 2,303 cases. The first 2,047 use every length from two through 2,048, ending with two zeroes after a run of report instructions. The final 256 replace only four bytes with a tap instruction, a byte value and two zeroes. The preserved suffix remains visible on readback. This does not establish stock behaviour for an interrupted serial line.

## Custom keymap prefix uploads

The [table guest](../../qemu/connection-guest/src/tables.rs) reserves ten layers through `0x47EE0` and calls the stock Focus handler at `0x48024`. It starts with transparent keys and submits every prefix length from one through 800. Inputs include no key, transparent, flagged keys, a modifier and a consumer usage. It checks high byte first storage, guard bytes, dirty state, one commit and every decimal field and space on readback.

The [Rust test](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/tests.rs) checks every saved byte and all 800 fields after cold restore. Both passed all 800 cases. These inputs avoid dynamic role conversion.

## Keymap role conversion

The [role guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/roles.rs) links the Rust settings replay alongside the pinned release. It seeds matching synthetic Superkey rows, counts active rows at `0x46F8E` and rebuilds stock aliases at `0x46FEE`. Rust restores the equivalent settings image. Each run uploads all 128 binding IDs, two ranges of numeric Qukeys and repeated boundary and collision values to both implementations. Stock receives parsed numbers. Rust receives decimal Focus lines.

All 32 combinations of tap rotation and hold family matched across 25,600 positions, both stored bytes and decimal readback. These cover plain and flagged modifiers, layer shifts and moves, including bindings beyond the active alias limit. Each case starts with empty alias history.

## Live role replacements

At `0x3E7FE` stock passes ten layers to `0x46F68`. The guest sets that separate manager limit at `0x200113B6`. Reserving the keymap alone left the limit zero and skipped both conversion passes. The guest also sets the Superkey storage base to 84.

Each of the 32 maps then receives 774, 420, 60, seven and one field through `0x47554` and Rust Focus, without clearing aliases between commands. Replacements introduce duplicate bindings, an erased row, extra actions and edits inside a row. All 160 matched both stored regions and all 774 Superkey and 800 keymap readback fields. Stock requests two commits per setter, one before and one after rewriting the keymap. The guest counts requests only. It does not model a durable intermediate image.

## Cold role readback

After each live replacement the ARM guest saves and clears the 2,392 byte stock manager, reloads the simulated EEPROM through `0x470C8`, compares all 800 keymap fields with a fresh Rust restore and resumes the live sequence. The final probe per sequence writes 70 numeric Qukeys starting at `0xC095`. All 70 stay numeric in storage. The live query returns ten numeric values and 60 stale Superkey IDs from the previous alias list. After a cold rebuild all 70 return numeric values on both implementations. The 192 cold queries requested no stock commits. This isolates manager startup from a whole device restart.

## Interrupted role publication

The [USB journal test](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/roles.rs) switches between 70 unflagged bindings and ten flagged bindings with 60 erased rows. All 800 key words change in both directions. It blocks CDC replies, queues a brightness change behind the replacement and interrupts each of 70 RAM requests before and after the effect. Across 280 cold starts the selected 8,192 bytes were always the complete previous or replacement image, with no queued brightness change. Both sockets service polls, and cold Focus reads verify the original binding IDs and corresponding rows after repair.

## Combo uploads

The [combo guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/combos.rs) calls the released handler at `0x45B30` with parsed fields and the Rust parser with decimal lines. Across all 289 upload lengths both matched the 326 stored bytes and all 289 returned fields. Stock requested 33 commits per map, one per record followed by the count. The 22 timer edits each requested one commit. This counts calls before the EEPROM timer runs.

The [Rust setter](../../crates/keyboard-engine/src/chords.rs) takes the low byte of count, position, layer and flags before limiting count to 32 and replacing positions outside the matrix with 255. Missing positions become 255. Missing layer, flags and action become zero. Zero and Auto Shift actions clear only the enabled bit. The window clamps to 5 through 500 ms and idle time to at most 1,000 ms.

[Cold restore](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/tests.rs) independently validates stored timer bounds, counts and positions. It keeps original flags even for disabled actions. The runtime still excludes those actions. The offline backup checker continues to require the complete modern table or an explicit legacy conversion.

## Combo startup

The [startup replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/combos.rs) invokes `0x45DA4` with the same 326 bytes passed to the explicit Rust stock boot model. All 4,096 combinations of 256 version bytes, four counts and four window and idle pairs agreed in both the live configuration and the EEPROM buffer. A version other than two triggers 35 commit requests to reset the entries, count, idle time and version. A valid window survives the migration. Invalid windows request a separate repair to 10 ms. With version two, an excessive count resets only the count, preserving the rows. This differs from clamping a live setter to 32.

## Auto Shift and Caps Word

The [paired guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/shift.rs) calls released setters and getters at `0x44AB0` and `0x44FE4`. Both enabled settings use the low byte as a boolean. Caps Word continuation keeps only its low three bits. Auto Shift timeout clamps to 50 through 2,000 ms and Caps Word timeout to at most 30,000 ms. Rust matched all eight stored bytes and returned numbers for 1,558 edits including two complete low byte cycles, with one stock commit request per edit.

The startup functions at `0x44BD4` and `0x4510C` restore defaults for invalid fields. All 1,024 paired starts matched the explicit stock boot model, including preservation of the unused Auto Shift byte. For example continuation 10 becomes two on upload and seven when repairing storage. Strict restore rejects that stored value.

## Colour prefixes and half payloads

The [ARM guest](../../qemu/connection-guest/src/tables/color.rs) runs the released `palette` and `colormap.map` handlers at `0x407DC` and `0x3FEA8`. It feeds whole groups in descending prefix lengths, comparing the 954 stored bytes and complete live and cold Rust replies with the stock buffer and live query. All 16 palette and 890 colour map lengths matched. Each edit requested one commit, then sent the packets before one effect refresh. The guest intercepts refresh and captures outgoing calls at `0x4B9AC`. No physical transport runs.

All 35,600 layer packets matched Rust's encoder on command, declared length, layer and meaningful nibbles. Each map produced ten key then ten underglow packets per side, left before right with synthetic IDs 1 and 2. The test excludes the unused high nibble and header continuation bit. All 48 palette broadcasts carried the expected starting index and RGBW bytes, including the last white byte in padding. The [known size discrepancy](../lighting-stock.md#palette-discrepancy-in-the-release) was present on every packet. The Rust encoder includes that byte in the declared payload. The replay checks logical destinations before sender stamping and does not establish bus timing.

## Interrupted lighting publication

The [journal replay](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/colour.rs) sends all 64 palette bytes and 1,780 indices in both orders. The second command enters at 1,000 or 1,001 ms, with its acknowledgement blocked and an additional brightness edit queued. Across 840 interruptions immediately before or after request effects, the earlier schedule selected only the original or complete updated image. The later schedule also allowed the first table alone once its marker was published. The blocked trailing edit never changed storage.

All 8,192 bytes were compared before [booting each assignment](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired.rs). The 1,680 simulated cold starts checked all three palette chunks, ten key and ten underglow layers, brightness and mode for each half. The journal guarantees a complete published image. A user profile spanning multiple Focus commands can still cross a save boundary.

## Idle timer uploads

The [ARM table guest](../../qemu/connection-guest/src/tables.rs) calls the release handler at `0x48974` and Rust Focus for 2,052 edits. The four settings agreed on the full 16 byte region, one stock commit per edit and decimal readback. A nonzero low byte enables true sleep, so 256 disables it and 257 enables it. The timers store seconds multiplied by 1,000 in four little endian bytes. The comparison includes 65,535 seconds and three distinct padding bytes. Strict cold validation continues to reject an invalid stored boolean.

## Default layer header

The [release guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/header.rs) feeds the handlers at `0x48404` and `0x48024`, intercepting layer moves at `0x44760`. The four header bytes, decimal readback and commit requests matched Rust over 6,144 default layer edits and 30 custom mode switches. The setter uses the low byte. Values below the layer count select that layer. Values from the layer count through 125 leave the selection alone. Values 126 through 255 store 126, which disables the startup move. Either custom mode edit changes an uninitialised default of 127 to 126.

Two further transitions deliberately differ. Selecting custom layers only after storing layer 10 or 11 leaves that index in the stock header despite a limit of ten. Rust falls back to zero and strict restore rejects the two stock headers. The guest checks both outcomes. No physical boot was attempted.

The [USB replay](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/header.rs) starts on layer three and clears the default with 255. A USB reset while the acknowledgement is blocked preserves layer three and discards the queued move to one. Across 280 interruptions in both layer modes, cold startup selected three before publication or zero with a saved default of 126 after publication.

## Factory layouts and transparent layers

The [layout guest](../../qemu/connection-guest/src/tables/layout.rs) checks all 240 KeyHoarder factory assignments against the manifest. It separately imports the 160 stock words at `0x502AD` and verifies their readback before comparing the two lookup modes. It supplies the released layer mask and order, rebuilds the stock source cache at `0x446C0` and updates each live position at `0x44690`. The Rust probe calls the normal keyboard lookup through the settings replay feature.

Both sides agreed across every active mask in ascending and descending activation order, including empty sets. That is 10,240 stacks and 819,200 positions. A synthetic map mixes explicit empty positions, transparent entries, ordinary keys, modifier flags and volume. For each of 222 ordered layer pairs, two live uploads changed transparency without refreshing the cached source. Every position matched after both edits, after a Rust cold restore with the stack reapplied and after refreshing the running stack. This compares lookups before any key action runs.

The live switch replay keeps a nonempty mask in the ten shared layer indices, changes `keymap.onlyCustom` and switches back before any layer event. All 8,184 transitions agreed on the 80 resolved words with the previous source layer cached. Both initial modes and both activation orders are covered. The test excludes active layers 10 and 11, which cannot stay selected in custom mode.

## Release header sealing

The [ARM guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/header.rs) calls the release allocators at `0x482b0` and `0x482e8` with the 16 fixed and three appended sizes. The appended allocations leave the CRC unchanged. The cursor reaches 6,856 and refuses both kinds of allocation after sealing. EEPROM begin supplies disposable RAM, commit counts requests and the layer move hook records its argument before clamping.

For each version byte and packed layer byte the guest tries an erased CRC, 7,418 and 7,419. It runs initialisation at `0x48244`, sealing at `0x48394` and the next cycle at `0x483f0`. It checks both header copies, the first payload byte, stored CRC, validity flag, commit requests and requested layer. Version 255 triggers a version write and only clears a packed layer byte of 255. An erased CRC on version 1 triggers another commit and sets validity. An existing matching CRC leaves validity clear on cold start.

Rust accepted 104 of 196,608 combinations and matched the resulting four bytes. In 920 other cases stock requested a layer below 126 but outside the available 10 or 12 layers. The release move routine clamps unavailable layers to zero. Rust rejects those imports and leaves the supplied bytes untouched. The remaining cases failed version or CRC checks. These checks cover header handling only. No commit reaches flash.

### Serial storage replies

The [serial guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/serial.rs) supplies a RAM stream to the stock command loop at `0x48614`. Command extraction, routing through `0x3ec40` and `0x3eae4`, plugin handling, printing and the final `\r\n.\r\n` all run from the pinned image. Manager storage follows the pointer literals in that dispatcher. Rust receives the same complete line through `Focus::push_stream`. The guest compares every byte including the terminator and checks consumption through the newline.

All 624 bodies matched for `settings.crc`, `settings.version`, `settings.valid?`, `settings.defaultLayer`, `eeprom.free` and `eeprom.contents`. No query requested a commit. Rust uses an explicit model save for a newly sealed CRC and a restored session for an existing CRC. This comparison covers the disposable persistence model. The volatile device still answers as described at the top of this page.

### Decimal header writes

The guest also provides the USB stream read and peek methods, holds the clock fixed and calls the unmodified release integer parser at `0x3d6d4`. Each pass sets up two factory and ten custom layers. It writes `keymap.onlyCustom` twice and then sends five digit `settings.defaultLayer` values from 2 through 511 plus 999, 1,000, 32,767, 32,768 and 65,535. The two passes end in different layer modes.

All 1,034 edits consumed the decimal bytes, finished at the newline and requested a commit. Rust captured each edit into the disposable EEPROM buffer. The four stored bytes and all 3,102 serial responses for validity, default layer and layer mode matched, including repeated values and out of range layer numbers. The first mode write sets validity even when it leaves the header unchanged.

### Serial table transfers

The same stream runs the release macro and custom keymap handlers with decimal text for 20 uploads each. Lengths range from two values to the full 2,048 bytes or 800 words. The guest checks consumption, one commit, the complete affected EEPROM slice including untouched tails, and `settings.valid?` staying false. All 40 transfers matched. The pinned image produced the same body as both live Rust and Rust restored from the captured buffer for all 80 readbacks.

Rust drains responses in 64 byte packets, including a final empty packet when the framed length is divisible by 64. The last three uploads per table use 58, 59 and 60 two digit values followed by zeros. Framed macro lengths are 4,159, 4,160 and 4,161 bytes. Keymap lengths are 1,663, 1,664 and 1,665 bytes. The guest compares both complete response frames. It does not simulate USB scheduling or measure packet timing here.

The regular [release comparison](../../tools/xtask/src/connection.rs) enables the compact device reply window. All numeric table checks drain 64 byte packets, retaining at most five decimal digits across a packet boundary before writing each expected word. The full and compact builds produced identical guest summaries with the same assertions enabled.

### Combined serial save

The [batch guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/batch.rs) uploads macros, custom keys, Superkeys, combos, palette and colour map in 12 orders. Each table starts a forward and a reverse sequence. The guest initialises the stock managers and uses the same release parser and formatter as the single table cases. It suppresses lighting delivery and counts release commit requests. The counts per upload are 1, 1, 2, 33, 1 and 1 respectively.

All 72 complete 8,192 byte buffers matched after capture. The Rust model polls at zero, receives the six edits at milliseconds zero through five, retains the original pages through 1,005 ms and begins saving at 1,006 ms. The guest completes the two simulated operations, restores a fresh Rust session and compares all six live and cold replies with the release. This first pass checks release buffer edits and models the delayed save in Rust.

The second pass restores the stock commit routine at `0x3f640` before repeating all 12 orders. The six reverse sequences cross a 32 bit clock wrap. Six runs poll before any edits and six defer the first poll until 23 ms. Each edit drives the release dirty flag and commit directly. The guest compares pending state, timer start and stored pages with the same Rust EEPROM instance used to capture the Focus edits.

All 72 timed uploads matched. The timer starts at the last edit (5 ms) when polling is active or at 23 ms when polling begins later. The release kept the old pages through exactly 1,000 ms of elapsed time in each case. One millisecond later all 12 saves matched through simulated busy waits, delayed callbacks and both stored pages. Storage services operate exclusively on disposable guest RAM.

### Identical uploads and temporary writes

The batch guest repeats all six uploads after each successful save and again from a clean EEPROM session for each command. Six of the twelve maps bind converted Superkeys. The other six contain ordinary keys. Every repeated upload leaves all 8,192 bytes unchanged.

Stock requests another delayed save on all 72 warm repeats. Its dirty flag persists through a successful write. On cold repeats, only the six Superkey table uploads with bound aliases schedule another save. The two conversion passes temporarily restore Superkey IDs before reapplying the numeric Qukeys. This matters even when the final stored bytes match. Both the stored pages and the timer state matched through all 144 repeats after the replay fix.

The [EEPROM replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/eeprom.rs) records the temporary change as each bounded remap step resolves an alias. The [cooperative writer](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/writer/tests.rs) compares the final snapshot and skips an unnecessary erase. Device builds omit the replay flag.

### Publication against release pages

The ARM guest feeds the same six decimal commands in each of the 12 orders to the cooperative Rust journal. It checks the selected 8,192 bytes before each request and after every simulated page erase and word program. The old image stays selected through the first copy. The publish word selects the complete release result before its callback. Selection remains unchanged during the second copy and retirement.

All 49,224 boundaries matched across 840 requests, including clock wrap. Each complete retry of the six commands issued zero storage requests and retained the same readbacks. The comparison assumes whole word marker updates and checks selection in RAM. Physical erase and partial marker behaviour remain unverified.

### Complete USB retry during publication

The [dual socket retry test](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/retry.rs) blocks the final setter acknowledgement and delays each of 70 journal operations in turn. It applies half of the whole units in the pending request, resets USB, configures again and resends the complete restore before completing the request. The second pass removes and restores VBUS before reset while the processor remains powered. The SPI sockets both poll and rearm on every turn.

All 140 synthetic and 140 private runs dropped the stale acknowledgement, matched live and cold readbacks and selected exactly the uninterrupted restore. The second quiet interval expired without issuing a second transaction. The synthetic restore includes all six large tables, brightness and a default layer. No private profile bytes are tracked.

#### Retry at the callback deadline

The successful callbacks above now arrive at 499 ms. A further 560 runs deliver success at 500 ms with the held operation partly applied or fully applied. The bus reset cases deliver the callback before the poll at that timestamp. The VBUS cases poll first. All past deadline callbacks were rejected, no subsequent storage request ran and even an acknowledged simulated reboot remained blocked. Live Focus still exposed the uploaded profile.

The selected image stayed at factory defaults before publication and matched the complete profile once the marker took effect, including timeout at publication itself. Each test discarded the simulated session, reopened the retained bytes and completed the full restore. All cold readbacks matched. The test assumes no further changes to RAM after dropping the session. It cannot predict the state of a physical operation after a timeout.

### Superseding a pending profile

Two synthetic profiles differ in brightness, default layer and all six large tables. The USB replay sends them in both orders, delaying each of the first transaction's 70 operations while uploading and reading back the replacement. The first callback succeeds at 499 ms. The second save waits for the rest of its own quiet period.

All 280 runs cut the second transaction at publication. Before applying its marker, a restart selected the first complete profile. After applying the marker but before completing the callback, a restart selected the second. Both SPI sockets remained armed. Both orders matched independent uninterrupted saves and all eight cold responses after any required repair.

### Timing preferences through the serial parser

The [preference guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/preferences.rs) runs 20 boundary values through each of 16 mouse, Qukey and Superkey commands. It checks serial bodies, commit counts and the entire EEPROM working buffer after each edit. All 320 edits matched, including the minimum hold side effect on overlap, the hold start reset and the wait guard after reaching 2,000.

For the three mouse delays and Qukey hold timeout the guest also sends each value above 255 as a single decimal before sending low and high bytes separately. In all 44 cases the release consumed the full decimal text, stored only the low byte and returned that byte. The split form restored the intended value. Rust deliberately preserves both forms as described in [split timing setters](#split-timing-setters-and-reset-during-remapping).

### Serial backup coverage

The guest records coverage only after comparing serial bytes successfully. It requires a read and a write for every name returned by `image::backup_commands`. All 43 names passed. This includes the six large tables, both layer controls, 16 timing preferences and 19 other settings. The guest also tests the scan interval outside the backup list.

The final group passed 400 edits with 20 values per command, covering clamping, byte narrowing, rejected RF power levels and volatile channel hopping. Each edit compares the complete EEPROM buffer and checks commit requests. The radio stays disabled, with all device output confined to the simulator. Coverage of a name does not establish physical behaviour or equality for every input.

### Queued and interrupted command names

Each serial comparison now queues a second query before the first command runs. It checks consumption through each newline, both framed replies in a shared output stream and a third idle cycle with no further output. All 7,512 pairs matched. The second query rotates among version, layout CRC and free space.

The [pinned TinyUSB stream](https://github.com/Dygmalab/Adafruit_TinyUSB_Arduino/blob/492de6fd902d850b9440ccbd56836c9c8b78c276/src/arduino/Adafruit_USBD_CDC.cpp) returns a negative value when reading or peeking an empty FIFO. The guest supplies that condition after every possible nonempty prefix of `settings.crc`, `settings.valid?` and `eeprom.free`, including a delay just before the newline. The remaining bytes arrive on the following cycle. Across 38 cuts the release produced two empty replies. Its command loop reads up to 32 bytes without waiting for more input. Rust retained the prefix and returned one complete reply. Neither requested a commit. This models an empty stream between cycles, not a measurement of physical USB packet timing.

### Embassy CDC fragments

The [dual socket USB replay](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/fragments.rs) interrupts each of 43 backup queries after each nonempty prefix of the command name. Across 732 splits a 1,001 ms pause produced no reply until the rest of the line arrived. Every reply matched the complete request. A further 2,196 cases reset USB, cycle VBUS or suspend and resume at those splits. The next CRC request always returned a clean reply. No storage request was issued.

For the six large synthetic setters the replay also stops at every complete 64 byte packet and immediately before the newline. The same three disruptions gave 852 cases. Each retained the original table readback. A subsequent brightness save matched the independent expected image in all 8,192 bytes. This catches staged values leaking into a later save even without an early acknowledgement.

### Decimal input pauses

The [release guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/stalls.rs) runs the serial dispatcher at `0x48614` with the stock integer parser and timed peek at `0x3d64a`. It sets the stream timeout to the pinned Arduino default of 1,000 ms. Only the clock and yield functions are replaced for timing. The first yield exposes the remaining bytes and advances the clock. This tests the timeout boundary, without measuring a physical CDC delay.

The guest pauses at every decimal prefix, including before the first digit and before the newline, for mouse speed, Qukey minimum hold time, Superkey timeout and hold start. Delays of 0, 999, 1,000 and 1,001 ms run from zero and across clock wrap. All 160 requests gave a normal acknowledgement. At or beyond the timeout stock committed zero 16 times and a shorter decimal 48 times. The remaining 96 values were complete. Whole buffer comparisons include the minimum hold mirror. Rust always waited for the newline and saved the complete value.

The same 160 pauses passed through Embassy CDC with both sockets active and a previous brightness edit pending. The prefix produced no reply and left the original deadline intact. At 1,001 ms the earlier edit completed its own save. At shorter delays the newline combined both edits into one save. Each save required 70 simulated requests including both publication markers. The selected image matched the complete edits after the final deadline.

The three mouse delays and Qukey hold timeout add 256 cases with the split argument `253 149`. At the timeout, a pause before or inside the low byte retained only its decimal prefix in 48 cases. A pause inside the high byte left the suffix, either 49 or 9, in 32 cases. The stock loop accepts extra values and lets the last high byte win. Pauses either side of the separating space preserved the full word. All 416 cases now check both an uninterrupted CDC save and a simulated stop before delivering the suffix. The selected image at the stop contained only the earlier edit if it was due, otherwise the original image.

### Complete serial profiles

The [shared synthetic input](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/fixture.rs) supplies all 43 settings in backup iterator order and in reverse, including full tables, split delays, layer changes, converted Superkeys and a volatile channel setting. These are controlled test orders. The [release guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/profile.rs) compares the working image after each of 86 edits, checks the timer and old pages at 1,000 ms, then compares the saved pages at 1,001 ms. It matched 172 replies across live and reloaded settings. The reload initialises the tested caches from the saved pages without running a whole device boot. Queued command coverage now totals 7,770 pairs.

A combined fade and colour map restore exposed a test harness error. Replacing the six byte fade setter at `0x3fab0` with an eight byte branch damaged the colour reader at `0x3fab6`. Both the profile guest and all 327,680 LED setter cases now run the original fade instruction sequence against an effect object in scratch RAM.

The [Embassy replay](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/profile.rs) stopped after every command in both orders at both timer boundaries. All 172 selected images matched, including the case with just a volatile change. At 1,001 ms it also checked all 43 live replies and all 43 replies after reopening each journal, totalling 7,396 checks with both SPI sockets active.

### Restart after acknowledgement

The same 172 cases now restart the RAM controller and compare two retry strategies. Sending the entire synthetic profile restored the expected image and live channel value all 172 times. Continuing from the next line lost persistent edits in 85 of the 86 stops at 1,000 ms. The exception had sent only the volatile channel value. At 1,001 ms all 86 prefixes had the intended durable state. In both groups a channel value sent before restart returned to zero unless sent again.

For a known interrupted restore, retry the whole validated profile in its original replay order. An acknowledgement establishes that a line was processed. It provides no evidence of publication. These results concern the RAM journal simulation only.

### Resume risk in an export

`cargo check-recovery --replay <export.json>` now compares the final 8,192 bytes when continuing after each acknowledged command. It models starting again from the original image, saving every acknowledged edit and saving only an earlier prefix. It counts skipped nonzero volatile channel settings separately. These diagnostics leave the input file untouched. A differing result describes what would happen with an incomplete retry. The checker still requires a full retry to restore the expected image.

In the 35 setting private rehearsal, all 35 resumes before the first save differed, as did 581 of 595 resumes with some earlier commands saved. Saving through the acknowledged setting gave zero differences. Reapplying the export over itself gave zero differences across all 665 combinations. The full retries passed all 60 original interruptions and all 35 repeated interruptions.

### Pauses inside table values

The [stall guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/stalls.rs) also sends short macro and keymap edits over a preloaded image. A fifth nonzero macro byte makes an extra zero observable. It pauses at each position of `8 123 0 0` and `4 260 5 6` with the same four delays and two clock origins as the scalar cases. In 48 of 160 cases the release consumed an extra field. A timeout before a digit turned the preceding numeric prefix into a separate field, or inserted zero when the prefix was empty. The suffix became the next field and subsequent entries shifted by one. Every case still received a normal acknowledgement.

The Rust parser matched the uninterrupted four fields and preserved the tail in every case. Embassy CDC also passed these 160 pauses and 160 stops with a previous brightness edit pending. These are bounded prefix edits in RAM. They do not test overflow beyond a table.

In all 48 shifted cases, resending the original four fields left the fifth entry damaged. The guest checks the full reply and saved buffer after each retry. Supplying the entire intended table from the uninterrupted image repaired all 48 cases, including the fifth macro byte and fifth key. Recovery therefore needs a known good source for the untouched tail. The guest now compares 7,962 queued pairs.

### CDC packet boundary pauses

The [shared fixture](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/fixture.rs) ends packet one, two, three or four immediately before a three digit field or after each digit. For both tables and both clock origins the same four delays give 256 cases. All 96 cases at or beyond the timeout with digits remaining shifted the stock table. All 832 delayed serial inputs, including the earlier scalar and short table cases, now queue a CRC query in the suffix. The guest checks both framed replies and exact line consumption.

The [Embassy replay](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/profile.rs) tests these 256 aligned inputs twice. In half the cases CDC IN stays blocked from the last packet until after the journal has saved the edit. All 512 runs returned the acknowledgement followed by the CRC reply, preserved the uninterrupted image and completed exactly one save while both sockets polled. Packet placement is synthetic.

### Bazecor wireless template

Use `CARGO_NET_OFFLINE=true cargo check-recovery --replay-template <template.json> [--over <export.json>] [--repeat-cuts]` for an offline template rehearsal. The captured export and any previous profile still require full macro data. The [pinned restore loop](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/backup/Backup.ts#L381-L440) trims values, moves Superkeys before the keymap and waits for each reply. The Rust rehearsal sends the short fields as supplied and compares readbacks with the prior tail. It ignores five empty Bluetooth placeholders in template mode, rejects nonempty peer commands and always skips pairing.

The [bundled wireless template](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/defaultBackups/Defy-wireless-backup.json) supplied 30 settings. It replaced 34 macro bytes and seven Superkey words. All 2,014 other bytes and 767 other words were retained, including when starting from the private export. Both runs passed 142 transaction boundaries and 4,903 repair interruptions. Full retries passed 47 cases from factory and 46 over the previous profile. Sending a template can leave previous user data present.

### Public template in QEMU and Embassy

Run `cargo xtask connection --template` in the cached shell. The [fixture generator](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/neuron-inspect/examples/bazecor-template.rs) reads only the pinned public Git object with lazy fetching disabled and verifies its SHA256 before extracting the 30 supported numeric settings. It writes the trimmed lines under ignored `target/connection`, placing Superkeys before the keymap. Neither identifiers nor private exports enter the guest.

The guest starts from the sealed custom layout defaults and the synthetic reverse profile. The release and Rust matched all 60 edits, including entire working buffers, deferred saves and 172 live and reloaded queries across all 43 settings. This raises the optional run to 8,194 queued pairs. The Embassy test also sends Bazecor's final `led.mode 0`, stops after each of 31 lines at 1,000 and 1,001 ms, and checks a full retry. All 124 cases converged. The guest tests serial calls and simulated EEPROM services, without launching Bazecor or driving hardware.

### Lighting modes during pending writes

The [host replay](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/fragments.rs) holds each of the 70 requests for a brightness save. With the reply blocked, it sends `led.mode 257` and queues `led.mode 0` in the same packet. It resets USB, suspends and resumes, or removes and restores USB power at 499 ms without restarting the simulated controller. All 210 cases retained mode 1, discarded the unread reset to mode 0 and completed the original callback with one millisecond remaining. No second save was scheduled. Reopening the journal gave mode 0 and brightness 42. This tests a device that remains powered during USB loss.

### Mode changes during queued saves

Run `cargo xtask journal --split --mode --trace` and repeat with `--n2`. For the control use `--later` without `--mode`. The guest keeps the same macro readback and second brightness edit. It replaces the final brightness query with `led.mode 257`, a mode query and `led.mode 0`. It checks all 4,128 reply bytes, the final brightness, the 1,001 ms timer and the same 452 keyboard reports with and without a 48 turn HID stall. A separate byte audit identifies the reply turns for the trace analyser.

The table gives socket two rearming delays in guest instructions for the mode sequence. Split takes the larger of the USB and storage arrival delays on the same turn.

| Turn and event | Default combined | Default split | N2 combined | N2 split |
| --- | ---: | ---: | ---: | ---: |
| Peak over all 490 turns | 7,378 | 5,746 | 7,386 | 5,720 |
| 343, edit brightness | 6,290 | 5,746 | 6,261 | 5,720 |
| 345, select mode 1 | 4,996 | 4,981 | 4,984 | 4,969 |
| 346, query mode | 4,619 | 4,454 | 4,605 | 4,443 |
| 347, select mode 0 | 5,249 | 4,705 | 5,233 | 4,692 |

Both controls had identical peaks to their mode runs. The combined peak occurred on turn 290 and the split peak on turn 343. The mode sequence added 4,505 guest instructions on default and 4,477 on N2 over the first save. The second save was unchanged. Split reduced the first save delay on 171 turns by default and 170 with N2, increasing five and six turns respectively by up to 376 instructions. These comparisons concern simulated storage work only.

### Volatile modes during ARM repair

Run `cargo xtask journal --split --mode --cuts edit` with and without `--n2`. Repeat with `--cuts 1` and `--cuts repeat`. The guest requests the mode before reading brightness on each restart. During the edit case a single 64 byte CDC packet queries the mode, sets brightness 83, selects mode 257 and queries both results. The guest requires mode 0 on reopening, mode 1 while live, all five replies by turn 24 during repair, and the original four keyboard reports in either release order. It checks the full selected image after each interruption.

Both builds passed 1,704 interrupted saves, 2,604 second interruptions and 1,752 repair edit cases each. Mode changes stayed volatile. Only published brightness edits survived restart.

### Restored template on both halves

The optional template run now [boots the selected images](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired/template.rs) over each socket assignment. It checks the complete palette, ten key layers, ten underglow layers, brightness and layer mode on both simulated receivers. A tap on the left thumb binding produced Ctrl+C. A 210 ms hold produced Ctrl+V. The right thumb macro produced 28 HID reports including both Shift sequences. Every gesture ended with a neutral report. These checks matched from both starting images. They cover the public fixture only.

### Bindings in partial templates

After a cold start, `--replay-template` counts keymap positions across all layers, including repeated bindings. It uses the firmware macro parser and reads converted Superkey aliases. A macro may need retained bytes even for its terminator. A Superkey warning counts a record with fewer than six supplied words, even when all five actions were supplied. These counts describe the stored map and do not prove a position can be reached.

The public template had zero direct dependencies and zero missing macros both from factory settings and over the previous export. Both runs passed another 4,903 repair boundaries. A [synthetic test](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired/template.rs) replaced four macro bytes and seven Superkey words over two different saved profiles. After restart the same left tap produced C in both. The 300 ms hold produced D or E and the right macro produced T or Y according to the previous profile. Both socket assignments matched. Supply complete records and macro programs to make those bindings independent of prior data.

The checker follows the [macro call graph](../../crates/keyboard-engine/src/macros/dependencies.rs) through key down, tap and sequence instructions, and resolves Superkey actions through the same role table used by typing. A visited set bounds cycles. Each position counts once per category, even with multiple gestures leading to the same program. A position can depend on retained data and call a missing program. Key up alone does not start a macro. The public fixture again returned zero in all categories. The synthetic test reached the same T or Y by direct binding, nested call and a Superkey tap invoking the nested call across both socket assignments.

Configured combo actions have separate counts. The checker uses the firmware combo loader, so disabled rows, duplicate members and rows above the count do not contribute. It does not simulate whether a layer and its members are currently reachable. The public template reported zero in both categories from both starting profiles.

A saved A+B combo spanning the sockets called macro zero, which called macro one after the edit. With the combo table omitted, a four byte macro prefix replayed the old T. A following zero terminated the table and Rust emitted no key. Explicitly replacing the second program produced Y. Both press orders and both socket assignments passed. The termination check describes Rust playback only.

### Playback after shortening a macro table

The [QEMU guest](../../qemu/connection-guest/src/tables.rs) loads 61 synthetic taps and shortens the table to each length from one through 60 programs. Each program has either three bytes or four with an initial explicit report instruction. Macro zero taps F, the rest tap G. The extra zero after the last complete program ends the index. This keeps both terminators inside the 63 entry cache. The guest checks all 63 offsets, full storage and decimal readbacks and calls release playback at `0x46100` for IDs 0 through 60. It captures the tap at `0x46068`, skips delays and supplies inactive OneShot state. The cold comparison clears the cache and repeats storage reservation against unchanged RAM. It does not boot the whole application.

Across 14,640 comparisons, all 7,320 present bindings matched the injected key and Rust sent press then release. Rust rejected all 7,320 absent bindings. The release behaved as follows in each set of 3,660 absent bindings.

| Position after last present binding | Count | Live after shortening | Cache rebuilt |
| --- | ---: | --- | --- |
| First | 120 | Silent | Silent |
| Second, three byte programs | 59 | Silent | Silent |
| Second, four byte programs | 59 | G | G |
| Later | 3,422 | G | F |

The release stores an offset after each end marker before testing for two consecutive ends. Its second missing ID can start inside the old program. The four byte fixture leaves a complete tap there. Later slots keep old offsets until the cache is cleared, then point to macro zero. This matches the pinned DynamicMacros source. Keep the bounded Rust behaviour. Remove absent references or supply complete programs before relying on a profile. The test never indexes outside the released cache and makes no prediction for larger IDs.

Both `--replay` and `--replay-template` now warn about missing macro targets in the restored image. The warning reports aggregate counts and leaves the original data and strict readback checks intact. A complete synthetic export triggered the warning for two keymap positions and one combo. The private export passed from factory and over itself without missing targets.

The host checker also scans instruction boundaries for two consecutive ends. The release cache has 63 offsets. Slot zero is the start, each program adds one offset and the final marker adds another. A terminated table therefore fits at most 61 programs. The checker warns when termination requires retained bytes, the scan exceeds capacity or it cannot verify the end. Host tests cover one through 128 programs, sequence operands containing zero, truncated operands and unknown instructions. Larger tables are never run on the stock guest. Rust retains its 128 program limit. The public fixture and private export passed without these warnings.

### Macro replacement during blocked saves

The [journal USB test](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/macros.rs) holds B through a wait, blocks CDC and keyboard writes, then shortens the macro table or replaces that binding with D. Each replay interrupts one of 70 save requests before or after applying its RAM effect. Both SPI sockets poll on every turn. The B release drained exactly once while the CDC reply and storage completion were still blocked.

All 280 cases restored the complete selected image. Triggering the same ID during restart produced the original B before publication, then silence or D according to the published edit. Repair did not change the selected bytes. This tests volatile journal recovery only.

### Macro installation before acknowledgement

The original 280 interruption checks at `260907c` inspected the release at keyboard time 20 ms. The previous B could finish its 10 ms wait by then. Moving the assertion to 3 ms reproduced a problem. The journal could save a new table while the running keyboard still held the old B because CDC IN was blocked. The simulator controls storage and keyboard time separately to distinguish cancellation from ordinary expiry.

[CDC](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/usb-composite/src/cdc.rs) now installs an accepted macro table before waiting on its acknowledgement. Only the dirty macro map is consumed early. Triggers, reboot requests and other settings keep their previous ordering. This is a Rust scheduling decision. The stock player runs synchronously.

All 280 cases now require the release at 3 ms. A further 280 cover A and B held across both simulated SPI sockets while the old macro injects another B. Both release orders kept the remaining physical key and ended at neutral, with blocked CDC and one HID packet at a time. Another 12 cases cover 7, 31, 32 and 2,048 byte replacements across a USB reset. Missing newlines and an invalid last byte preserved the original wait and scheduled no save. Complete commands cancelled the wait and survived reset.

The queued mode workload still delivered 452 keyboard reports for each trace. The default combined socket two peak moved from 7,378 to 7,380 guest instructions. N2 stayed at 7,386. Servicing SPI before storage measured 5,734 and 5,741 respectively, previously 5,746 and 5,720. These are simulated counts for the mixed workload.

### Layer restoration while CDC is stalled

Applying a new macro before the acknowledgement initially left wired lighting on layer one after an explicit macro released its temporary shift. The keyboard had already returned to zero. With no published HID report, the next tick did not need to rescan. The [CDC handler](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/usb-composite/src/cdc.rs) now copies the keyboard's layer to the display immediately when it consumes a macro edit.

The [wired tests](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired.rs) cover shift and next layer actions with explicit and implicit reports, with HID writable and stalled. Both hands received layer one then zero before CDC resumed. Lens notifications arrived in order and resuming the acknowledgement caused no extra mode packet. With a physical shift held on either hand, an injected release followed by cancellation restored that shift until the physical release. All 20 socket and gesture combinations passed.

### OneShots and held triggers during replacement

When an upload stopped a waiting macro, a released OneShot could remain armed for the next physical key. The [keyboard](../../crates/keyboard-engine/src/keyboard.rs) now finishes released OneShots during active macro replacement before processing another scan. This follows the [normal outer return rule](bazecor-focus.md#nested-macros-and-oneshot) for held and sticky protection. Stock cannot process an upload during a synchronous wait. Rust deliberately discards unpublished macro edits on cancellation.

The [USB tests](../../firmware/dygma/defy/neuron-wireless/tests/usb/lighting/oneshot.rs) cover 17 cases with the acknowledgement blocked. Released Shift and layers one through seven were consumed, including a nested wait and a macro with a published tap. Held, sticky and unused modifiers survived. A separate [wired trigger test](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired/remap.rs) ran 12 combinations of socket order, held hand and table length. A held trigger did not restart automatically. A fresh press on either hand played the replacement before CDC resumed. The queued Focus trigger played once after both acknowledgements could proceed.

### Other HID outputs during replacement

In [eight mixed output cases](../../firmware/dygma/defy/neuron-wireless/tests/usb/lighting/macro_mouse.rs), cancellation dropped hidden actions, released published B, volume and pointer buttons, and preserved overlapping physical volume and mouse holds until their own releases. The [nested overlay test](https://github.com/mbwilding/KeyHoarder/blob/29f91b5/firmware/dygma/defy/neuron-wireless/tests/usb/lighting/macro_overlay.rs) varied the number of delivered events from zero to three across both trigger paths. All eight runs closed the double tap and both simple controls after their queued downs.

A further [18 journal cases](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/macros.rs) interrupted a replacement with bus reset, suspend or simulated USB removal at either publication marker. The old macro had injected a Lens hold and a temporary layer. Reconnection cleared only delivered state, discarded the trailing trigger and played the new program on a fresh command. The complete selected image still depended on which marker had taken effect. The [ARM timing and interruption checks](focus-timing.md#macro-cancellation-and-early-installation) passed on both builds.

## Mixed macro bindings during restore

The offline replay checks every saved prefix against the starting and final cold images. It compares each custom position and gesture slot, plus configured combos by member set and layer. It follows nested macro calls and compares complete programs by ID, ignoring changes in byte offsets. The warning counts stops with at least one unexpected combination. The check covers stored bindings even on inactive layers. It cannot predict whether a particular gesture will fire or whether different programs emit equivalent reports.

In the Embassy simulation the starting profile bound left position 0 to P through macro 0. The replacement moved that trigger to right position 15 and changed its program to Q. Both halves sent a press and release after each cold start. Each order covered 70 storage requests with interruption before and after applying the request in RAM.

| Save schedule | Interruptions | Mixed cold images |
| --- | ---: | ---: |
| Each command saved separately, both transactions | 560 | 280 |
| Second edit immediately or at 1,000 ms | 560 | 0 |
| Second edit acknowledged with the first save pending at 1,001 ms | 280 | 140 |

Saving the keymap first produced P on the right. Saving the macro first produced Q on the left. Repair preserved the selected image. Acknowledgement of the second edit did not update the frozen first save. The quiet timer can group edits but provides no transaction guarantee.

The bundled public wireless template assigns position 79 at command 2 and writes macro 0 at command 20. All 18 saved prefixes from 2 through 19 exposed the new binding with the previous program. With untouched factory settings the right thumb sent End after command 2 and no keyboard report after commands 3 through 19. The seeded profile already enabled custom layers and tapped T at all 18 stops. These 36 simulated presses used the public template in its original order. Avoid typing during restoration and replay the complete validated profile after interruption. The model uses disposable RAM only.

### Completed suffix retries

For a 30 command restore, every acknowledgement from 1 through 30 can coincide with any saved prefix up to that point, including none. This gives 495 schedules per starting profile. With the public template, saving through command 2 to 19 and acknowledging through command 20 to 30 leaves 198 schedules where sending only the remaining commands skips the new macro. These counts describe coverage, not failure probabilities.

The [Embassy replay](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/profile.rs) checked all 990 schedules from factory and seeded settings. Of the 396 mixed results, the right thumb sent End in 11 cases, no keyboard report in 187 and T in 198. Each returned the expected `settings.crc` and `keymap.custom` after cold start. Only `macros.map` among those three queries detected the mismatch. The CRC checks the layout. Compare all restored tables after cold start. Replaying the full profile restored every byte in each of the 396 cases.

The offline checker now counts completed suffix retries with unexpected macro bindings separately from stops during an upload. Neither the private export from factory nor the public template over that export triggered a mixed macro warning. Other settings still differed after skipped writes.

### Superkey actions after a suffix retry

Compare all five effective action slots at each custom position against both cold profiles, including converted Qukeys and modifier flags. This is separate from following the macro programs referenced by those slots. A change in timing alone does not change the slots. An inactive position can still contribute to a warning.

In each public template run one of the 495 schedules lost the first acknowledged command before saving, then wrote the keymap and everything after it. Position 64 referenced the previous Superkey record. On the simulated left thumb, tap and hold sent no reports from factory and produced A and D from a seeded record. The complete template binds Ctrl+C and Ctrl+V there. Full replay repaired both images. Moving a separate synthetic Superkey between positions also gave one mixed saved stop and three mixed resumes in either command order with a third unrelated setter.

The private export from factory flagged one of 665 resumes. The public template over that export flagged one of 30 saved stops and 30 of 495 resumes. Repeating the same private profile was clean. These are static comparisons in RAM. No private actions were played.

### Full replay after a failed resume

The checker reopens each different saved image produced by a suffix retry, sends the complete validated profile, checks live readback and requires exact equality with the intended saved image. The public template from factory repaired 437 of 437 mismatches in 495 schedules. The private export from factory repaired 616 of 616 in 665 schedules. Applying the public template over that export repaired 443 of 443 in 495 schedules. Repeating the private export over itself produced no mismatches. The Embassy simulation separately checked all different images in the 990 public template runs. These comparisons exclude volatile state such as channel hopping.

### Live readback during a stalled save

The Embassy simulation uploaded all 43 synthetic settings in forward order and then tested reverse order across timer wrap. For each order it held each of 70 requests and tested both sides of applying the request in RAM. All 43 replies matched the live profile in all 280 cases while waiting and again at the 500 ms callback timeout. The fault blocked reset readiness. Reading the settings did not cause another submission. These reads ran with the simulated clock fixed at each observation point.

Cold start selected the starting profile in 140 cases and the replacement in 140. All cold replies matched the selected image including the reset of volatile channel hopping. The publication marker determined the result. Even complete live readback can mask a lost save. Compare the restored settings after a cold start when checking persistence. No device reset or storage write was performed.

### Damage after verification

The [single bit sweep](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/journal/validation.rs) changed every bit individually in an 8,192 byte synthetic image. Cooperative validation and strict cold restore agreed in all 65,536 cases. They rejected 1,724 changes and accepted 63,812. All 12,800 keymap bit changes and 16,384 macro bit changes passed. This measures field validation on a particular fixture. It does not estimate device failure rates.

The [socket test](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/macros.rs) placed P on the left directly and P on the right through macro 0. Clearing one low bit in either usage changed P to O on that hand. Both the selected primary and selected staging cases reported `7418/7418`. With staging selected, recovery copied the altered bytes into primary. With primary selected, clean staging was ignored. Two consecutive starts preserved the altered output in each case. The simulated change occurs after write verification. The writer still compares all bytes during a save.

A payload integrity check needs a trusted reference independent of the selected bytes. The other copy can legitimately contain an older or incomplete image. Do not select it solely because it differs. The stock layout CRC and strict field checks cannot provide that reference.

### Independent integrity records

The [host experiment](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/neuron-inspect/src/recovery/replay/integrity.rs) uses the inspector's existing SHA256 implementation and two separate 32 byte references in disposable RAM. The first reference comes from a trusted initial profile. Subsequent references come from the intended image before interruption. The marker still selects a copy. The experiment requires a match for that copy and does not fall back to the inactive image. A digest can detect accidental damage against a trusted reference. It cannot establish authenticity or freshness.

Three successive brightness saves exercised 426 transaction boundaries and 14,709 interruption points during repair. Erasing the inactive reference and programming its eight words left the selected reference intact. The test models independent erasure and checks the selected data at every step. It neither measures actual erase timing nor proves that storage is available.

Erasing a marker and its staged reference together can leave an intact staged marker with a missing reference. The simulated check stops even when both images match. Keeping the references independent avoids that specific failure but costs storage and erase cycles. The experiment leaves both stock images unchanged. No addresses, new device dependencies or on-device integrity scheme were introduced.

For the two test images every single bit change altered the digest across 131,072 trials. The selected record check rejected all 512 individual reference bit changes, 510 incomplete word patterns and both swapped references. The partial record test replaces arbitrary subsets of the eight digest words with erased bytes.

### Retirement with a missing staged reference

The experimental shortcut assumes retirement is already known to be in progress. It accepts a selected staged image when the two complete images are identical and the primary reference independently matches their digest. It leaves marker selection unchanged. The test retires the marker through the normal RAM session and checks the resulting primary bytes.

All 255 incomplete staged word patterns recovered under those conditions. For each pattern the test refused either direction of mismatched copies, identical stale copies, a partial marker and a missing primary reference. A damaged marker remains an error even if the images match. The stock firmware has no such records. This experiment does not establish physical erase order, freshness or a deployable layout.

### Losing the publication marker

With the old primary and a verified new staging image, losing the entire marker immediately after publication recreates the exact bytes present just before publication. Either digest still matches its own copy. Every one of the 65,534 intermediate marker patterns stops selection. Complete erasure selects the old profile, including when the staged image and its reference are also lost.

An experimental second independent word prevents silent selection after losing one of the two published words. The check requires both words to select the same verified content. Disagreement blocks startup with different copies, including a normal interruption between the two publication writes. Once both copies contain the verified replacement, either retirement order preserves the same content. A single bit changed in either word blocks both cases. Losing both words still permits rollback.

This is a comparison in disposable host memory. No second word was added to the journal. A second decision word alone trades rollback risk for an extra interruption that can prevent startup. Keep that tradeoff separate from verifying accidental payload damage and from determining what storage survives an actual update.

### Accepting either published word

A second comparison uses the first intact staged word to publish the verified new image. Both words must be valid. With both words published, either word can disappear while the staged data is still selected. An interrupted primary erase is safe in this case. With only the first word published, losing it before the second write can still roll back. Staging remains selected until both words retire, so erasure of both must be confirmed before reusing staging. A single bit error in either word still blocks selection.

Testing disagreement exposed a counterexample to the [retirement shortcut](#retirement-with-a-missing-staged-reference). If staged bytes revert to the old primary, two identical images can both be stale. The shortcut now rejects an intact conflicting digest unless its bits are consistent with partial erasure of the expected record. Complete erasure removes even that evidence. The experiment demonstrates that the shortcut still accepts a stale pair when the staged reference is gone. Neither decision rule uses the shortcut. Both require the selected reference itself to verify. The current RAM journal remains unchanged and lacks these experimental references.

### Cached restore retries

The pinned [Device.command](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/comms/Device.ts#L281-L334) catches request failures and stores setter arguments. [DeviceMap](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/comms/deviceMap/DeviceMap.ts#L3-L8) compares strings exactly. An identical setter can return the cached arguments without reaching USB. [Closing](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/comms/Device.ts#L183-L198) normally replaces the map. [Restore](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/backup/Backup.ts#L422-L445) awaits the commands and finishes with an uncached lighting mode setter. It does not validate saved bytes. [Backup Settings](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/renderer/modules/Settings/BackupSettings.tsx#L66-L87) shows success even if restore resolves to false. The [firmware update flow](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/renderer/modules/Firmware/FirmwareUpdateProcess.tsx#L617-L630) checks the Boolean.

The inspector simulates one undelivered setter at a time with an initially empty cache, other replies delivered normally and an identical retry on the same open connection. It assumes no intervening cache invalidation or shifted callbacks. Only the final mode setter is sent again among the modelled writes. The checker queries the parser directly and separately compares saved bytes. A fresh full replay repaired every case.

| Starting settings | Restore | Lost setter cases | Live mismatches | Saved mismatches |
| --- | --- | ---: | ---: | ---: |
| Factory | Public template | 30 | 17 | 17 |
| Factory | Private export | 35 | 25 | 25 |
| Private export | Public template | 30 | 16 | 16 |
| Private export | Same export | 35 | 0 | 0 |

The USB simulation independently reproduced 17 public mismatches. Preselecting custom layers reduced the count to 16. The difference was command 3, `keymap.onlyCustom 1`. In the separate suffix tests, saving the first two commands and acknowledging through commands 3 to 19 produced 17 additional outcomes with matching CRC, keymap and macro table but End on the right thumb. Direct `keymap.onlyCustom` readback caught every one. Check the active layout as well as the tables and use a fresh cache for a complete retry.

## Comparing independent exports

Use two existing numeric Bazecor exports when checking for [plausible values from another reply](bazecor-focus.md#overlapping-replies). Run from the repository root with the cached Nix environment.

```sh
CARGO_NET_OFFLINE=true cargo check-recovery --compare-exports first.json second.json
```

The checker opens only the supplied files. It validates each export separately through live Focus readback, a simulated RAM save, cold readback and two modelled stock starts. It compares supported numeric settings by command name, accepts equivalent legacy table encodings and distinguishes timing encodings that truncate on stock. An omitted field present in the other export counts as a difference. Ordinary ordering differences are harmless unless applying the commands changes readback. Invalid input or a mismatch returns a nonzero status. Diagnostics list affected supported commands without printing values.

Pairing, metadata and device identity are excluded. Two exports from the same cache may contain the same wrong value. The 35 setting private self comparison checks the command only. Use independent captures for corroboration. This comparison cannot prove physical persistence. Use [offline replay](#offline-export-replay) for the interruption matrix.

Matching exports can still contain values changed by stock startup. The comparison accepts the three split mouse delays at 65,534 and the split Qukey hold timeout at 60,000. It rejects the next higher value for each on the first modelled stock start. Fade 254 survives both starts and 255 is repaired. The comparison also warns when either export uses a single integer above 255 for a timing that the release parses as bytes. The stock startup comparison starts with the intended Rust saved bytes. It does not send the original setter text to a stock device.

### Malformed table restores in QEMU

The [restore guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/malformed.rs) runs the Wireless Neuron 2.6.0 FocusSerial dispatcher at `0x48614` and the Rust streaming parser against the same populated synthetic profile. It sends `led.brightness 17` before each trial. Both [connection runs](../../tools/xtask/src/connection.rs) require the same results. Run `cargo xtask connection` and `cargo xtask connection --template` from the offline development shell.

| Input | Release result | Rust result |
| --- | --- | --- |
| Space then newline | Reads the table | Same |
| Single 63 for macro, keymap or Superkey | Replaces the first value. Superkey conversion can also rewrite bound keymap positions | Same |
| Single 63 for combos | Clamps the count to 32 and clears the records | Same |
| Single 63 for palette or colour map | Continues reading. The first component is 63 or the first colour index is 15 | Preserves the table |
| 999 for macros, palette or colour map | Stores 231, 231 or 7 in the first field | Preserves the table |
| `3 bad 7` | Skips text and reads 3 and 7. Palette still needs two components | Preserves the table |
| `bad`, `undefined`, `null` or `[object Object]` | Searches beyond the newline for a number | Preserves the table |
| `3 7 8 9` | Accepts the short edit | Same |

The 148 trials comprise 11 inputs per table with two delivery schedules, eight extra probes with mode 5, six lighting trials with no more input and two malformed fade edits. Of 75 trials with a queued mode command, the release consumed that line as part of the preceding edit 42 times. Mode stayed at 3 in those cases. All eight mode 5 probes stored the 5 in the preceding table. Rust handled all 75 mode requests separately. This tests what happens **if** the next line is available. The [Bazecor mock](bazecor-focus.md#what-bazecor-checks-before-restore) does not establish that timing on USB.

The guest advances the stream clock by 1,001 ms per empty read yield with a 1,000 ms timeout. In the bounded comparisons it supplies a further newline at the final selected timeout if the release is still waiting. This limits the trial to four missing values at most. No reply had been emitted at those yields. These cases do not establish when the handler would return on a silent connection.

For the six separate silent lighting trials there is **no extra newline**. With `bad`, a lone 7 or all but the last field supplied, the release filled all remaining fields with zeros before replying. A lone 7 required 63 simulated timeouts for the palette and 1,779 for the colour map. Rust rejected all six edits. The silent fade trial stored zero on the release and preserved the old Rust value. These counts measure parser behaviour with mocked time, not physical latency.

The guest compares the first framed replies and input consumption. It checks the release buffer against an explicit numeric interpretation of each input, then runs the release save routine with RAM backed erase and write callbacks. It checks all 8,192 bytes, live readback and readback after reloading the saved settings. The Rust model separately saves the original input and compares live and restored replies. The earlier brightness edit survived every trial. **54 saved images matched and 94 differed** despite matching first replies. The counts describe deliberately selected cases. They are not estimates of failure rates.

Keep the Rust line boundary and numeric validation. An acknowledgement alone cannot establish a successful restore. Validate full exports before sending any command and compare independent readbacks. The device firmware still has volatile settings.

### A following request at the client timeout

The [Bazecor timeout](bazecor-focus.md#serial-callbacks-after-a-timeout) is 5,000 ms. In 42 additional [QEMU trials](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/malformed.rs), the guest initially exposes just the malformed line. It makes a complete mode request available during a release stream yield at 4,999, 5,000 or 5,001 simulated milliseconds. No extra delimiter is supplied. The parser clock advances in steps of at most 1,000 ms until delivery. The EEPROM clock is controlled separately to isolate the resulting save.

* Each of the six tables receives `bad` followed by mode 0 or mode 5 at each delay.
* The two lighting tables also receive a lone 63 followed by mode 0 at each delay.

In **all 42 trials**, stock had emitted no reply when the second request arrived. The table handler consumed the mode line, emitted one acknowledgement and left mode at 3. After `bad`, mode 5 supplied the fifth numeric field at 4,999 ms and the sixth at 5,000 and 5,001 ms. Missing earlier fields became zeros. If the incoming number left an incomplete lighting group, the release continued through the rest of the table with zeros. Rust preserved the table, acknowledged both requests separately and applied the new mode. The resulting saved images differed in every trial.

This models the arrival of another command after a delay. It does not predict exactly when Bazecor will issue that command or measure wall time on a Neuron. A client timeout cannot establish that the stock parser is ready for another request.

### Readback while a setter is waiting

In eight more [QEMU trials](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/malformed.rs), the guest sends `bad` to each table and a lone 63 to each lighting table. It delivers `settings.crc` after 5,000 ms and `led.brightness` after 10,000 ms. Each request has a newline. The guest checks that all available input has been consumed and no reply has appeared at every empty read yield.

All 16 requests disappeared into the original stock setter. Neither request contains digits. The numeric reader skipped the command names and both line endings. The guest let lighting run to the table limit. It supplied a final newline at the twelfth timeout for the other four tables to bound those runs. That test delimiter is not a recovery procedure. The release produced just one setter acknowledgement. Rust returned the setter acknowledgement and answered both queries separately.

Once the stock handler returned, fresh queries matched Rust at `7418/7418` and brightness 17 in all eight cases. **All eight saved images still differed.** The guest verified the affected table after reload. This tests serial framing in the handler. Bazecor [callback alignment](bazecor-focus.md#serial-callbacks-after-a-timeout) is a separate risk. A successful CRC and an unrelated preference read cannot verify the table or confirm a complete restore.

### Numeric separators and export padding

The local Bazecor `9ec3931` experiment used the [restore and device methods](bazecor-focus.md#what-bazecor-checks-before-restore), including the serial request formatter, a cache miss and a mock port. Node stripped types from the pinned TypeScript. It checked 120 serial writes using full length synthetic tables. For each of six tables, ten characters or sequences appeared between the first two numbers or around the whole value. Bazecor preserved internal bytes, trimmed the edges with JavaScript `String.trim()` and appended a newline. An embedded LF therefore introduces another line. The inspector rejects embedded line endings.

The [QEMU comparisons](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/malformed.rs) used the 2.6.0 serial dispatcher, a queued mode 5, a complete save and cold readback. They tested the nine separators that kept each input on one line. All other fields used single spaces.

| Internal separator | Stock | Rust | Offline export check |
| --- | --- | --- | --- |
| One ASCII space | Accepted | Accepted | Accepted |
| Two spaces | Accepted | Accepted | Rejected |
| Tab, comma, semicolon, CR, U+00A0, U+FEFF or U+0085 | Accepted | Preserved the previous table | Rejected |

All 54 trials kept the following mode line separate. In 24 additional controls the guest sent four fields followed by an untrimmed space, tab, CR or U+0085 and a newline. Stock consumed the following mode 5 in every case. The bounded lighting trials supplied a final delimiter as in the [malformed restore checks](#malformed-table-restores-in-qemu). Rust accepted the space and CR suffixes and rejected the other two. Bazecor normally removes the first three suffixes. The [inspector](../../tools/neuron-inspect/src/recovery.rs) now strips U+FEFF and leaves U+0085 for rejection, matching JavaScript.

Bazecor counts nonempty space separated palette tokens **before** trimming. A legacy RGB value ending in a space then a tab counted as 49 tokens and went out as 48 unconverted numbers. A tab then a space counted as 48 and went out as 64 RGBW numbers. The two QEMU controls verified that both receivers accepted either length, leaving 16 previous components after the shorter write. [Offline validation](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/neuron-inspect/src/recovery/replay.rs) now rejects a legacy conversion that Bazecor would skip. These findings use synthetic values only.

### Asynchronous storage volume

The selected [two page volume](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/volume.rs) uses `embedded-storage-async` and the original 8,192 byte layout. It runs under `settings-replay` and tests with [disposable RAM](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/volume/ram.rs). All offsets are relative. The [five page journal](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/journal/volume.rs) remains a comparison model. Its staging and marker pages have no device addresses. Never use adjacent FDS pages for staging.

Mount requires exactly two 4,096 byte pages, four byte writes and a valid image. It rejects erased or damaged headers without formatting or resealing the media. After the quiet interval the [writer](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/writer.rs) freezes the image and skips unchanged saves. A changed save submits 34 requests.

1. Erase both pages in one request. Read back every erased byte.
2. Program bytes 4 through 8,191 in 32 requests, starting with 252 bytes then writing 256 bytes at a time. Check each write and reread the body and erased header before committing.
3. Program the four byte header and verify the full image again before allowing reset.

The USB turn polls the storage future and the caller schedules timer wakes. A timeout, cancellation or failed verification blocks further writes until the outstanding operation has stopped and the volume is mounted again. Once erasure starts there is no previous copy. An interrupted save may require an external backup. Do not rely on the stock layout CRC to detect damaged content or on stock startup to reject an incomplete image.

* [Host tests](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/volume/tests.rs) cancelled the storage future after each of 2,050 page or word changes. Strict mount rejected all 2,049 incomplete images. The last word allowed cold readback and an unchanged retry issued no writes. Damage before the header blocked its write. Damage caused by the header write blocked reset.
* [Embassy USB replay](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/profile/volume.rs) restored 43 commands and accepted another edit while programming with CDC replies blocked. It completed 68 requests across two saves and checked both sockets and cold replies.
* Both [connection runs](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/volume.rs) compared all 8,192 bytes with the release and matched 42 persistent cold replies. Channel hopping resets on boot.
* Run `cargo xtask journal --volume --stack` and repeat with `--n2`. Both [wired guests](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/settings_journal/volume.rs) withheld the CDC acknowledgement for 2,391 paired turns and read brightness 42 after remount. The runtime occupied 30,720 bytes including the parser, snapshot and readback buffer. The simulated media occupied 8,192 bytes separately. Both traces reached SP `0x20018888` with 30,584 bytes used and 23,644 spare. The earlier journal guest took 4,674 turns and left 2,844 bytes spare. These figures describe the replay guests. They do not measure physical flash latency or shipping RAM use.

Device acceptance requires the [installed layout and erase checks](../recovery.md#why-the-updater-is-still-blocked) and a backend compatible with radio and USB timing. Physical power cuts during an erase or program, write endurance, upgrade survival and rollback remain unverified. The normal firmware still uses volatile settings.

### Export verification through the volume

The [recovery checker](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/neuron-inspect/src/recovery/replay/volume.rs) replays the supplied numeric commands through the asynchronous RAM volume after validating the export. It waits through the simulated quiet interval, checks the complete two page image against the journal comparison model and mounts the bytes with a fresh runtime. It compares the cold replies, including the expected reset of channel hopping. A changed profile must complete 34 storage requests. An unchanged profile must issue none. The check also runs for the two inputs to `--compare-exports`.

The private export passed from factory defaults and over itself. The public wireless template passed from defaults and over the private profile. For comparison, the journal passed the separate 142 transaction boundaries and 4,903 second interruption checks with `--repeat-cuts`. Replaying the same private profile required no storage requests. No backup values, pairing material or device addresses are written to a volume file.

### Persistence acceptance

| Check | Status |
| --- | --- |
| Numeric restore, serial framing, release image and readback comparison | Passed offline for the documented inputs. Keep the intentional rejection of malformed lines. |
| Asynchronous two page saves, interruption detection and cold remount | Passed offline, including both wired ARM builds and the export checker |
| First save without erase | Passed on blank simulated pages. Existing different data blocks the save. |
| Installed bootloader, storage allocation and safe erase behaviour | USB CRC comparisons strongly support historical N2 at `0x77000`. The fourth wired trial found both pages blank at boot. Physical erase limits remain unverified. |
| Real device saves, recovery, update and rollback | Unverified. The opt-in NVMC backend has run in QEMU only. The installed diagnostic remains volatile. |

The [storage and recovery evidence](../recovery.md#evidence-still-needed-from-dygma) remains incomplete. Hardware acceptance requires a cold readback and rollback test and evidence that saves preserve settings and bonds.

### Read only settings page diagnostic

The optional `settings-diagnostics` feature takes a single [snapshot](../../firmware/dygma/defy/neuron-wireless/src/nvmc/settings_pages.rs) at startup before SPI setup and before handing the flash peripheral to the optional N2 reboot path. The scanner only requires `ReadNorFlash`. It checks for 512 KiB, reads the MBR word at `0xff8` and requires UICR NRFFW[0] to agree or be erased. An erased MBR alone is insufficient even if UICR looks plausible.

| MBR loader | First settings page | Second settings page |
| --- | --- | --- |
| `0x75000` | `0x73000` | `0x74000` |
| `0x77000` | `0x75000` | `0x76000` |

Each page gets 32 reads of 128 bytes. Every byte must be `0xff` for a blank result. A read failure discards both results. An unsupported or conflicting pointer skips the pages entirely. No check establishes ownership or validates the contents of an occupied page.

The Focus query `hardware.settingsPages` returns format 1, loader address and both states in ascending address order, for example `1 0x77000 blank occupied`. The other replies are `1 unknown` and `1 failed`. There is no address argument, raw read or write operation. USB queries reuse the boot snapshot. Any future writer must recheck immediately before programming.

Run `cargo xtask alarm` offline. Cases 34 through 41 use the Embassy NVMC reader with simulated flash, remapped UICR, both sockets and emulated USB. They test both layouts, all four occupancy combinations, single bit changes, conflicting pointers, an erased MBR and an unsupported base. Each case queries twice with an invalid argument request between them. The separate host test `cargo test --locked -p dygma-neuron-wireless --lib --features settings-diagnostics settings_pages` checks the bounds and injects failures at every read on each layout.

The [flasher preview](../neuron-flash.md#settings-page-diagnostic) does not access hardware. The third wired trial predates the command. The [fourth wired trial](../physical-recovery.md#fourth-wired-rust-trial) reported both pages blank after the upgrade.

### First save to blank stock pages

The [first save](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/volume/provision.rs) requires exclusive access to two 4096 byte pages. Validate the intended image and read both pages before programming. An exact match needs no writes. Any other nonblank content, including a previous interrupted save, stops the operation. Never assume that bootloader entry cleared the pages.

On blank media, skip erased words, write the body in four byte words, verify it with the header still blank, write the header once and compare all 8192 bytes. This path never erases. The storage driver must yield between writes. The async interface alone cannot guarantee that.

The private backup from the third wired trial passed `cargo check-recovery --replay <backup.json>`. The host model placed the pages at `0x75000..0x77000` for the historical N2 layout. The save programmed 748 words including the header. Neighbouring bytes were unchanged and a repeat wrote nothing. Cold readback covered all 43 entries. The 42 persistent settings matched and `wireless.rf.channelHop` reset to zero as expected.

* Strict restore rejected all 747 incomplete body snapshots. After resealing those snapshots, the stock startup model returned a different image at 745 cuts.
* With the rest of the header correct, the model left subsets of the intended flag bits unprogrammed. Strict restore accepted 11 incorrect flag values. This is a simulated failure mode. It gives no probability for real hardware.
* Checking SHA256 over both pages against a reference calculated from the intended image rejected every alternative. The reference must survive independently of the pages. Calculating it from the pages at boot would defeat the check.

The reference covers one fixed profile. It detects a mismatch but cannot recover lost data or accept later edits automatically. Keep the external backup. On mismatch boot with usable defaults and report the failure without modifying the pages. Stock firmware does not perform this extra check.

Run `cargo xtask connection` with and without `--template` to compare the saved bytes and cold reads with stock 2.6.0 in QEMU. Run `cargo xtask journal --volume` with and without `--n2` for the wired ARM replay. These use simulated storage and public fixtures. The private backup stays on the host.

### First save with Embassy NVMC

Superseded on 20 December 2026 by the [settings store](../settings-store.md). The pinned first save below describes the earlier persistence build that is installed on the unit.

The [board adapter](../../firmware/dygma/defy/neuron-wireless/src/nvmc/store.rs) is opt-in through `first-save`. It borrows NVMC exclusively from the recognised N2 backend. Startup requires the upper layout, historical loader checks, acceptable boot request page and an independent 32 byte SHA256 reference compiled into the application. A missing reference disables the feature. Only the fingerprint goes into the firmware. Keep personalised builds private. The fingerprint checks integrity and provides no host authentication.

The Focus query `settings.save` returns `ready` on two blank pages. Only the exact command `settings.save confirm` from that state starts a save. The initial `pending` reply acknowledges the request. The CDC receiver then waits for the save before handling the next query. SPI, HID and USB control can run between steps. The task yields between encoder batches, hash blocks, reads of at most 64 bytes and each programmed word. The underlying Embassy driver waits synchronously for each NVMC operation. Flash stalls and physical power loss timing remain unmeasured.

The firmware requires the live image to match the independent reference and scans both pages again. Each aligned word must still be erased, inside `0x75000..0x77000`, with power ready and no observed removal, power warning, USB reset or running watchdog. The adapter refuses erase. After the body and header checks, `verified` means the saved snapshot passed full readback. Later edits stay in RAM. There is no implicit save or automatic retry.

On a new boot, only an exact digest match and strict decode can produce `loaded`. Other outcomes include `disabled`, `occupied`, `mismatch` and `failed`. Keep the backup and investigate before any further write. Interrupted or different pages are left alone. A different firmware fingerprint will prevent automatic loading. Updating occupied pages still requires a recovery strategy.

Offline checks use the following commands. Set `DYGMA_BACKUP` to the private full export. The preview performs no USB access.

```sh
env -u DYGMA_BACKUP cargo xtask alarm --first-save
DYGMA_BACKUP="$DYGMA_BACKUP" cargo xtask alarm --first-save
cargo flash-neuron --first-save "$DYGMA_BACKUP"
```

The [QEMU guest](../../qemu/alarm/save.rs) uses the historical N2 bytes, simulated flash, remapped registers and the Embassy NVMC implementation. The harness uses a temporary private directory under `/dev/shm` for the input, expected pages and replies. A separate guest starts with the exact image compared in the save test and checks all 43 cold replies. This models a restart. It cannot demonstrate electrical retention.

The synthetic and private profiles each passed 14 cases. With the private backup the save programmed 748 words in 1,323 executor turns with paired SPI traffic. No turn added more than one programmed word. No adjacent guard changed. The simulated USB reset and regulator loss cases stopped after 16 words. Corruption before header publication left it erased. Corruption after publication failed final verification. Further cases covered wrong profiles, unexpected layouts, changed loader code, occupied pages and an altered header at boot.

Stack watermarks below guest case entry were 8,232 bytes during the private save and 27,200 during cold loading. The separate internal RC release build with [key confirmation](../n2-reboot.md#key-confirmation-in-qemu) ends at `0x489b8` and leaves 44,808 bytes above static RAM. The guest watermarks exclude the surrounding startup stack and do not prove a hardware margin.

For an offline personalised build use a new private pin path. The guarded installer does not accept this application.

```sh
umask 077
mkdir -p target/first-save-rc
export DEFY_SETTINGS_PIN="$PWD/target/first-save-rc/profile.pin"
cargo run --offline --locked -p neuron-inspect --features recovery --example settings-pin -- "$DYGMA_BACKUP" "$DEFY_SETTINGS_PIN"
cargo xtask trial --historical --candidate --rc-trial --n2-reboot --spi-diagnostics --settings-diagnostics --first-save --review-sha256 "$REVIEW_SHA256"
cargo inspect-neuron --elf target/first-save-rc/candidate.elf
```

### Stock pages versus the journal

The asynchronous writer uses the original two page format. The journal already stores exactly that format in its primary copy. It needs three additional isolated pages for recovery. Neither [candidate layout](../recovery.md#why-the-updater-is-still-blocked) establishes that those pages are available across an update.

Before substituting the RAM storage services, [the QEMU guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/eeprom.rs) calls the 2.6.0 address routine at `0x3f446` with two synthetic MBR words at `0xff8`. It restores the original guest word afterwards.

| Simulated bootloader base | Release EEPROM range, end excluded |
| --- | --- |
| `0x75000` | `0x73000..0x75000` |
| `0x77000` | `0x75000..0x77000` |

Both ranges lie beyond the vendor sized erase ending at `0x72000`. The lower layout still exposes two adjacent FDS pages to that erase. This test identifies neither the installed bootloader nor its actual erase policy.

Run `cargo xtask connection` and `cargo xtask connection --template` offline. The [comparison](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/connection-guest/src/tables/in_place.rs) uses the same 43 commands in reverse order on the same starting image. A sentinel in the final word makes loss of the unused tail observable. The release Focus handlers and timed saver run with mocked storage. Both Rust paths match all 8,192 saved bytes and 42 persistent cold replies. Channel hopping is volatile.

The template guest originally overwrote the mock serial callback at `0x2003f20c` with `0x00ff00ff`. The comparison keeps several complete images on the guest stack. Moving the initial stack pointer to `0x200c0000` in the QEMU linker script separates those frames from mock storage. The harness checks the serial object and callback before dispatch. This does not change device RAM allocation.

| Save path | Reserved pages | Storage requests | Page erases | Words programmed |
| --- | ---: | ---: | ---: | ---: |
| Release 2.6.0 | 2 | 2 | 2 | 2,048 |
| Rust direct writer | 2 | 34 | 2 | 2,048 |
| Rust journal | 5 | 70 | 5 | 4,097 |

The release requests one erase and one contiguous write. We model ascending page and word order inside those requests. Rust supplies the actual chunk order, with the header word last. Request counts describe batching. They do not measure flash latency or endurance.

* Both direct paths expose 2,049 incomplete images at page and word boundaries. Strict Rust restore accepted 334 in the ascending model. All 6,856 allocated bytes were already correct in each of those cases. Only the unused tail was incomplete. Writing the header last rejected all 2,049 partial images in this fixture. Neither direct path can restore the previous copy after erasure.
* The Rust model of stock header initialisation and plugin startup returned a buffer for 2,047 partial images per path. Only 334 ascending images and zero header last images matched the target across the allocated region after startup. Initialising an erased header can conceal an interrupted save. The layout CRC does not cover the payload. These are model results, not 2,049 physical boots.
* Rust selected the complete old journal copy for the first 2,050 boundaries and the complete replacement for the remaining 2,052. A stock reader ignores the marker and sees the same 2,049 partial primary images during repair as with the direct writer. Finish repair before rollback.

Keep both writers in RAM until the installed boundaries and recovery path are verified. Interruptions inside an erase or word program remain untested.

### SPI rearming during two page saves

Run `cargo xtask journal --volume --trace` and repeat with `--n2`. The [timing guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/settings_journal/timing.rs) uses the asynchronous volume above. The [trace reader](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/neuron-inspect/examples/trace/settings.rs) counts ARM guest instructions from the common injection marker to each socket entering its next exchange. It requires both interrupt entries and both rearm markers on every turn. USB runs before socket service. The two completions are pended together in a fixed order. This measures software scheduling under contention. It does not simulate EasyDMA timing, physical flash stalls or the available margin before a real half starts its next transfer.

Both runs send `led.brightness 42` and hold the CDC acknowledgement and HID write pending. Both halves send a key press on turn 2 and release on turn 6 of each 64 turn group, with status polls otherwise. The first eight turns establish the blocked writes. The storage clock then stays at 1,001 ms for the save and 1,000 ms for the control. The control accepts the same edit but never crosses the save threshold. The socket clock advances identically in both runs. Each run covers 2,390 paired arrivals including setup. Every measured turn retries both blocked writes. After unblocking, the five byte acknowledgement and 152 keyboard reports drain with no keys held. A fresh mount reads brightness 42 after 34 requests. The control submits none.

The table lists socket one and socket two in guest instructions. Each phase starts on the turn after submission of its first request and includes verification through submission of the next phase. Preparation includes the erase submission. The largest increase compares each turn with the same control turn before taking the maximum. Both builds and both sockets gave the same increases.

| Phase | Turns | Standard peak | N2 peak | Largest increase |
| --- | ---: | ---: | ---: | ---: |
| Control | 9 to 2,390 | 1,194 / 1,949 | 1,202 / 1,957 | |
| Prepare | 9 to 81 | 1,902 / 2,577 | 1,910 / 2,585 | 788 |
| Erase and check | 82 to 148 | 4,140 / 4,575 | 4,148 / 4,583 | 3,266 |
| Body and check | 149 to 2,291 | 3,438 / 3,873 | 3,446 / 3,881 | 2,564 |
| Header and final checks | 2,292 to 2,390 | 3,418 / 4,173 | 3,426 / 4,181 | 2,506 |

Across the 2,382 measured turns the standard median was 890 / 1,325 and the 95th percentile was 3,058 / 3,493. The N2 median was 898 / 1,333 and the 95th percentile was 3,066 / 3,501.

The N2 instruction profile on turn 82 counted 3,094 instructions in `__aeabi_memset` for the simulated page fill. Socket two took 4,583 instructions against 1,317 on the same control turn. That peak depends on how the RAM driver emulates an erase. Body turn 2,259 spent 1,902 instructions in `memcmp` and 347 in `equal_blocks`. Header turn 2,358 spent 1,809 in `memcmp` and 368 in `equal_blocks`. These are the largest increases in their respective phases. To reproduce the profiles, pass the same QEMU instruction stream to `focus-trace --profile 1 82`, substituting the desired turn. Case 2 is the control.

These are the byte comparison results. The [readback comparison](#block-and-byte-readback-verification) below records the selected implementation.

### Block and byte readback verification

Run `cargo xtask journal --volume --compare` and repeat with `--n2`. The script builds the original slice equality path with `DEFY_VOLUME_BYTES=1`, then the selected [volume](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/volume.rs) without that override. Both run the [same paired traffic](#spi-rearming-during-two-page-saves) with CDC and HID blocked throughout each save. The analyser requires identical request boundaries, equal turn counts and matching instruction counts on both sockets for every control turn. It excludes the first eight setup turns.

The selected path uses the writer's 16 byte comparison for the 252 and 256 byte readbacks, including the erased image and full checks before and after header publication. It compares the remaining 12 bytes of the first body write directly. Passing the four byte header through the block routine in the first standard run added up to 29 instructions on a matched turn. Comparing that word directly limited the largest increase to two instructions. Both implementations retain the same 34 requests and all verification reads.

| Standard build, socket one / socket two | Byte equality | Selected readback |
| --- | ---: | ---: |
| Overall 95th percentile | 3,058 / 3,493 | 1,647 / 2,082 |
| Erase phase 95th percentile | 3,077 / 3,512 | 1,647 / 2,341 |
| Body peak | 3,438 / 3,873 | 2,651 / 3,406 |
| Header and final checks peak | 3,418 / 4,173 | 1,988 / 2,743 |
| Overall peak during simulated erase | 4,140 / 4,575 | 4,140 / 4,575 |

N2 added eight guest instructions to each table entry. For each build and socket, 129 turns improved, 2,152 were unchanged and 101 took up to two additional instructions. The sum of the 2,382 rearming delays fell by 182,900 instructions per socket. Both sockets share the same injection point, so these sums overlap. The simulated page fill still determines the maximum. Physical flash timing remains unknown.

Both stack traces retained 23,644 bytes of spare stack with the selected path. Both paths drained 152 queued keyboard reports and the CDC acknowledgement, ended with no held keys and returned brightness 42 on cold mount. [Host tests](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/volume/tests.rs) flipped each byte in the three readback sizes at an unaligned buffer offset and rejected unequal lengths. They injected erase, body and header corruption and checked all 2,050 interruption points. Run `cargo test --locked -p defy-core --features settings-replay image::volume::` with and without `DEFY_VOLUME_BYTES=1`.

### Staggered SPI arrivals during readback

Run `cargo xtask journal --volume --stagger` and repeat with `--n2`. The [guest](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/settings_journal/stagger.rs) wraps the disposable RAM driver using the existing workspace dependency `embedded-storage-async` as a development dependency. The normal firmware, storage algorithm and socket scheduling are unchanged.

Each build runs five complete saves with identical traffic. On the paired run both sockets signal completion before USB processing. On the other runs one signals before USB and the second either signals as the asynchronous read returns, immediately before verification, or when the storage poll returns. Both orders run at both points. Other turns keep paired arrivals. The [trace analyser](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/neuron-inspect/examples/trace/volume.rs) checks both interrupt entries, separate rearm markers, the 34 submission turns and matching read completion turns. Each delay starts at that socket's injection marker. The first socket to rearm remains socket one even when socket two arrives first.

Each schedule covers 2,390 turns with 129 read completions during the blocked save. These comprise 32 erased chunks, 32 body writes, 32 checks before the header, one header write and 32 final checks. All five runs per build drained the CDC acknowledgement and 152 queued keyboard reports with no stuck key. A fresh mount returned brightness 42 each time.

The table gives peak guest instructions from arrival to rearm across those 129 turns, in socket one / socket two order. The paired control uses the same instrumentation as the staggered runs. The earlier whole save peaks also include the simulated erase, which is outside this measurement.

| First arrival | Second arrival | Standard | N2 |
| --- | --- | ---: | ---: |
| Both together | | 2,076 / 2,810 | 2,084 / 2,818 |
| Socket one | Socket two before comparison | 2,091 / 2,520 | 2,099 / 2,526 |
| Socket two | Socket one before comparison | 1,798 / 2,825 | 1,804 / 2,833 |
| Socket one | Socket two after storage poll | 2,091 / 1,674 | 2,099 / 1,680 |
| Socket two | Socket one after storage poll | 913 / 2,825 | 919 / 2,833 |

The early socket took 15 extra instructions on every matched read in both builds. That includes the extra injection marker and scheduling branches. The later socket starts its wait further into the same work. A shorter wait for it does not demonstrate faster service of the earlier arrival. The largest delay occurred on turn 2,310 during the full check before committing the header, coinciding with both halves reporting releases. The largest early socket one delay occurred on turn 2,259 at the last body write readback.

The N2 function profile for turn 2,310 counted 985 instructions in `memcpy` and 370 in `equal_blocks` for both the paired and socket two first schedules. The totals were 2,818 and 2,833 respectively. These counters cover the entire interval through the second rearm, including socket work. They do not isolate the RAM driver copy. Turn 2,259 in the paired run spent 719 instructions in `equal_blocks` as the writer progressed from programming into checking the body. To reproduce these counts use `focus-trace --profile 1 2310`, `--profile 3 2310` and `--profile 1 2259` on the same staggered QEMU trace.

These results measure the two software boundaries around the comparison. They do not establish physical nRF interrupt latency, flash behaviour or the available time before a stock half's next transfer.
