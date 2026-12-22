# Historical Defy Wireless N2 bootloader

**Keep recovery testing offline.** Two public Dygmalab images contain identical bootloader bytes. This build can program flash before a host sends anything. The Rust uploader now models its USB replies. The [live CRC comparisons](physical-recovery.md#live-crc-identification) strongly support this code at `0x77000`. Failed application recovery remains unverified.

## Provenance

The 18 December 2026 search covered 66 distinct HEX blobs across 72 commits of Firmware-release, including 45 Defy blobs. Only these two contained this loader. The 13 Defy Wireless Neuron application assets checked across GitHub releases started at `0x27000` and ended at or below `0x52758`. A separate search of Neuron, Arduino and related public histories and pull requests found no matching N2 source or confirmed `0x75000` build.

| Vendor file | SHA256 of original HEX |
| --- | --- |
| [Standalone N2](https://github.com/Dygmalab/Firmware-release/blob/5c1481774b8b17c68daf6d7106c6aa80e4e7adca/Defy/n2_bootloader_1.0.0.hex) | `3eb6cf6880cd8160e866e967ed353df3675c10d886a69776e726f263d11198a2` |
| [Historical combined S140 image](https://github.com/Dygmalab/Firmware-release/blob/85cb01b4fa9daf1e54d877273da059950e239e90/Defy/Bootloader_v0.0.11_s140.hex) | `aa8117e2818ca8f5bbcf2972287621440eea54e2bb0dbf9443981a25c2cd76f5` |

Both contain 28,500 bytes at `0x77000..0x7DF54` with SHA256 `a7deab65400df52c63804c6ce1b64ebf8c2da602fff8049ab2fbbe3342930496`. Addresses exclude the upper bound. Initial MSP is `0x20020000` and the Thumb reset vector is `0x7CA8D`. UICR words at `0x10001014` and `0x10001018` specify `0x77000` and `0x7E000`. The combined image adds `0..0xB00`, `0x1000..0x26634` and `0x27000..0x524A4`. Neither file supplies the MBR words at `0xFF8` and `0xFFC`. A hole in HEX says nothing about installed bytes.

The [April 2024 map](https://github.com/Dygmalab/NeuronWireless/blob/25e7a0a0a9827bf91f3e00d769396c51855b2e7a/libraries/EEPROM/EEPROM.cpp#L58-L92) matches the last byte at `0x7DF53`. The [August 2024 N2 fix](https://github.com/Dygmalab/NeuronWirelessLibs/commit/93fc02a81200489063f5d7311ac461f6e6e148bd) moved the documented base to `0x75000`. Keep both [storage layouts](memory.md) under consideration. Do not use either file as a rollback image or supply its words as installed device measurements.

## Search for the lower base

The expanded 18 December search checked 182 distinct HEX blobs from [Bazecor](https://github.com/Dygmalab/Bazecor/tree/d1760feba50b827e5d3eb7c988b3a5ad037f7f66), [Firmware-release](https://github.com/Dygmalab/Firmware-release/tree/5c1481774b8b17c68daf6d7106c6aa80e4e7adca) and [Firmware-releases](https://github.com/Dygmalab/Firmware-releases/tree/20a28822d75fa76ba8acab54659fc95a4c7d0bdf), plus six release downloads including [Wireless_neuron_final.hex](https://github.com/Dygmalab/NeuronWireless/releases/tag/v1.2.7-beta). This includes the earlier release history. Rust ihex decoded all 188 inputs. Only the two images above contained bytes in `0x75000..0x7E000`. The separate RF loader points to `0x39000`. The local range report is ignored at `official/boot-audit/later/ranges`.

A second scan checked 24,699 local Git blob occurrences of at least 16 bytes across 22 bare repositories under `official/boot-audit/{neuron,later}`. It looked for an aligned initial stack in nRF52833 RAM followed by an odd reset pointer in the candidate range, in binary and contiguous hexadecimal text. All 40 distinct text matches were already among the parsed HEX files. The only raw match was a Raise default binary with invalid following exception vectors. This heuristic can miss compressed, encoded or split data.

The [August correction](https://github.com/Dygmalab/NeuronWirelessLibs/blob/93fc02a81200489063f5d7311ac461f6e6e148bd/EEPROM/EEPROM.cpp#L71-L85) retains the old last byte `0x7DF53`. It belongs to page 125. Counting from page 117 gives nine occupied pages, although the comment says ten and labels the end as page 126. The [later removal of the explicit EEPROM erase](https://github.com/Dygmalab/Kaleidoscope-Dygma/commit/943e61c473cef32e7bb1ee2b7e1c9457a0f25720) still leaves a [conditional settings write](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/8bda8e51288b612edfb94eafa5183e10bb5b83b0/src/kaleidoscope/device/dygma/keyboardManager/universalModules/bootloader_util.cpp#L171-L229). Neither change identifies an installed build or establishes a release date for a second loader.

## Repeat offline

Use an ignored bare clone. Skip the clone command if it already exists.

```sh
audit=official/boot-audit
mkdir -p "$audit/releases"
git clone --bare https://github.com/Dygmalab/Firmware-release.git "$audit/firmware-history.git"
git -C "$audit/firmware-history.git" show 5c1481774b8b17c68daf6d7106c6aa80e4e7adca:Defy/n2_bootloader_1.0.0.hex > "$audit/releases/n2_bootloader_1.0.0.hex"
git -C "$audit/firmware-history.git" show 85cb01b4fa9daf1e54d877273da059950e239e90:Defy/Bootloader_v0.0.11_s140.hex > "$audit/releases/Bootloader_v0.0.11_s140.hex"
cargo inspect-neuron --bootloader "$audit/releases/n2_bootloader_1.0.0.hex"
cargo inspect-neuron --bootloader "$audit/releases/Bootloader_v0.0.11_s140.hex"
```

The [Rust inspector](../tools/neuron-inspect/src/bootloader.rs) checks sparse Intel HEX with ihex, pins the code digest and UICR pair and reports fixed examples of the reviewed arithmetic. Compare whole file hashes separately. Other ranges may differ. It never opens USB.

For LLVM disassembly use only the exact standalone file above. The segment record below separates the code from the UICR records. Verify the extracted hash before interpreting addresses.

```sh
mkdir -p target/boot
sed '/^:020000020000FC/,$d' "$audit/releases/n2_bootloader_1.0.0.hex" >target/boot/n2.hex
echo :00000001FF >>target/boot/n2.hex
(
  cd target/boot
  llvm-objcopy -I ihex -O binary n2.hex n2.bin
  sha256sum n2.bin
  llvm-objcopy -I binary -O elf32-littlearm -B arm --rename-section .data=.text,alloc,load,readonly,code,contents n2.bin n2.elf
  llvm-objdump --triple=thumbv7em-none-eabihf --adjust-vma=0x77000 -d --no-show-raw-insn n2.elf >n2.dis
)
```

## Startup and recovery

The following observations come from static Thumb disassembly. Addresses are flash addresses. Check literal pools against the binary at offset `address - 0x77000`.

| Address | Behaviour in this build |
| --- | --- |
| `0x7B584` | Main entry. Watchdog configuration at `0x7B5BE..0x7B602` includes CRV `0x10000` and reload channel selection. Reload paths include `0x7BB98`. See the [watchdog trace](startup.md#watchdog-trace-in-qemu) for configuration and reloads through Rust entry. |
| `0x7B6D8` | Reads a 16 byte record at `0x7F000`. Checks version 1, length 16 and CRC32 with the checksum word zeroed at offset 8 via `0x775C8`. Invalid data defaults to words `[1,16,0,0]` in RAM. |
| `0x7B70E..0x7B76C` | Can program erased MBR words at `0xFF8` and `0xFFC` with `0x77000` and `0x7E000` before button selection. |
| `0x7BDE8`, `0x7BE18`, `0x77634` | Active low P0.18 with pull up. Nominal 50 ms debounce at `0x7BD4A` and 100 ms initial window at `0x7C16C`. Tagged [common.h](https://github.com/Dygmalab/NeuronWireless_defy/blob/Defy_v2.6.0/src/common.h) distinguishes BTN_RESET from BTN_BOOT on P0.15. Physical mapping requires confirmation. |
| `0x7C116`, `0x7C190` | State 2 selects update on button states 3 or 4 or a nonzero request. Clearing the request can cause a record mismatch. The path at `0x7C19E..0x7C1CA` then erases and reprograms the final page. State 3 loops at `0x7C17E`. No automatic inactivity exit was identified. |
| `0x79E1E`, `0x7C1D2` | Start schedules state 4 with a nominal 100 ms delay, then state 5. Ordinary startup also reaches state 5. No application validation was apparent on this path. |
| `0x7C1EA..0x7C246` | Tears down USB, clears NVIC state and requests MBR command 6 for `0x1000`. Return code 7 selects a fallback store at `0x20000000`. Clears CONTROL and interrupt masks, loads MSP and branches through S140 vectors at `0x1000/0x1004`. The [later RF handoff](startup.md) remains a separate check. |

## USB and acknowledgements

The device descriptor at `0x7DD64`, referenced at `0x7AE12`, gives `35ef:0013` and bcdDevice `0100`. String index 3 resolves through `0x7DE08` and `0x7DDF0` to twelve ASCII zeroes at `0x7D841`. Treat that value as a placeholder. The [passive watcher](recovery.md#passive-usb-checks) can correlate the port only. A matching USB descriptor cannot identify the installed binary.

The CDC path at `0x7A19C..0x7A1E6` handles line coding and control line state. The parser table at `0x7D86C` and dispatcher at `0x7C006` expose erase, buffer preparation, write, CRC comparison and start (`E U W C S`). Callback `0x79C00` is installed at `0x7B81A`. The CRC branch at `0x79DEE` compares a supplied value. No general flash read, bootloader version or information request was found.

**Historical reply framing.** Success paths at `0x7C05E` and `0x7C08A` call `0x79EB4`. Failure at `0x7C0B0` calls `0x79ED4`. The helpers measure `ACK\r\n` and `ERR\r\n` at `0x7D7DC` and `0x7D7E2` via `0x7CB6C` and pass five bytes to the queue at `0x79B3A`. This includes start. The raw payload path at `0x7C0B6..0x7C0F4` has no separate acknowledgement.

The table at `0x7DCC8` connects the producer at `0x77716` to the transmit poll at `0x7AB70`. Queue advancement at `0x773D8` accounts for the full length. The path through `0x7996C` submits the contiguous pending bytes to `0x78F80`. Completion at `0x7A508` advances the queue and services any remainder. No truncation to A was found. [Timed start tests](#start-acknowledgement-in-qemu) confirm that shutdown can cancel a pending reply. Physical delivery remains unknown. The [Rust client](neuron-flash.md#serial-implementation-and-limits) now checks full replies.

## Identifying historical code by CRC32

Both pinned vendor images have CRC32 `080F9450` over the 28,500 bytes in `0x77000..0x7DF54`. The offline inspector calculates this only after checking the reviewed SHA256 and UICR pair. The range excludes absent HEX bytes, MBR parameters and the final request page. The two vendor packages have identical loader code, so this comparison cannot distinguish their release labels.

The [identity guest](../qemu/trial-guest/src/bin/startup/pages/wire/identity.rs) runs separately under `--historical`. It loads the original N2 binary before any startup instrumentation and supplies the command parser with RAM queues. The first request is a code comparison. It requires no prior erase, upload or start. The transmit callback installs a temporary return instruction only after the comparison and restores the original instructions after the reply. The guest compares memory from `0x4` to `0x80000` exclusive before and after every request. The separate trace checks both reply paths and rejects the known NVMC, erase, write and start entries.

All 23 comparisons passed. Five sessions replayed the same 112 bytes captured from the [Rust identification mode](neuron-flash.md#crc-identification) without resetting parser state between the four requests in each session. Three additional controls checked the original code, an incorrect checksum and the restored code. The historical loader acknowledged its own code and rejected an expected CRC differing by one bit. Separate four byte comparisons at the MBR bootloader word `0xFF8` distinguished synthetic values `0x75000`, `0x77000` and `0xFFFFFFFF`. A fourth value, `0x76000`, matched none. The full code comparison passed for all four pointer values. Changing only the erase span literal at `0x7B8E8` in guest memory caused the code comparison to fail while the upper pointer still matched. Restoring the original bytes restored the match.

A code match would support the presence of the historical bytes at that address. A pointer match would support a configured base. Neither alone establishes which binary executed. CRC32 is a checksum and cannot authenticate a build. An erased MBR word requires independent UICR evidence. A negative result cannot identify the undocumented lower loader. Do not treat missing replies, unsupported comparisons or unknown values as a vote for either layout.

**The physical unit remains unidentified.** This experiment starts at command processing and skips loader entry. Entry itself can write MBR words or erase the request page. Only the offline preview, simulated serial transport and QEMU replay were exercised. Flash authorisation requirements remain unchanged.

## Start acknowledgement in QEMU

**The historical loader can hand off with an incomplete start reply.** The [start guest](../qemu/trial-guest/src/bin/startup/pages/wire/start.rs) restores the timer and polling code after command replay. It feeds `S#` through the original queue pair and enters the main loop at `0x7BBA8`. The start handler at `0x79E1E` arms a 3,277 tick timer (about 100 ms at 32,768 Hz) before the reply is queued. Transmit polling runs before the next state check. At tick 3,276 the loader remained in state 4. At 3,277 it selected state 5. The next poll began USB shutdown. The interval between these polls depends on scheduling.

The guest uses RAM registers for RTC, POWER, NVIC and USBD. It inspects the actual endpoint 2 IN transfer descriptors at submission, supplies successful completion events through the CDC callback or withholds them, and records abort events. The queue initialiser at `0x787A8` uses the 128 byte rings configured at `0x7B832`. With an initially empty transmit ring, 124 starting offsets fit the complete reply in one transfer. Four split it after one to four bytes. A split describes the ring boundary, not a physical packet capture.

| Scripted completion schedule | Cases | Outcome before handoff |
| --- | ---: | --- |
| Complete after tick 3,276 poll | 128 | All five bytes completed |
| Complete after state 5 selection and before shutdown | 128 | All five bytes completed |
| Withhold completion | 128 | Pending transfer aborted |
| Clear DTR after parsing start | 128 | Five bytes stayed queued until cleanup |
| Complete only the first part of a wrapped reply | 4 | Remaining transfer aborted |
| Delay first transmit poll until expiry and withhold completion | 1 | Pending transfer aborted |

All 517 cases reached `0x7C1F2` after pullup removal and USBD disable. Pending IN transfers took the abort path at `0x795EC` with status 3. The guest stops at that handoff boundary and restores the instructions for the separate S140 startup rehearsal. These cases test event ordering. They give no probability of a lost reply and cannot measure physical USB or host buffering. The installed loader revision remains unknown.

## Captured USB descriptors in QEMU

Set `DYGMA_BACKUP` to the local Bazecor export and run `cargo xtask trial --historical` with the cached release and SDK. The [descriptor guest](../qemu/trial-guest/src/bin/startup/descriptors.rs) reads the device bytes at `0x7DD64`, copies initialised data and links the historical CDC class into the class list. It enters configuration handling at `0x7AE2C` with a synthetic request frame and returns before USBD submission. The original packet callback at `0x79F7C` and class generator at `0x77AB0` produce a nine byte probe and a full configuration in packets of 64 and 11 bytes.

All 18 device and 75 configuration bytes match the [physical capture](physical-recovery.md#observed-usb-cycle). Changing the CDC notification interval in guest RAM changed only byte 69, counting from zero. USB strings and physical bus timing are outside this comparison.

The guest repeats the comparison while varying the flash region size and driver limit in RAM. The upper limit comes from the historical span at `0x7B8E8`. The lower limit is a sensitivity test using the same code. We have no authenticated lower loader binary.

| Exclusive limit | Bytes matching capture | Unsized pages from `0x27000` | Last accepted page | FDS pages in vendor sized erase |
| --- | ---: | ---: | --- | ---: |
| Historical `0x77000` | 93 | 80 | `0x76000` | 0 |
| Simulated `0x75000` | 93 | 78 | `0x74000` | 2 |

FDS overlap assumes the [two candidate layouts](memory.md). The USB match establishes compatibility with the historical descriptors. It cannot select an erase limit, identify the installed code or authorise a flash.

## Erase model

The initialisation at `0x7B798` uses base `0x1000` and span `0x76000` from `0x7B8E8`. The unsized branch at `0x79C22` computes inclusive end `0x76FFF`. For ordinary nonzero lengths without overflow the sized branch at `0x79C3C` uses `start + length - 1`. Bounds checks at `0x78C38` precede masking both endpoints with `0xFFFFF000`, subtracting and adding one to the page difference. Batches of up to 15 pages pass through `0x788BC` to the NVMC page erase routine at `0x78650`. These are modelled ranges for the historical code only.

| Example | Erase span | Pages | Impact with historical layout |
| --- | --- | ---: | --- |
| Unsized from RF host | `0x27000..0x77000` | 80 | Includes all three FDS and both EEPROM pages |
| Sized vendor request | `0x27000..0x72000` | 75 | Stops before FDS |
| Stock application bytes alone | `0x2E000..0x53000` | 37 | Leaves RF host and storage outside the span |

The same sized vendor request overlaps two FDS pages under the lower layout. The model cannot establish actual protection, accepted image starts or safe rollback. Follow the [vendor evidence checklist](recovery.md#evidence-still-needed-from-dygma) before any device trial.

## Recovery selection in QEMU

The [button guest](../qemu/trial-guest/src/bin/startup/button.rs) enters the historical polling loop at `0x7BBCE` with synthetic initialised state. P0.18 and RTC1 use RAM registers. The guest skips hardware timer scheduling, supplies counter readings and stops each poll at `0x7C17E` or immediately before the final page erase at `0x7C1AE`. It executes the loader's GPIO sampling, debounce, timer calculations, record comparison and state selection. It uses the original CRC routine to seed valid records.

Nine cases each passed with intact reset pointers, an erased application reset pointer, and both RF and application reset pointers erased. The selection was independent of those vectors. With the button released and no request, state 2 switched to application state 5 at tick 3,277. With a fresh timer sample and a decision poll at tick 3,277, a press beginning at tick 1,639 reached update state 3. A press at tick 1,640 missed it. A short press cancelled. State 3 persisted across release and a later poll.

The debounce timer adds 1,638 ticks to the cached time before refreshing it. With the previous sample at zero and the first low sample at tick 1,640, another low sample at 1,641 already selected update. These are scripted polls, not physical button timing recommendations.

A valid matching record with no request skipped the final page erase on button entry. Clearing a pending request or comparing a default record with an erased page reached the erase decision. The [flash trace](#flash-during-entry-and-exit) follows the stores separately. Enumeration and power loss during programming remain outside this model.

## Flash during entry and exit

Run the [extended rehearsal](neuron-flash.md#offline-trial-rehearsal) with `--historical`. The [guest](../qemu/trial-guest/src/bin/startup/button/flash.rs) uses the pinned S140 7.2.0 MBR and historical N2 at `0x77000`. With ordinary MBR parameters, both pointer words populated and a valid idle request record, **button entry and subsequent normal boot required no flash changes**. That conclusion depends on the initial contents.

| Writer and instruction | Condition | Observed operation |
| --- | --- | --- |
| MBR `0x5B4` | Marked parameter record failed the tested checksum or final mirror comparison | Requested erase of the configured parameter page and reached the reset routine before N2 |
| N2 `0x7B726` | Word at `0xFF8` erased | Programmed `0x00077000` |
| N2 `0x7B758` | Word at `0xFFC` erased | Programmed `0x0007E000` |
| N2 `0x78662` | Update mode selected and the 16 byte comparison differed | Requested erase of all 4,096 bytes at `0x7F000` |
| N2 `0x786AE` | Following that erase | Programmed `1`, `16`, `0x4ECB3738`, `0` at `0x7F000`, `0x7F004`, `0x7F008`, `0x7F00C` in order |
| N2 handoff, MBR command 6 and S140 reset | Normal SVC or simulated return code 7 | No flash changes through the RF reset boundary |

### Parameter page before N2

The MBR starts at `0xA80`. With no marker it selects the bootloader via `0xFF8` or the UICR fallback. Twelve separate controls set byte 4 of the parameter page to `0xAA`. The MBR selected `0x7E000` via UICR when `0xFFC` was erased, or honoured an explicit `0x7E000` or synthetic `0x76000`. The guest captured the ERASEPAGE destination and stopped at the reset routine. It did not apply this parameter erase.

For each address a wrong checksum or a mismatch in the final mirrored word pair reached erase. A first pair mismatch stalled in the comparison loop with the pointers still apart. A marker with otherwise erased bytes reached the unsupported command loop at `0x4BC`. Both loops timed out in initial runs. The regression test intercepts the stalled branch and unsupported command entry so it can finish. Valid pending MBR update commands are outside these controls.

### N2 decisions and repeat boots

The guest crossed three initial values for each pointer, eleven request records and two button states. It repeated each case with the button released and the resulting flash contents. Of 396 passes, 264 ran from the MBR through N2 reset and record loading. The other 132 entered the historical record routine directly to check preservation of a conflicting `0x75000` word. These do not exercise a lower loader. N2 independently filled each erased pointer before testing the button and left populated values alone.

Valid requests 1 and 2 both selected update mode and cleared the request even with the button released. An erased page, wrong version, wrong length, damaged CRC or interrupted one, two or three word write selected normal boot without repair when released. Button entry rewrote those records. The three interrupted records represent prefixes of the idle record. A valid idle record and the invalid but byte identical RAM default `[1, 16, 0, 0]` both skipped the erase. N2 compares before recalculating the checksum. Tail sentinels survived skipped erases and disappeared on rewrites. All 198 repeat boots selected normal boot with no further writes.

### Exit and scope

A separate snapshot bracketed all 517 [start and USB teardown cases](#start-acknowledgement-in-qemu). Both handoff tests continued from `0x7C1F2` to the RF reset vector with unchanged flash. The forwarding stores at `0x20000000` and `0x20000004` target RAM. S140 wrote POWER and NVMC ICACHECNF at `0x4001E540` in the redirected peripheral model. Enabling the instruction cache does not program flash.

The guest redirects peripheral accesses, supplies synthetic configuration and button state, and resumes scripted polling after the record and pointer checks. It replaces N2 READY polling with an operation log and applies page erases in RAM. Original store instructions execute. Snapshots compare `0x4..0x80000` against expected contents at phase boundaries. The trace covers separate paths and skips intervening USB initialisation. It cannot establish hardware write completion, reset timing, installed contents or the safety of physical entry.

## Page and word requests in QEMU

The [page guest](../qemu/trial-guest/src/bin/startup/pages.rs) executes the historical command callback at `0x79C00` with prepared buffers and driver state. The original dispatch table at `0x7DE14` reaches the batch and word routines. The guest replaces NVMC entry points `0x78650` and `0x78680` with recorders, supplies completion callbacks and redirects watchdog reloads to RAM. USB transport, command parsing, flash physics and protection are outside the test.

At each limit eleven accepted cases matched every page address and batch count. A request for the final page succeeded. Extending it by one byte returned 1 with no batches or page calls. Raw and rounded lengths agreed for Rust and stock from both start addresses. Application only requests covered 23 and 37 pages respectively. Including RF added seven pages to each. The vendor sized request covered 75 pages at either limit. Synthetic aligned payloads exercised all 30 candidate and 44 stock blocks including both partial final blocks.

**A write can touch one more word than its payload.** The working queue has 132 usable bytes for 128 payload bytes. At `0x79D1E..0x79D30` the loader appends four minus the remainder modulo four, including four bytes when already aligned. It copies those bytes from the destination immediately after the payload. The guest compared every payload word and the additional word at the NVMC boundary. Each full internal chunk requested 33 words. Intermediate chunks overlap the next chunk by a word. The dry run assumes the following word is still erased. This replay cannot verify the electrical effects of repeated programming.

For this build the last exclusive programming address is `0x44D8C` for Rust and `0x5275C` for stock. Both fit within their own erase plans. The Rust flasher now rejects images ending exactly on a page boundary, including the [application limit](memory.md#bluetooth-and-settings-pages), because the historical trailing word would be outside the reviewed range. It never extends an erase automatically.
