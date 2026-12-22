# Wireless Neuron memory and erase limits

The [first wired trial](physical-recovery.md#first-wired-rust-trial) booted but failed to identify either half. The actual erase extent remains unmeasured. The release fits both candidate layouts. The updater can erase beyond the image. All ranges below exclude their end address. Flash pages are 4096 bytes.

## Build limits

The [tagged linker script](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/build/init/device/nRF52833_QIAA/flash.ld) and RF host README at `983721e` specify the following reservations. The [offline release check](defy-2.6.0.md#repeat-the-release-check) confirms only the bytes from `0x27000..0x52758`.

| Range | Use |
| --- | --- |
| `0x00000..0x01000` | Nordic master boot record (MBR) |
| `0x01000..0x27000` | S140 SoftDevice |
| `0x27000..0x2E000` | RF host, including 4912 bytes of `0xFF` from `0x2CCD0` |
| `0x2E000..0x52758` | Stock 2.6.0 application, final page ends at `0x53000` |
| `0x20000000..0x20005978` | Lower RAM reserved for the system |
| `0x20005978..0x20009400` | RF host RAM |
| `0x20009400..0x20020000` | Application RAM, 91 KiB including stack |

The RF vector pair is `0x20009400`, `0x287F5`. The stock application pair is `0x20020000`, `0x4C935`. The first word is the initial descending stack pointer. The second contains the Thumb bit. These values establish image locations only. Interrupt forwarding and startup state still need verification.

The [Rust linker](../firmware/dygma/defy/neuron-wireless/memory.x) allows 244 KiB for the application. Check load bytes including initialisers copied to RAM, runtime extents including zeroed data, and worst case stack use separately.

### Bluetooth and settings pages

The [shared addresses](../crates/dygma-device/src/defy/memory.rs) apply to our firmware with the verified N2 layout. The [CLI](../tools/neuron-inspect/src/elf.rs) and [Configurator loader](../crates/neuron-loader/src/lib.rs) check the padded image against the same ceiling. An image ending exactly on the ceiling fails because the final pad word would fall outside the range.

| Flash range | Use |
| --- | --- |
| `0x2E000..0x6B000` | Application, including the final loader padding |
| `0x6B000..0x6C000` | Guard page |
| `0x6C000..0x6E000` | Two alternating Bluetooth peer records |
| `0x6E000..0x6F000` | Active Bluetooth slot log |
| `0x6F000..0x75000` | Existing layout and settings slots |
| `0x75000..0x77000` | Stock EEPROM |

The old ceiling was `0x6E000`. Reserving 12 KiB for Bluetooth reduces the earlier allowance by three pages. The application installed on 21 December occupies 105,424 bytes. The new ceiling leaves 144,432 bytes above that payload, including any padding. The [QEMU rollback test](../qemu/trial-guest/src/bin/startup/pages/rollback.rs) now fills the guard, Bluetooth and settings pages before comparing installs and rollbacks. A vendor erase or older installer can still discard these records.

Stock FDS at `0x72000..0x75000` overlaps the second settings slot. The [Bluetooth store](connection.md#bluetooth-peer-storage) ignores stock bonds. The owner chose to pair again. No hardware migration or erase was performed.

## Storage follows the installed bootloader

The [tagged Makefile](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/build/Makefile) defines `SOFTDEVICE_PRESENT` and selects Nordic SDK `17.1.0_ddde560`. In its `components` tree, `libraries/util/app_util.h` and `softdevice/s140/headers/nrf52/nrf_mbr.h` resolve the bootloader base `B` from the word at `0xFF8`. If erased, they use `UICR.NRFFW[0]` at `0x10001014`. The MBR parameter page pointer uses `0xFFC` and `UICR.NRFFW[1]` in the same order.

* In libraries revision `10edd2a`, `EEPROM/EEPROM.cpp` computes the first address as `B - 0x2000` and the inclusive last address as `B - 1`.
* [The tagged SDK configuration](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/sdk_config.h) assigns Flash Data Storage (FDS) three pages of 1024 words each. In `libraries/fds/fds_internal_defs.h` and `libraries/fds/fds.c`, the two reserved pages skip the EEPROM area. FDS occupies the preceding three pages.
* If both bootloader words are erased, both calculations substitute the flash capacity from FICR. This fallback provides no evidence of the installed recovery layout.

| Basis for B | FDS | EEPROM |
| --- | --- | --- |
| N-2 overwrite fix, `0x75000` | `0x70000..0x73000` | `0x73000..0x75000` |
| Linker reserves nine final pages, `0x77000` | `0x72000..0x75000` | `0x75000..0x77000` |
| No configured address, `0x80000` fallback | `0x7B000..0x7E000` | `0x7E000..0x80000` |

The [22 July 2024 linker change](https://github.com/Dygmalab/NeuronWireless_defy/commit/79ad11df858e1ec74db47014076ee1bab29d6bbd) set the application end to `0x2E000 + 0x44000 = 0x72000`. On 23 August the [N-2 bootloader overwrite fix](https://github.com/Dygmalab/NeuronWirelessLibs/commit/93fc02a81200489063f5d7311ac461f6e6e148bd) changed the documented bootloader base from `0x77000` to `0x75000` and replaced the hardcoded EEPROM start at `0x75000` with a calculation relative to the bootloader. This fix is an ancestor of `10edd2a`. At the lower base the last two pages permitted by the tagged linker overlap FDS. The release omits all storage pages and both bootloader address sources, so it cannot identify the installed layout.

Two [historical N2 files](n2-bootloader.md) confirm the upper base existed. Their identical bootloader code and UICR words cannot resolve the installed layout. Keep the conservative limit.

### Settings and MBR parameter pages

In the [specified Nordic SDK](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/README.md#L8-L13), `components/libraries/bootloader/dfu/nrf_dfu_types.h` lines 104 to 131 define `BOOTLOADER_SETTINGS_ADDRESS` as `0x7F000` and `NRF_MBR_PARAMS_PAGE_ADDRESS` as `0x7E000` for `NRF52833_XXAA`. The [EEPROM comment](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/EEPROM/EEPROM.cpp#L77-L80) labels these pages in the opposite order. Reserve both. [Software entry](recovery.md#software-entry-can-erase-settings) uses the SDK settings constant. Verify the actual MBR pointer and bootloader implementation separately.

## Erase risk and trial requirements

For the [tagged flasher releases](installed-uploader.md#dygmalab-github-flasher) both flag values select unsized erase. The following applies only to main at `4966327`. [Dygma's standalone CLI](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/main.js#L31-L56) requires an explicit erase flag. In the [uploader](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/nRF-flasher.js#L184-L265), `true` supplies only a start address and leaves the upper limit to the bootloader. With `false` the length is `0x72000` minus the first image address. For the stock HEX this requests `0x4B000` bytes from `0x27000`, including `0x70000..0x72000` even though the image ends well before FDS. Changing just the image start to `0x2E000` leaves the same erase end.

Before any trial, complete [stage 3](../PLAN.md#3-establish-safe-startup-and-recovery).

1. Establish the actual address words, page geometry, bootloader version, protected regions and storage layout through authorised read access or matching manufacturing evidence. Stop if read protection blocks access. Never unlock or erase for a backup.
2. Confirm the installed updater's allowed starts, size units, rounding, implicit erases and settings writes. Record exact affected pages for both update and rollback. Prefer only application pages from `0x2E000` to the rounded image end. If the updater requires the RF prefix, verify it byte for byte and review the expanded range separately.
3. Preserve stock files and private settings backups. Account for bonds separately. Verify a physical recovery route independent of application USB and demonstrate restoration on spare hardware where possible. Keep dumps and identifiers outside Git.
4. Obtain explicit approval before disruptive access, bootloader entry or flashing. No device memory was read or modified for this analysis.

## Repeat the offline check

Run from the repository root with the two files described in the [release check](defy-2.6.0.md#repeat-the-release-check).

```sh
cargo neuron
elf=target/thumbv7em-none-eabihf/release/dygma-defy-neuron-wireless
release='official/Firmware-release/Defy/Wireless Neuron/2.6.0/Wireless_neuron.hex'
radio=official/NeuronWireless_defy/libraries/rf_host_device/rf_host_device/bin/rf_host_device.hex
cargo inspect-neuron --elf "$elf"
cargo inspect-neuron "$release" "$radio"
cargo inspect-neuron --verify "$release" "$radio" "$elf"
```

The ELF check reads the program headers and validates each load and runtime range, contiguous physical bytes, permissions, RAM initialisers, vectors, entry point and the specific [stack switch](startup.md#stack-handoff) emitted by the locked runtime. The stage 4 check requires CLOCK_POWER, TWISPI1, RTC1, SPI2 and USBD to have executable handlers unique across the vector table. Earlier USB builds lack these bindings. It cannot prove interrupt delivery or execution. Review any new runtime instruction sequence before changing these checks.

The combined check pins both input file hashes, extracts the stock application and reconstructs the package with the separate RF component and explicit padding. This reproduces the merge in libraries revision `10edd2a:tools/fw_package_builder.py` using Rust. It compares all 178,008 decoded bytes after an in-memory Intel HEX round trip. It then checks the Rust application with the same prefix. It produces no upload file. HEX start records, formatting and line endings are outside the decoded data comparison. This checks packaging only. The application bytes come from the pinned release.

### Observed build on 17 December 2026

The build with `set-sp` at firmware commit `51abb96` passed the stage 3 checks. The previous ELF failed the stack switch check.

| Measurement | Result |
| --- | --- |
| Rust load bytes | `0x2E000..0x3219C`, 16,796 bytes |
| Smallest application page span | `0x2E000..0x33000`, five pages |
| Static RAM | `0x20009400..0x2000A038`, 90,056 bytes remaining below initial SP |
| Initial SP and Reset | `0x20020000` and `0x2E101` |
| Application byte SHA256 | `1a7ca244c3253c7657b1bf1eb51251f98393ec787f3aa7d7a7fece318da3ac17` |
| Simulated combined byte SHA256 | `dcbd6d4a92e70c82b930a2ff98d7beb79c34ba69fd9bee2b84bfead9aa171bbe` |

These are image measurements. The actual erase operation may extend much further. In particular, review the [host erase requests](recovery.md#why-the-updater-is-still-blocked) before choosing a method.

### Stage 4 build on 17 December 2026

The [wired build](spis.md) at `47f7296` passed the expanded vector checks. SP and Reset are unchanged.

| Measurement | Result |
| --- | --- |
| Rust load bytes | `0x2E000..0x33AE8`, 23,272 bytes |
| Smallest application page span | `0x2E000..0x34000`, six pages |
| Static RAM | `0x20009400..0x2000A6C8`, 88,376 bytes remaining below initial SP |
| Application byte SHA256 | `2f9b141cbe41bd3a9dbd5cf794dbcf319f7873c0210f4255cc5bced024ff0276` |
| Simulated combined byte SHA256 | `bbb9628959926d0f2c828d1f4e93b173aa30b930ef7f67b501da345484a84753` |

### Stage 4 socket scheduling update

At `0bed547` the [linker](../firmware/dygma/defy/neuron-wireless/memory.x) includes the alignment padding before the eight byte aligned RAM initialisers. The inspector caught a four byte gap after the layout changed. It still requires contiguous flash loads. Both the stock comparison and the four offline upload rehearsals passed. The [timing replay](spis-timing.md) is a separate emulator example and must never be uploaded.

| Measurement | Result |
| --- | --- |
| Rust load bytes | `0x2E000..0x33BA8`, 23,464 bytes |
| Smallest application page span | `0x2E000..0x34000`, six pages |
| Static RAM | `0x20009400..0x2000A730`, 88,272 bytes remaining below initial SP |
| Application byte SHA256 | `ae4fc573d312b421b7e43e610cc141cb9c73462d05e8e7eb50cdb436d4752b5f` |
| Simulated combined byte SHA256 | `84b89c97248a89f65521283d917d3c9c1507ecb587211fa2a919e7b31e59d2ae` |

### Stage 4 USB contention update

At `4e4543a` the [staggered replay](spis-timing.md#staggered-arrivals-and-usb-contention) uses a separate example ELF. These measurements describe the firmware build only. Sharing the scan routine across callers saved 488 flash bytes compared with the intermediate specialised build. All four simulated uploads passed. Actual erase behaviour remains unknown.

| Measurement | Result |
| --- | --- |
| Rust load bytes | `0x2E000..0x33E48`, 24,136 bytes |
| Smallest application page span | `0x2E000..0x34000`, six pages |
| Static RAM | `0x20009400..0x2000A750`, 88,240 bytes remaining below initial SP |
| Application byte SHA256 | `789dbc6029ecbf2b86a848ff9337637f2594674ba8bb3e543fab81bafd612300` |
| Simulated combined byte SHA256 | `c9ca65169ef116ac5fcf4b564d3e46ffc1776ca324605ad7880ae6ddb0b9a156` |

### Stage 4 VBUS sampling

At `4729741` the [independent VBUS sample](spis-timing.md#usb-power-loss-with-both-sockets-active) adds 72 load bytes. Static RAM and page counts are unchanged. The offline verifier and all four simulated uploads passed. The installed erase behaviour remains unknown.

| Measurement | Result |
| --- | --- |
| Rust load bytes | `0x2E000..0x33E90`, 24,208 bytes |
| Smallest application page span | `0x2E000..0x34000`, six pages |
| Static RAM | `0x20009400..0x2000A750`, 88,240 bytes remaining below initial SP |
| Application byte SHA256 | `71542770724fdfb2ad53cfabdef3016674619515250210cd4983742c85061ec7` |
| Simulated combined byte SHA256 | `45d020478d29b0b9582a103db676bbd421cc7f59d143033cb30e7f69243cfe6c` |

### Stage 4 USB removal interrupt

At `112a29d` the [removal latch](spis-timing.md#brief-outages-between-samples) adds 152 load bytes and 32 bytes of static RAM. The application ends 216 bytes below the next page boundary. The offline image checks and four simulated uploads passed. Installed erase behaviour remains unknown.

| Measurement | Result |
| --- | --- |
| Rust load bytes | `0x2E000..0x33F28`, 24,360 bytes |
| Smallest application page span | `0x2E000..0x34000`, six pages |
| Static RAM | `0x20009400..0x2000A770`, 88,208 bytes remaining below initial SP |
| Application byte SHA256 | `644e3c13af3c03570da1ddbbd8f078688ed24cb2dcb208843a05a9595b8e17e7` |
| Simulated combined byte SHA256 | `577ec3cc0ff632cf29abc157217101ee709456c50fdaa93587b9fdfea48eb455` |

### Stage 4 USB startup

At `0087d30` the [USB startup changes](spis-timing.md#usb-startup-and-regulator-readiness) add 24 load bytes and 8 bytes of static RAM compared with `112a29d`. The application ends 192 bytes below the next page boundary. The offline image checks and four simulated uploads passed. Installed erase behaviour remains unknown.

| Measurement | Result |
| --- | --- |
| Rust load bytes | `0x2E000..0x33F40`, 24,384 bytes |
| Smallest application page span | `0x2E000..0x34000`, six pages |
| Static RAM | `0x20009400..0x2000A778`, 88,200 bytes remaining below initial SP |
| Application byte SHA256 | `85321ebea5ad02b315751eeeb57a32a01d5ad58d160339d6fae91225d6daeed1` |
| Simulated combined byte SHA256 | `2e9c6a35af1dc107d8ae3220c327996a6ae9ac359368aa7d3f45b47272de5f61` |

### Stage 4 pullup checks

At `4e899f4` the [pullup checks](spis-timing.md#missing-ready-and-pullup-power-loss) add 144 load bytes and 16 bytes of static RAM compared with `0087d30`. Only 48 bytes remain in the sixth page. Crossing that boundary changes the proposed erase range. Recalculate the page count and rehearse all four uploads after firmware changes. The offline checks passed. Actual erase behaviour remains unknown.

| Measurement | Result |
| --- | --- |
| Rust load bytes | `0x2E000..0x33FD0`, 24,528 bytes |
| Smallest application page span | `0x2E000..0x34000`, six pages |
| Static RAM | `0x20009400..0x2000A788`, 88,184 bytes remaining below initial SP |
| Application byte SHA256 | `3dea83b53c813e3275f26fcb8c440ef6638cdeba29a1a911213e20a72249f9fc` |
| Simulated combined byte SHA256 | `26676abd4db3d9eceb15a9357be32c173b2dec60985d40bf68081d217fc9c982` |

### Stage 4 delayed power interrupts

At `d843e30` the [USB retry changes](spis-timing.md#repeated-outages-and-delayed-clock_power) add 144 load bytes compared with `4e899f4`. Static RAM is unchanged. The image extends 96 bytes into the seventh page. The simulated erase now ends at `0x35000` for both Rust plans. All four offline uploads passed. Actual erase behaviour remains unknown.

| Measurement | Result |
| --- | --- |
| Rust load bytes | `0x2E000..0x34060`, 24,672 bytes |
| Smallest application page span | `0x2E000..0x35000`, seven pages |
| Static RAM | `0x20009400..0x2000A788`, 88,184 bytes remaining below initial SP |
| Application byte SHA256 | `b98d3a6c9634f06059d453f6bdb226b4707d72035279079cf2a8fd9c7eb0fb47` |
| Simulated combined byte SHA256 | `0a51b3d73c9d47690a046bb14d161d1f5affaa9af54dbf783450f21033b0c765` |

## Stage 4 USB session boundaries

At `bc4592e` the [delayed removal fix](spis-timing.md#delayed-removal-across-bus-reset-and-configuration) adds 504 load bytes and eight static RAM bytes compared with `d843e30`. All four simulated uploads passed. The Rust application and combined plans still request seven and fourteen pages respectively. Actual erase behaviour remains unknown.

| Measurement | Result |
| --- | --- |
| Rust load bytes | `0x2E000..0x34258`, 25,176 bytes |
| Smallest application page span | `0x2E000..0x35000`, seven pages |
| Static RAM | `0x20009400..0x2000A790`, 88,176 bytes remaining below initial SP |
| Application byte SHA256 | `12bd08a243454b331fdea477d72087008c89816b53742edda2253eb471b9c6e5` |
| Simulated combined byte SHA256 | `e6a0213c3b2f3cf0c8638d8c308ad99865470efb17b6729f512c840102a2e5af` |

## Stage 4 configuration interrupt mask

At `e669135` the [selective interrupt mask](spis-timing.md#repeated-configuration-and-interrupt-masking) adds 24 load bytes compared with `bc4592e`. Static RAM is unchanged. All four simulated uploads passed. The Rust plans still request seven application pages or fourteen combined pages. Actual erase behaviour remains unknown.

| Measurement | Result |
| --- | --- |
| Rust load bytes | `0x2E000..0x34270`, 25,200 bytes |
| Smallest application page span | `0x2E000..0x35000`, seven pages |
| Static RAM | `0x20009400..0x2000A790`, 88,176 bytes remaining below initial SP |
| Application byte SHA256 | `c960a5d3e52195281b523a24d13963342a7c85d09cec5a19437f95f2e1da55ea` |
| Simulated combined byte SHA256 | `95e3146eee138245032c576e0070ce40a7cbeb8acaa95a91eeffd46d9a055aa3` |

## Stage 4 wired candidate

At `7ed01c5` the [EP0 yield](spis-timing.md#yielding-between-control-requests), host authorised wake and startup retry add 656 load bytes and 48 static RAM bytes relative to `e669135`. The pinned stock hashes and reconstructed bytes matched. All four simulated uploads passed. Application and combined plans still request seven and fourteen pages. This is an offline candidate only. Installed erase behaviour remains unknown.

| Measurement | Result |
| --- | --- |
| Rust load bytes | `0x2E000..0x34500`, 25,856 bytes |
| Smallest application page span | `0x2E000..0x35000`, seven pages |
| Static RAM | `0x20009400..0x2000A7C0`, 88,128 bytes remaining below initial SP |
| Application byte SHA256 | `c947afa87ecdfb7e613e514444a54af31e50804e8aa10470380735340c49ac03` |
| Simulated combined byte SHA256 | `1921cd48c5c54386d8977e05a3699ae6397a62b47e0d3b8695b598c170fa4b24` |

## HID drain stack measurements

Run `cargo xtask rearm --trace-stack` for the [drain cases](spis-comparison.md#draining-hid-during-active-typing) at `601f1de`. The QEMU guest uses static Embassy task storage for the bridge, events and transport. The harness fills 128 KiB below the simulated stack top up to the current MSP with a marker before each measured phase. The exercise uses the larger AN386 RAM layout. This measurement window is separate from Neuron RAM allocation.

| Guest phase | Deepest modified word across six cases | Deepest sampled SP in the 240 report case at 2 ms |
| --- | ---: | ---: |
| Task setup, connection and keymap upload | 7,128 bytes | 7,128 bytes |
| Blocked writes, drain, Lens and Focus | 3,708 bytes | 3,736 bytes |

Both runs matched. The [trace reader](../tools/qemu-trace/src/bin/rearm-count.rs) compares R13 at translated block boundaries with the guest vector's initial stack pointer, between the paint and peak functions. Untouched stack space can escape the fill check. Register samples can miss changes within a block. The sample includes the harness and simulated SPIS exceptions. USB hardware interrupts and radio activity are absent.

**The release binary has different stack frames.** The largest compiler reported frame is the Embassy main task poll, 7,832 bytes by default and 7,848 with N2 reboot. The default binary calls `Events::scan_rows` at `0x305C8`, `0x308E6` and `0x314F6`. That function can call `Events::release` at `0x40A1A` during overflow. Their 536 and 1,264 byte frames bring that partial chain to 9,632 bytes before other calls or interrupts. This is neither a measured peak nor an upper bound. The default image leaves 47,340 bytes above static RAM. Actual maximum stack usage remains unverified.

For an optional offline frame audit with LLVM tools on PATH, repeat with `features=device,n2-reboot` for the second build. The unstable metadata flag is confined to the application crate in the audit build. The load bytes matched both [candidate hashes](#focus-candidate).

```sh
export CARGO_NET_OFFLINE=true CARGO_TARGET_DIR=target/stack-sizes
features=device
elf=$CARGO_TARGET_DIR/thumbv7em-none-eabihf/release/dygma-neuron-wireless
args=(--locked --release --target thumbv7em-none-eabihf -p dygma-neuron-wireless --features "$features" --bin dygma-neuron-wireless)
cargo build "${args[@]}"
objcopy -I elf32-little -O binary "$elf" "$CARGO_TARGET_DIR/release.bin"
RUSTC_BOOTSTRAP=dygma_neuron_wireless cargo rustc "${args[@]}" -- -Zemit-stack-sizes
objcopy -I elf32-little -O binary "$elf" "$CARGO_TARGET_DIR/frames.bin"
cmp "$CARGO_TARGET_DIR/release.bin" "$CARGO_TARGET_DIR/frames.bin"
llvm-readelf --stack-sizes "$elf" | llvm-cxxfilt | sort -rn
```

## Focus candidate

At `abc3f44` [compact keyboard records](spis-comparison.md#compact-keyboard-records) add 104 default load bytes and 80 optional load bytes. Static RAM and page counts are unchanged. All four offline simulations passed. The combined default simulation covers 30 pages from `0x27000` with SHA256 `3734636dbd691aa17c48e2444fce517a960456c5b1b705dfe27093bfce4ba11a`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x44B68` | `0x2E000..0x45460` |
| Load bytes | 93,032 | 95,328 |
| Page ceiling | `0x45000` | `0x46000` |
| Static RAM end | `0x20014714` | `0x20014734` |
| Bytes above static RAM | 47,340 | 47,308 |
| Main poll frame | 7,840 | 7,848 |
| Application SHA256 | `d829bce57ac9eb9e96bfe0cb9ebb87b77b0e9d311145778664944ef759b3501e` | `e424b86572aaced59c8c1eab57cf7c5c3d64ee3248d4273d40e0589e6682c202` |

Both frame audits reproduced the release binaries. Across 13 profiles [QEMU stack painting](#hid-drain-stack-measurements) reported 7,208 bytes in setup and 3,804 during traffic. Sampling the stack pointer at 240 waiting reports and 2 ms input gave 7,208 and 3,832 bytes. The replay and release use different tasks. Device peak remains unknown.

### Bounded Lens candidate

At `95937d1` [bounded Lens service](spis-comparison.md#bounded-layer-lens-scheduling) adds 728 load bytes to the default build relative to `e962d66`. Both builds retain their previous static RAM boundaries and application page counts. All four offline simulations passed. The combined default simulation uses 30 pages from `0x27000` with SHA256 `b0096f8cad5b23765271fc9ee8c2f14b0f580808dea11bfc059b89da4d07dfdf`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x44B00` | `0x2E000..0x45410` |
| Load bytes | 92,928 | 95,248 |
| Page ceiling | `0x45000` | `0x46000` |
| Static RAM end | `0x20014714` | `0x20014734` |
| Bytes above static RAM | 47,340 | 47,308 |
| Main poll frame | 7,840 | 7,848 |
| Application SHA256 | `30d839cda3530becf4f688787fa869e4cbb434cd814524f5f2ede3a575a793e8` | `b56e3694329c9695d55d8906c69166bdc05a3686483bc3fd2dab3b986afff4f3` |

Both builds with frame metadata had identical load bytes to their respective release builds. The [QEMU stack check](#hid-drain-stack-measurements) found 7,160 bytes modified during setup and 3,764 during traffic across ten cases. The register trace for 240 waiting reports and 2 ms input sampled 7,160 and 3,792 bytes. Passing only the case index into the replay task avoids a temporary copy of the entire future during spawning. Device peak remains unmeasured.

### Complete HID records

At `e962d66` the complete HID record queue adds 760 load bytes and 6,976 static RAM bytes to the default build relative to `6f6148f`. The default still uses 23 application pages. The optional N2 build now uses 24. The remaining RAM includes the stack and has no measured high water mark.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x44828` | `0x2E000..0x452D0` |
| Load bytes | 92,200 | 94,928 |
| Page ceiling | `0x45000` | `0x46000` |
| Static RAM end | `0x20014714` | `0x20014734` |
| Bytes above static RAM | 47,340 | 47,308 |
| Application SHA256 | `b1bcbd468552a3657696c33940eab76809ceb40a069ca867ac14d5fecc41fa30` | `ae659874841930e3554b86d1d9cdfd664039e8f73883e82dfdf1b14fba288365` |

The default combined simulation spans 30 pages from `0x27000` with SHA256 `d5b82354c51ec4efcdfea5c191824fa158c792424cc697efedfd448058005f5e`. All four offline simulations passed.

### Sustained SPI handoff

At `6f6148f` the extra SPIS header slot and handoff changes add 160 load bytes and 96 static RAM bytes to the default build relative to `95c4155`. Both builds use 23 application pages.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x44530` | `0x2E000..0x44F30` |
| Load bytes | 91,440 | 94,000 |
| Page ceiling | `0x45000` | `0x45000` |
| Static RAM end | `0x20012BD4` | `0x20012BEC` |
| Bytes above static RAM | 54,316 | 54,292 |
| Application SHA256 | `d9b0023e226eef335b6365db6209eeadac50117c067f6a1813a6228c0c2ad70f` | `3aaf1f61a9ffe18a43fe401c486ddeb5a4a70b237e1dc37c5e37e63ff672f6ff` |

The default combined simulation spans 30 pages from `0x27000` with SHA256 `045edf83b00540a8bef6f8236ee7ddc9941cb6df2edf1bfe0e970c957d56d577`. All four offline simulations passed.

### Three consecutive transfers

At `95c4155` the bounded SPI handoff adds 400 load bytes and 88 static RAM bytes to the default build relative to `9c7c5c2`. Both builds still use 23 application pages.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x44490` | `0x2E000..0x44F40` |
| Load bytes | 91,280 | 94,016 |
| Page ceiling | `0x45000` | `0x45000` |
| Static RAM end | `0x20012B74` | `0x20012B8C` |
| Bytes above static RAM | 54,412 | 54,388 |
| Application SHA256 | `dbd39fe4b48d757f28db6dc739c5adbc623a2e18b445f7d1720081d0f6d3559b` | `b5fdc2ebccad8015fb17bacf3fb5e8109f9d3cd5df61c0998e943515276e51f5` |

The default combined simulation spans 30 pages from `0x27000` with SHA256 `0dfa6811777046dbc1e37e6d327fffc687dd2416bd22685d9b7c883cab3972d9`. All four offline simulations passed.

### Immediate SPI rearming

At `9c7c5c2` the SPI handoff adds 1,960 load bytes and 724 static RAM bytes to the default build relative to `770d7db`. The default build crosses one page boundary. The optional build remains at 23 application pages.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x44300` | `0x2E000..0x44DA8` |
| Load bytes | 90,880 | 93,608 |
| Page ceiling | `0x45000`, 23 pages | `0x45000`, 23 pages |
| Static RAM end | `0x20012B1C` | `0x20012B34` |
| Bytes above static RAM | 54,500 | 54,476 |
| Application SHA256 | `f1684ac06b3fb20b0974528368a5bc45d8d92ab325895ce9fe6d06b3a164462f` | `84f9f40711ddccbf97f9801cb8008bcae6ad632e36cb9857462da0de719adec8` |

The default combined simulation spans 30 pages from `0x27000` with SHA256 `c9deb73138781f4836bd2a2a182ea3c6e7ab348f5a561231a4483f3a0e4d8263`. Four offline simulations passed. Physical erase behaviour and stack usage remain unverified.

### Macro overlay timing

At `770d7db` macro overlay timing adds 624 load bytes to the default build and 864 to the optional build relative to `a803fdc`. The page counts and static RAM usage are unchanged. Both initial stack pointers remain at `0x20020000` and reset vectors at `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x43B58` | `0x2E000..0x44588` |
| Load bytes | 88,920 | 91,528 |
| Page ceiling | `0x44000`, 22 pages | `0x45000`, 23 pages |
| Static RAM end | `0x20012848` | `0x20012868` |
| Bytes above static RAM | 55,224 | 55,192 |
| Application SHA256 | `490aa30abb943c0828929efbb147d7038141c62cd4608038a36f467c80ee4e19` | `cbd5f1bfbb13f083448ed19b04130184d7cfe96450f45fb497d88d2c831fdc30` |

The default combined simulation spans 29 pages from `0x27000` with SHA256 `86b0894361b022ad903e33237851152c288eaf40bc1c7c14c781a4d008c35156`. Four offline dry runs passed. Installed erase behaviour and stack usage remain unverified.

### Injected layer actions

At `a803fdc` injected layer handling adds 2,392 load bytes to the default build and 2,024 to the optional build relative to `dfaff38`. Each build uses one more application page and 16 additional static RAM bytes. Both initial stack pointers remain at `0x20020000` and reset vectors at `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x438E8` | `0x2E000..0x44228` |
| Load bytes | 88,296 | 90,664 |
| Page ceiling | `0x44000`, 22 pages | `0x45000`, 23 pages |
| Static RAM end | `0x20012848` | `0x20012868` |
| Bytes above static RAM | 55,224 | 55,192 |
| Application SHA256 | `8ea55ee0ba9460bf5aa875cebd2e0781d3703e4df74bb76a9307d4416692018f` | `25f4d924f91ed81cbe9096bc174d5faa7c20b843eda430d02db0f466485fd2ad` |

The default combined simulation spans 29 pages from `0x27000` with SHA256 `3a32d64637f19700866d5ab5ae49f768fb17128e1edc672c5e14248cd782b50c`. Four offline dry runs passed. Installed erase behaviour and stack usage remain unverified.

### Nested macros and OneShot

At `dfaff38` nested macros and OneShot add 1,912 load bytes to the default build and 1,672 to the optional build relative to `8e55683`. Both use 1,312 additional static RAM bytes, including the bounded call frames and program offsets. Both initial stack pointers remain at `0x20020000` and reset vectors at `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x42F90` | `0x2E000..0x43A40` |
| Load bytes | 85,904 | 88,640 |
| Page ceiling | `0x43000`, 21 pages | `0x44000`, 22 pages |
| Static RAM end | `0x20012838` | `0x20012858` |
| Bytes above static RAM | 55,240 | 55,208 |
| Application SHA256 | `7efdf5955f0812720b52a978ef4e1e900ecaf0c3c99cb6eea35e7d70b6c4afa9` | `0ea6cb4f34a63cc854324d80c1aa928bb9ffadd52f3e4b1af7a217eed88e30bd` |

The default combined simulation spans 28 pages from `0x27000` with SHA256 `f390aeadd56eebaa21111853c292e30b816a760b3ef4f0596ce4c37b7966b02b`. Four offline dry runs passed. Installed erase behaviour and stack usage remain unverified.

### Macro backpressure

At `8e55683` playback throttling saves 160 load bytes in the default build and adds 32 to the optional build relative to `8aae6cc`. Static RAM usage is unchanged. Both initial stack pointers remain at `0x20020000` and reset vectors at `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x42818` | `0x2E000..0x433B8` |
| Load bytes | 83,992 | 86,968 |
| Page ceiling | `0x43000`, 21 pages | `0x44000`, 22 pages |
| Static RAM end | `0x20012318` | `0x20012338` |
| Bytes above static RAM | 56,552 | 56,520 |
| Application SHA256 | `e77c6d2163d814ea7e91779105836fb03c99d7c5f69c5389a86ac6d79bf8c23f` | `6d6aea8e8615c0e3da4baf233380f5f1b5c3abcda6ed617df762663160aaaec8` |

The default combined simulation spans 28 pages from `0x27000` with SHA256 `ce6a7eadf79dd1a9a52bfa184e8f5ae1515377a34407869279265f75554d176c`. Four offline dry runs passed. Installed erase behaviour and stack usage remain unverified.

### Mixed macro reports

At `8aae6cc` mixed macro reports add 224 load bytes to the default build and 56 to the optional build relative to `b579418`. Replacing both temporary key lists with button bits and consumer slots saves 120 static RAM bytes in each build. Both initial stack pointers remain at `0x20020000` and reset vectors at `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x428B8` | `0x2E000..0x43398` |
| Load bytes | 84,152 | 86,936 |
| Page ceiling | `0x43000`, 21 pages | `0x44000`, 22 pages |
| Static RAM end | `0x20012318` | `0x20012338` |
| Bytes above static RAM | 56,552 | 56,520 |
| Application SHA256 | `606e31f20e2901072b8b4a86708196636c03ba32ba2e24854884603ae88cfdc0` | `a8f6d9cb091250d507297ea68ece05c55dd65ad101d069e544c4da813b758b66` |

The default combined simulation spans 28 pages from `0x27000` with SHA256 `80f1605ac4eda4f80ef78179e94c566c17c5af2e9a88fd4873c3a9b63954ad1a`. Four offline dry runs passed. Installed erase behaviour and stack usage remain unverified.

### Macro keyboard reports

At `b579418` macro keyboard handling adds 1,712 load bytes to the default build and 2,032 to the optional build relative to `9fa9804`. Static RAM increases by 112 bytes in both. The optional build occupies one extra page. Both initial stack pointers remain at `0x20020000` and reset vectors at `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x427D8` | `0x2E000..0x43360` |
| Load bytes | 83,928 | 86,880 |
| Page ceiling | `0x43000`, 21 pages | `0x44000`, 22 pages |
| Static RAM end | `0x20012390` | `0x200123B0` |
| Bytes above static RAM | 56,432 | 56,400 |
| Application SHA256 | `da2a243e0d0053e35d53604662042cb28fa401ffc1536e655f3954dd87d54412` | `d288bac4c089f8be5e7927f18c5d68c9e44e3846a97ee2e0c3c56d5a924cb730` |

The default combined simulation spans 28 pages from `0x27000` with SHA256 `05df6ebbef8edda1232898fd383649aec04507323eaba9203d027575d321ba85`. Four offline dry runs passed. Installed erase behaviour and stack usage remain unverified.

### Injected tap handling

At `9fa9804` injected tap handling adds 1,168 load bytes to the default build and 1,240 to the optional build relative to `5be4ffb`. Static RAM increases by 32 bytes in both. The default application now occupies one extra page. Both initial stack pointers remain at `0x20020000` and reset vectors at `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x42128` | `0x2E000..0x42B70` |
| Load bytes | 82,216 | 84,848 |
| Page ceiling | `0x43000`, 21 pages | `0x43000`, 21 pages |
| Static RAM end | `0x20012320` | `0x20012340` |
| Bytes above static RAM | 56,544 | 56,512 |
| Application SHA256 | `a2d0cb88984aba07c0ae3febc10aa362dc83cc695812086fa3cb7b21aa234f14` | `018bcaae48fa85f10448c823700fef473cd52738871e8d933da6a807fd31d6ac` |

The default combined simulation spans 28 pages from `0x27000` with SHA256 `655c78a873a5c951e2dc078270c6b16a461736bef79e629bb2554ed13bc5bede`. Four offline dry runs passed. Installed erase behaviour and stack usage remain unverified.

### Modifier masking

At `5be4ffb` the HID mask and rollover changes add 800 load bytes to each build relative to `eb10a5c`. Static RAM and page counts are unchanged. Both initial stack pointers remain at `0x20020000` and reset vectors at `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x41C98` | `0x2E000..0x42698` |
| Load bytes | 81,048 | 83,608 |
| Page ceiling | `0x42000`, 20 pages | `0x43000`, 21 pages |
| Static RAM end | `0x20012300` | `0x20012320` |
| Bytes above static RAM | 56,576 | 56,544 |
| Application SHA256 | `b3f36f21398b8026deca7099eb250b3b6a660e0f1a93040afd2d516bccee7288` | `dbb0b987fcd724b7f4565519b2a7a9d0888e9a20c35a17f1bbcbb2d280ed8a23` |

The default combined simulation spans 27 pages from `0x27000` with SHA256 `015e6af9d31120db2dba1750278a5075ea2401d51e7f0efe45782315dea9f075`. Four offline dry runs passed. Installed erase behaviour and stack usage remain unverified.

### Numeric Qukey conversion

At `eb10a5c` numeric Qukey conversion adds 1,536 load bytes and 880 static RAM bytes to the default build relative to `49b57cc`. The optional build crosses one more page. Both initial stack pointers remain at `0x20020000` and reset vectors at `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x41978` | `0x2E000..0x42378` |
| Load bytes | 80,248 | 82,808 |
| Page ceiling | `0x42000`, 20 pages | `0x43000`, 21 pages |
| Static RAM end | `0x20012300` | `0x20012320` |
| Bytes above static RAM | 56,576 | 56,544 |
| Application SHA256 | `4acd8ae5dadda95c21f6cfa8ba285a94769a92fc878afbaaf3f68d64c3de8d05` | `5cd3675d67a269f0f43974c4c3ecc95beaf0afca2224a570fd280494e5408084` |

The default combined simulation spans 27 pages from `0x27000` with SHA256 `65782364421ee1e228aae9bef5156da5971e3a83b2471ea3576ddcba8d321b75`. Four offline dry runs passed. Installed erase behaviour and stack usage remain unverified.

### Live remapping

At `49b57cc` live remapping adds 944 load bytes and 408 static RAM bytes to the default build relative to `b1d16eb`. The default image now touches an extra page. Both builds have initial SP `0x20020000` and reset vector `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x41378` | `0x2E000..0x41DD8` |
| Load bytes | 78,712 | 81,368 |
| Page ceiling | `0x42000`, 20 pages | `0x42000`, 20 pages |
| Static RAM end | `0x20011F90` | `0x20011FB0` |
| Bytes above static RAM | 57,456 | 57,424 |
| Application SHA256 | `84fc23783cbf43663189aaa2ad0af3c364d5c80f5c4c8b94debf063c7649412f` | `c46e22de9a5a1f139d24280b16f05c57c97afd56b43573418980eb35eec86087` |

The default combined simulation spans 27 pages from `0x27000` with SHA256 `9b16d820d11d8b4fc6b207f3793872dcb89b3a22c98cbd7a7b358cf14bdc8722`. Four offline dry runs passed. Installed erase behaviour and stack usage remain unverified.

### Prior interval handling

At `b1d16eb` prior interval handling adds 208 load bytes to each build with no change in static RAM or page count relative to `01bf48d`. Initial SP remains `0x20020000` and reset remains `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x40FC8` | `0x2E000..0x41AB0` |
| Load bytes | 77,768 | 80,560 |
| Page ceiling | `0x41000`, 19 pages | `0x42000`, 20 pages |
| Static RAM end | `0x20011DF8` | `0x20011E10` |
| Bytes above static RAM | 57,864 | 57,840 |
| Application SHA256 | `7015d507a39914a57259462a9a5a325737c07e7f2853a8dbe9956401255dd52b` | `a73847ee1897a9a654cc94c9c217db983cfc93bee5d183aa099cdce0d9d5ba01` |

The combined simulation spans 26 pages from `0x27000` with SHA256 `71465c50242a2700139e6a97df245133f410510941d270d0c5447fc87fb2f082`. All four dry runs passed offline. The default image has 56 bytes left in its last page.

### Initial shared Qukey queue

At `01bf48d` the shared Qukey queue, bounded overflow state and larger role event buffer added 1,224 load bytes and 2,032 static RAM bytes to the default image relative to `69cf5ce`. Initial SP remains `0x20020000` and reset remains `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x40EF8` | `0x2E000..0x419E0` |
| Load bytes | 77,560 | 80,352 |
| Page ceiling | `0x41000`, 19 pages | `0x42000`, 20 pages |
| Static RAM end | `0x20011DF8` | `0x20011E10` |
| Bytes above static RAM | 57,864 | 57,840 |
| Application SHA256 | `c6fcf4f86764020e1e99bd25fd7f713d80f3ab13018440993da1154ee383785c` | `ac55c657b70727fe536ca03b21277ed7989b773857af30e4e77e9cf08982505f` |

The combined simulation spans 26 pages from `0x27000` with SHA256 `c7fb61059a3f347c6adc77d128205a1ad79929b83c1f9896df4d4e4cc2fa60f0`. Four offline dry runs passed. Stack use and installed erase behaviour remain unverified.

### Mixed paired bursts

At `69cf5ce` the paired queue and shared Superkey gestures added 5,648 load bytes and 112 static RAM bytes to the default build relative to `effc5fc`. Initial SP remains `0x20020000` and reset remains `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x40A30` | `0x2E000..0x414C0` |
| Load bytes | 76,336 | 79,040 |
| Page ceiling | `0x41000`, 19 pages | `0x42000`, 20 pages |
| Static RAM end | `0x20011608` | `0x20011620` |
| Bytes above static RAM | 59,896 | 59,872 |
| Application SHA256 | `d03bf08aa4c458f6a4de35423a3a1b7f212d8033437c01dd5628cf7c0f1f2b78` | `59c094f60ea73cff7177106cfbe9c76cb1da571b44c220bed61c6727b0a1b908` |

The default combined simulation spans 26 pages from `0x27000` with SHA256 `bff293d469b97a5f8ea79cba4df86dc6218ac8a1218a392f78ab72d251a8694b`. All four offline dry runs passed. Hardware recovery remains unverified.

### Initial paired input

At `effc5fc` the timeline and paired scan changes added 1,624 load bytes and 240 static RAM bytes to the default build. Both builds now span 18 application pages. The initial SP remains `0x20020000` and the reset vector remains `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x3F420` | `0x2E000..0x3FE90` |
| Load bytes | 70,688 | 73,360 |
| Page ceiling | `0x40000`, 18 pages | `0x40000`, 18 pages |
| Static RAM end | `0x20011598` | `0x200115B0` |
| Bytes above static RAM | 60,008 | 59,984 |
| Application SHA256 | `5ad5a96b11d0d9ef3bcb92b953866edca2fe89dd4d0250116aec6e17612dca45` | `54b3fe1824dc4e82d2975f9c7c9e25e84000a9d6982b96ca46640ed7ce6cbd76` |

The default combined simulation spans 25 pages from `0x27000` with SHA256 `a8b9427d87fa229bc327545c538d71df5d3ea692f085547074c19fd152a18e80`. All four stock and default dry runs passed. Neither build has run on hardware.

### Initial Superkey interruption handling

At `60ce574` Superkey interruptions and modifier tracking added 880 load bytes and 24 static RAM bytes to the default build. Both page ceilings, the initial SP at `0x20020000` and reset vector `0x2E101` are unchanged.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x3EDC8` | `0x2E000..0x3F830` |
| Load bytes | 69,064 | 71,728 |
| Page ceiling | `0x3F000`, 17 pages | `0x40000`, 18 pages |
| Static RAM end | `0x200114A8` | `0x200114C0` |
| Bytes above static RAM | 60,248 | 60,224 |
| Application SHA256 | `14c61c9b4d700b91d895ab2cb08c87376ec9c0700f92bc5009ff4a6309af3bc2` | `cce3ce201c211b324838536cc90c77c8a8ce8d0ea5fa38078de8f66178bc0651` |

The default combined simulation spans 24 pages from `0x27000` with SHA256 `bdf14578d304348544e29e33a5b7ea351ade54f8572387614c72618ba3d41e4a`. All four stock and default dry runs passed. Both builds remain untested on hardware.

### Superkey release timing and scan overhead

At `0763603` the scan and Superkey changes added 256 load bytes and saved 32 static RAM bytes in the default build. Page ceilings are unchanged. Both builds retain the initial SP at `0x20020000` and reset vector `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x3EA58` | `0x2E000..0x3F4F8` |
| Load bytes | 68,184 | 70,904 |
| Page ceiling | `0x3F000`, 17 pages | `0x40000`, 18 pages |
| Static RAM end | `0x20011490` | `0x200114A8` |
| Bytes above static RAM | 60,272 | 60,248 |
| Application SHA256 | `4fcfcc90ef62d2dc98fa5e80035e6867434e230d924033eaa67690b6921034a5` | `3b3e6eb9d32efcd009b31bae1df6d7c7770824ac3c9ba210a3606068f9b69289` |

The default combined simulation spans 24 pages from `0x27000` with SHA256 `4f32b097b5d2cce2c99b6d1a61d0dd3a8eb1dfed678d13d368f61475cc3a6619`. All four stock and default dry runs passed. Both builds remain untested on hardware.

### Resolved input and macro idle events

At `ace192f` the resolved input and macro idle changes added 1,504 load bytes and 16 static RAM bytes to the default build. Both builds retain the initial SP at `0x20020000` and reset vector `0x2E101`. The optional reboot build now uses one additional application page.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x3E958` | `0x2E000..0x3F400` |
| Load bytes | 67,928 | 70,656 |
| Page ceiling | `0x3F000`, 17 pages | `0x40000`, 18 pages |
| Static RAM end | `0x200114B0` | `0x200114C8` |
| Bytes above static RAM | 60,240 | 60,216 |
| Application SHA256 | `f3521336f9f3b90fe44d06a213b43e0412a6e9a30f90f2fd7c088f40b2000af7` | `7416fcb066d0b03d91b4fd7dfe0f59e4b11886ff899b5ea407b78609495befdd` |

The default combined simulation spans 24 pages from `0x27000` with SHA256 `c7d2f5efa28fc049d93b42bc867f2a7c00c184c5b404b235041b6027b0aec42d`. All four stock and default dry runs passed. Both builds remain untested on hardware.

### Initial idle timers and dependency update

At `c116ae4` idle lighting and side sleep are included. The default image grew by 1,576 load bytes and 40 static RAM bytes from `35243de`. Both builds retain the initial SP at `0x20020000` and reset vector `0x2E101`.

| Measurement | Default | Optional N2 reboot |
| --- | ---: | ---: |
| Load range | `0x2E000..0x3E378` | `0x2E000..0x3EE00` |
| Load bytes | 66,424 | 69,120 |
| Page ceiling | `0x3F000`, 17 pages | `0x3F000`, 17 pages |
| Static RAM end | `0x200114A0` | `0x200114B8` |
| Bytes above static RAM | 60,256 | 60,232 |
| Application SHA256 | `7d654f6e2dbbd153912e9b86a16765b507a2c44f5712ac792ed2b641e18d8414` | `1ca72a28b16b6fe76424b3c13b01f137e81915796d817d5b729ea29d3a3585a6` |

The default combined simulation spans 24 pages from `0x27000` with SHA256 `3296397ccf5b01483cfb3cefacade90969d368afbce522790f77acf2b5e5b900`. All four stock and default dry runs passed. Neither image has been tried on hardware.

The optional guard with `sha2` 0.11.3 initially ended at `0x40808` (19 pages). The [Thumb configuration](../.cargo/config.toml) selects its compact software backend and saves 6,664 bytes. The default image excludes SHA-2 and retained the same hash. The known digest, stock image checks and guard tests passed on the host with the compact backend forced. The 93 socket replays and 178 functional Focus cases produced identical output before and after the dependency updates. The fast Focus trace used `one-insn-per-tb=off` and cannot establish timing.

### Earlier measurements

At `35243de` the default build with LED toggle occupies 64,848 bytes at `0x2E000..0x3DD50`. The extra 280 bytes leave page count, static RAM and vectors unchanged. Offline inspection, packaging and four simulated uploads passed. Application SHA256 is `84035e3d8d13a6c6db52fd4520b2e53feb968d291f484dd6b5d9b71aa5d38163`. The simulated combined SHA256 is `457f8211c36c71af254d259317cb3919fbe50044149a0c9c4952d14330df3927`.

At `8e1e9bb` the default build with unified keys occupies 64,568 bytes at `0x2E000..0x3DC38`. This saves 16 bytes with unchanged page count, static RAM and vectors. Offline inspection and packaging passed. Application SHA256 is `c73a0c787bcc4c7a15783def74a95570decee8b0c1e03fab784103c6dd9fd7fe`. The simulated combined SHA256 is `28b9411a25b965cc170a7bbc80ded4a64c05bd0e4a071a1dd71803b780d7b127`.

At `04743f9` the default build with typed layer actions occupies 64,584 bytes at `0x2E000..0x3DC48`. The extra 24 bytes leave page count, static RAM and vectors unchanged. Offline inspection and packaging passed. Application SHA256 is `94aedc57ac66c01d8ea0831e1b0cb2c119a480c436317948759d79fa66a6d82e`. The simulated combined SHA256 is `bd4e65fbc129f567be4a0b17ad2c625c94dda347e28c6052fc2719ceae6f1224`.

At `0e9cfff` the default build with transparent factory keys occupies 64,560 bytes at `0x2E000..0x3DC30`. Page count, static RAM and vectors match the earlier default below. Offline inspection and packaging passed. Application SHA256 is `f2fa91bce5c81f27caa1c64bb47ea67261b6e550cdaa36ab1d8da8c706c51ab8`. The simulated combined SHA256 is `ecf354dd6a879fbd1607278b7c32434f95f45f0f0dac4bd69e7956574e9b79d5`.

At `0896be6` the default image includes volatile Focus settings, wired telemetry, key roles, macro playback, relative pointer reports, wired lighting and Layer Lens. Both builds retain the initial SP at `0x20020000` and reset vector `0x2E101`. Static RAM starts at `0x20009400`. Space above static RAM is a budget. Stack high water still requires measurement.

| Measurement | Default | Optional N2 reboot |
| --- | --- | --- |
| Load range | `0x2E000..0x3DC20` | `0x2E000..0x3ECF0` |
| Page ceiling | `0x3E000`, 16 pages | `0x3F000`, 17 pages |
| Static RAM end | `0x20011478` | `0x20011490` |
| Bytes above static RAM | 60,296 | 60,272 |
| Application SHA256 | `5e38967e4e69b7d426297fb0f9394e6608d44bc5c475c13f26a83f423fafc26c` | `3563cde7c543d4c0f22ca39d8437c5303aebc2a57bb7cf43418697dd4a14bf8e` |

The default application is 64,544 bytes. [Aligned tables and the readback yield](history/focus-timing.md#aligned-tables-and-the-readback-yield) saved 528 load bytes and added 24 static RAM bytes compared with `55d0501`. The simulated combined image starts at `0x27000`, spans 23 pages and hashes to `94b955b9888e27705bf7adc91c08682f763579cfe395ed08968448a581d587e8`. All four dry runs passed with the stock and default Rust images. The optional build received layout inspection only. Its [bootloader request](n2-reboot.md) can modify the last page separately. Installed erase behaviour and [physical recovery](physical-recovery.md) remain unverified.

### Bounded alias rebuild

At `98f9285` the [alias change](history/focus-timing.md#alias-rebuild-during-settings-saves) adds 168 application bytes to both release variants with unchanged page ceilings and static RAM. The separate [settings replay](history/focus-storage.md#arm-settings-replay) is excluded from these builds.

| Build | Application end | Page ceiling | Space above static RAM | Application SHA256 |
| --- | --- | --- | ---: | --- |
| Default | `0x44C10` | `0x45000` | 47,340 | `a0d5e24de9e888bc55b7fc6a976efaa23c9a83e4cdfc2509d978c9af3e420d6b` |
| Optional N2 | `0x45508` | `0x46000` | 47,308 | `e347e1bb1d66bc36dc42ac958b378042a19abb14b187ac4b42f0c1828e303069` |

### Qukey timeout byte pairs

At `2a93973` the [timing setter](history/focus-storage.md#split-timing-setters-and-reset-during-remapping) reduces the default application by 176 bytes and optional N2 by 184 bytes relative to `98f9285`. Static RAM and page ceilings are unchanged. The QEMU block trace passed all 178 Focus cases for ordering only.

| Build | Application end | Page ceiling | Space above static RAM | Application SHA256 |
| --- | --- | --- | ---: | --- |
| Default | `0x44B60` | `0x45000` | 47,340 | `c8514a72b37f1ab79654ede1ed1655c1de91869e4eaa6b2afba436b201fec2b2` |
| Optional N2 | `0x45450` | `0x46000` | 47,308 | `9ef7b93538a6e7342fa6a62846d76865929cd41faa17e9d87494c8497f444684` |

### Settings startup in reserved RAM

The [ARM memory replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/memory.rs) at `de15c3a` measures Rust types compiled for the nRF52833. It uses the Embassy nRF USB driver type with the same zero sized power callback representation as the application. It never constructs the driver. QEMU runs the settings initialisation with disposable memory.

| Bytes | Default | Default with replay | N2 | N2 with replay |
| --- | ---: | ---: | ---: | ---: |
| Events | 20,388 | 20,388 | 20,388 | 20,388 |
| USB object | 432 | 440 | 436 | 444 |
| Focus parser | 20,820 | 20,824 | 20,820 | 20,824 |
| USB run future including default parser | 22,024 | 22,188 | 22,048 | 22,216 |
| USB run future sharing the writer parser | | 1,364 | | 1,392 |
| Writer storage including parser and 8,240 byte save state | | 29,064 | | 29,064 |

Use the shared future when retaining a writer. Counting the USB object, shared future and writer once adds 8,412 bytes over the default USB object and run future. The N2 difference is 8,416 bytes. Using the [release budgets](#qukey-timeout-byte-pairs) leaves an estimated 38,928 and 38,892 bytes above static data respectively. Subtract another 8,192 bytes if a separate full page pair must live in RAM. The storage step runs inside the replay callback. There is no separate storage future in these figures. They exclude callback captures, driver buffers, timers, task layout changes and interrupts. Recheck the actual linked image before using a backend.

A trial using `OnceLock::get_or_init` with `Writer::open(...).unwrap()` reserved two writer temporaries. The very first frame crossed the simulated static boundary, reaching `0x20011CA8` with a floor of `0x200125B0`. A single combined slot used 31,528 stack bytes. The [reserved writer](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/writer.rs) separates parser initialisation from snapshot creation. The measured startup peak was 23,384 bytes with 32,508 spare in the memory example. A constant empty slot also put a 29,064 byte initialiser in read only data. Constructing the empty slot through Default avoided it.

With the additional 8,192 byte buffer the component estimate leaves only 7,352 bytes for other costs at startup in the default build and 7,316 in N2. The QEMU stack figure includes fixture generation, but excludes a running Embassy main task, nested interrupts and peripherals. This calculation cannot establish hardware stack safety. A failed load leaves the slot available for a fresh attempt. A second open after success returns AlreadyOpen and preserves the active save.

To repeat, set `DEFY_SETTINGS_MEMORY=1` for the [ARM build](history/focus-storage.md#repeat-the-arm-checks) and repeat with features `device`, `settings-replay`, `device,n2-reboot` and `settings-replay,n2-reboot`. Extract fresh vectors and the stack floor after each build. Run only the stack command for this mode and add `-semihosting-config enable=on,target=native` to QEMU for the size output. Only run trusted locally built examples with semihosting. Unset the variable before running traffic cases.

### RF Focus setters

The [RF setters](connection.md#rf-startup-and-focus-power) reduce each release application by 152 bytes relative to `2a93973`. Static RAM and page ceilings are unchanged. The host selector and QEMU stubs are excluded from both builds.

| Build | Application end | Page ceiling | Space above static RAM | Application SHA256 |
| --- | --- | --- | ---: | --- |
| Default | `0x44AC8` | `0x45000` | 47,340 | `70f8d46e4e5698ffe30985660db40bf874f33dbf9f72741400261cf9cf706e78` |
| Optional N2 | `0x453B8` | `0x46000` | 47,308 | `e01e793392e060659960bb56fd3f036c9be2c4ca3b2db0e1ac35925fc2eece2c` |

### Shared battery filter

Extracting the [sample filter](connection.md#battery-callbacks-and-focus-reads) changed application hashes. Both application ends, page ceilings and static RAM margins match the RF setter builds above.

| Build | Application SHA256 |
| --- | --- |
| Default | `0c7e908b6ebf690cdfea223dd9f15258d3591e7324d268dcbaa591b8d36a8b6f` |
| Optional N2 | `a62fa1c9c195d92c5fb1d4afc59ee48f7793cb35a71c1ba4de5d904ff5843a51` |

### Battery saving mode

The [setter correction](connection.md#battery-saving-mode) adds 64 bytes by default and 72 with N2. The RAM margins and page ceilings remain unchanged.

| Build | Application end | Application SHA256 |
| --- | --- | --- |
| Default | `0x44B08` | `01cc71adf8be59abacecf8543debd1ed076e331c8225fd4dda975bafc9481c88` |
| Optional N2 | `0x45400` | `e7cee93db91bd703ca8766d2cd1b5e7ad55179543fbc13d6bff746f9c03d644b` |

### Hardware Focus replies

Matching [side versions and scan intervals](history/focus-hardware.md#released-hardware-handler) reduced each application by 72 bytes. The page ceilings are unchanged.

| Build | Application end | Space above static RAM | Application SHA256 |
| --- | --- | ---: | --- |
| Default | `0x44AC0` | 47,340 | `e8d063a55e044b2d11dc6d6381584b6b05d713fdc8a65313c6dd4debe57808a8` |
| Optional N2 | `0x453B8` | 47,308 | `376fe8aa1cd04b1be58eb8b13a1a557f5e3dfb270e3d87d532b248f41b21b851` |

### Brightness selection

Sharing the brightness settings accessor changed both hashes. Application ends, page ceilings and static RAM margins match the hardware Focus builds above.

| Build | Application SHA256 |
| --- | --- |
| Default | `b824f8a2ff06e4576477325d78224973877624d52153de713414f8f9b81cd918` |
| Optional N2 | `be22e0b3fe46917d269af6fd9220a80aa66d9f9ce45744d3c53086c14796ea1f` |

### Mixed input replay

The merged matrix is host only. The shared scan call sites changed the default hash and reduced the optional application by eight bytes. RAM margins remain unchanged.

| Build | Application end | Application SHA256 |
| --- | --- | --- |
| Default | `0x44AC0` | `bac5bd527872031ffad9cf911e89b2b248658db3be1565788d706f3af4f84c94` |
| Optional N2 | `0x453B0` | `23a4fb741b90f94c9b2d0efadba62d1b6ba6c0b8e6ec8e2693f96bf272880e67` |

### Shared packet flags

Extracting flag validation for decoded RF queues changed both hashes. The target still omits the RF queues. The default application keeps 47,340 bytes above static RAM and the optional build keeps 47,308.

| Build | Application end | Application SHA256 |
| --- | --- | --- |
| Default | `0x44AC0` | `201c26f2a1b6a990772a581b1aee574b8afe3eabfa46ab9abbba8d6754116c01` |
| Optional N2 | `0x453B0` | `7291a56053cbc049e22980315863555801184f22ef2f63017a49503a3575fb94` |

### Shared brightness encoder

The default hash and both RAM margins match the [packet flags build](#shared-packet-flags). The optional N2 build ends at `0x453D8` with application SHA256 `d363481e4c1306814ccf53775b5cca07571938501b069ae705dddb248ea6f160`. The provisional page ceilings are unchanged. Neither image includes the [RF replay](connection.md#arm-rf-and-usb-replay).

## Compact Focus replies

The device feature enables a 1,655 byte window in [Focus](../crates/keyboard-settings/src/lib.rs). The previous buffer held the complete 8,197 byte macro readback. Including alignment, both builds save 6,544 bytes of static RAM. Neither includes the simulated journal. The inspection checks the image extent and static allocation only.

| Build | End | Bytes above static RAM | Application SHA256 |
| --- | --- | ---: | --- |
| Default | `0x44AC8` | 53,884 | `9594925aec3d4e44ffdd86e4e64217e33633b60259e2f4b7fbda6075b796b327` |
| Optional N2 | `0x45448` | 53,852 | `bb6a4082e6ba68d438b07c2b502db96a64c444b2c51b1278f6b913c85de42917` |

## Superkey timing guards

Both builds retain the [compact Focus RAM margins](#compact-focus-replies). The default application ends at `0x44B88` with SHA256 `7072f927fda0f8bd56d7e755edf46258377f3e06a8b4fba21852623ae9971e83`. Optional N2 ends at `0x45508` with SHA256 `ca302f2ec6bf21507567c1bb71994717832d9af97c4f571e0ee38f64d4b2a30f`.

## Byte setters

Static RAM and the default application end match the [Superkey build](#superkey-timing-guards). Default SHA256 is `61382dc1eefdf574d69db9b746ec3f50ff85e40c5d8dc07db5b3c378d8bcbe37`. Optional N2 ends at `0x45510` with SHA256 `13098bf70efc582cba0b44be0af3cdf50db9fdbf693535610477be4245731055`.

## Reserved journal with the compact parser

Repeat the [settings memory replay](#settings-startup-in-reserved-ram) with `DEFY_SETTINGS_MEMORY=1`. Add `DEFY_SETTINGS_JOURNAL=1` to the two settings builds to include factory initialisation and a full save through 70 separate requests. Use one instruction per translation block for stack tracing.

| ARM component in bytes | Default | N2 |
| --- | ---: | ---: |
| USB object and normal run future | 432 + 15,480 | 436 + 15,504 |
| Replay USB object and shared run future | 440 + 1,364 | 444 + 1,392 |
| Compact parser inside the replay runtime | 14,288 | 14,288 |
| Runtime including parser, writer and phase | 22,544 | 22,544 |
| Controller and simulated journal | 12 + 16,388 | 12 + 16,388 |
| Estimated additional RAM replacing normal USB | 24,836 | 24,840 |
| Estimated remaining from 53,884 or 53,852 bytes | 29,048 | 29,012 |

Building a whole journal before placing it in a singleton used 41,440 stack bytes in the standalone example. Writing the erased model to a reserved slot first and seeding the primary in its own frame reduced this to 16,896 bytes for both variants. The single buffer writer startup used 16,944 bytes. The journal example left 37,320 bytes above its own static floor. Against the component estimates that startup peak would leave 12,152 or 12,116 bytes before other costs. No peripheral drivers run in this example. The component estimates exclude task layout, closure captures and interrupts. These figures cannot establish device stack safety.

## Direct decimal replies

Both [formatter builds](history/focus-timing.md#direct-decimal-replies) added 16 application bytes with unchanged page ceilings and static RAM. Default ends at `0x44B98` with SHA256 `3b81db6c11c9c16c7890d0e34800fea74e93a85048273955b035c537c4db2140`. Optional N2 ends at `0x45520` with SHA256 `64f7bc30ee268c3e048cdaff9c8155a2ccd78d66b91b301356e73ab0e68dcef6`.

## Fixed setting lookups

Resolving [fixed setting names](history/focus-timing.md#fixed-setting-lookups) at compile time saved 1,064 application bytes on both builds with no change to page ceilings or static RAM. Default ends at `0x44770` with SHA256 `15f82e96c7494cc303d30dcf4909d25cdd4ee3c77c7e27143cb045c3edc98d43`. Optional N2 ends at `0x450F8` with SHA256 `033d8fe80b826002be4528f1f158428a31d666984a804b5d1ee19876cf8f6147`.

### Numeric lighting mode guard

The [mode guard](lighting-stock.md#numeric-mode-narrowing) build ends at `0x449F0` by default and `0x45378` with N2. Static RAM leaves 53,884 and 53,852 bytes respectively below the initial stack pointer. Default application SHA256 is `b44eee0d3c109a120989c489bbe071108d925b560ba6fc475a64ef62de2ea1d8`. Optional N2 SHA256 is `ab261f3205bab7f55132db2d53652182f7dddabe72aab9d2f63da99b469a8d79`.

### Macro installation before acknowledgement

The [CDC change](history/focus-storage.md#macro-installation-before-acknowledgement) leaves the page ceilings and static RAM unchanged. Default ends at `0x44BF0` with 53,884 bytes above static RAM and SHA256 `40cf1ca2cce65ee82871263cc83d3c1df374e97a3488d4db58e62886f6e6b056`. Optional N2 ends at `0x454E0` with 53,852 bytes and SHA256 `d52a539d601256a1cd6f106f2d4ac94877962e0f652c944955a32bd15e2147a8`.

### Wired layer restoration during cancellation

[Layer restoration](history/focus-storage.md#layer-restoration-while-cdc-is-stalled) leaves the previous static RAM margins and flash page ceilings unchanged. Default ends at `0x44C38` with SHA256 `b4235db4977bc59799c0693d573fc1049c4b6f81bd411d46d1610a57198e4dc8`. N2 ends at `0x45520` with SHA256 `e87e62712b3cc57e0be78b01bee01f4bdf6f44913048e519bc21f9d948cc1094`.

### OneShot cancellation

The [OneShot change](history/focus-storage.md#oneshots-and-held-triggers-during-replacement) leaves the static RAM margins and page ceilings unchanged. Default ends at `0x44D88` with SHA256 `d72e89c598de93646e306e092ec6499582fec92917bf962e8ae7c2fb3c6aed9e`. N2 ends at `0x45668` with SHA256 `ca18bc1d4408c3e0c1e227fc3cae990c2079f1bd7c7824e39514c51cc62b20b1`.

## Refactor baseline

The [workspace refactor](../PLAN.md#architecture) moves code between crates without changing behaviour. Recorded on 19 December 2026 at `61efd15` before any move. The [image recorder](../tools/xtask/src/image.rs) reads the ELF program headers and sections. [The committed record](../tools/xtask/baseline/neuron.txt) holds the ordinary build. Compare after each phase.

```sh
cargo neuron
cargo xtask image compare target/thumbv7em-none-eabihf/release/dygma-defy-neuron-wireless tools/xtask/baseline/neuron.txt
```

| Build | Flash | Static RAM | `.text` bytes | Application SHA256 |
| --- | --- | --- | ---: | --- |
| `cargo neuron` at `61efd15` | `0x2E000..0x44D88` | `0x20009400..0x20012D84` | 86,080 | `d72e89c598de93646e306e092ec6499582fec92917bf962e8ae7c2fb3c6aed9e` |
| `first-save`, SPI and settings diagnostics, N2 reboot, ordinary workspace | `0x2E000..0x48668` | private | private | private |

On 23 December 2026 the [green status light](startup.md#clock-power-and-pin-configuration) increased the standard build from 71,216 to 71,288 bytes, with unchanged static RAM. Only the main task changed size. The hosted radio build grew from 145,048 to 145,072 bytes.

On 23 December 2026 the [standard image record](../tools/xtask/baseline/neuron.txt) was refreshed for the [core library rebuild](neuron-flash.md#firmware-size-checks). The same source built with precompiled core occupied 72,944 bytes. Rebuilding core reduced this to 71,216 bytes with unchanged static RAM. The manifest build and `cargo neuron` produced identical ELFs. LLVM and the project image exporter produced identical binaries.

On 20 December 2026 the record was refreshed twice for intended changes. Reading the factory layers, palette and color maps from `keyboard.toml` took the application from 83,112 to 83,512 bytes: the palette and two color maps are new data, since the lighting defaults were all zero before. The `WatchKeys` request and `Keys` event took it to 83,896 bytes. Neither image has run on hardware. Replacing the two gesture engines with `gestures` took it to 72,696 bytes and one tap-hold timing group to 72,280; neither has run on hardware.

Neither image contains `crates/`, `firmware/`, `/home/` or `.rs`. Panic locations are not retained, and a build from a separate worktree reproduced the record exactly, so source paths cannot change the image.

Crate names do change it. Renaming `defy-protocol` to `dygma-protocol` kept every size but changed the `.text` and `.rodata` digests, because symbol hashes and function order follow crate names. Image identity is therefore checked at function level against an ELF built from `2b83ed7`, the last commit before any crate moved:

```sh
git worktree add target/wt-base 3be676b
(cd target/wt-base && cargo build --locked --release --target thumbv7em-none-eabihf \
  --target-dir ../xtask/base-build -p dygma-neuron-wireless --features dygma-neuron-wireless/device)
cp target/xtask/base-build/thumbv7em-none-eabihf/release/dygma-neuron-wireless target/xtask/image/neuron-3be676b.elf
cargo xtask image functions target/xtask/image/neuron-3be676b.elf target/thumbv7em-none-eabihf/release/dygma-defy-neuron-wireless
```

The [function comparison](../tools/xtask/src/functions.rs) normalises legacy and v0 mangled names, strips crate hashes and back references and applies [the rename table](../tools/xtask/renames.tsv). It requires every function to exist with the same size and the same bytes after masking Thumb call offsets, literal words and adjacent MOVW and MOVT pairs that hold flash or RAM addresses. ARM mapping symbols separate code from literal pools. A first save build compared against the ordinary baseline reported 25 added, 2 removed, 12 resized and 41 changed functions, so the check discriminates. `cargo xtask image compare` against the record now requires matching ranges, sizes and stack pointer, and reports digest changes. `--exact` restores full digest identity.

**Splitting a crate changes code generation.** Moving the key engine out of `defy-core` shrank the ordinary image by 112 bytes. Three functions changed size: the main task by minus 88, `Settings::command` by plus 10 and `apply_settings` by plus 2. Another dozen kept their size but load addresses through separate MOVW and MOVT instructions or literal offsets. Rust's MIR inliner works within a crate, so crate boundaries alter inlining even when the source is unchanged. Function identity therefore holds only for renames and moves within a crate. After a split the evidence is the unchanged host test count, every QEMU suite reproducing its pass lines and case counts, and a review of each function that changed size. The reviewed persistence image no longer matches a rebuild, so any future install needs a fresh review of the rebuilt candidate. Re-baseline the function ELF after each verified split and reset the rename table. The current function baseline and the committed record come from `3be676b`. Rebuild that ELF with the worktree commands above using `3be676b` if `target/` was cleaned. After the engine split all 37 other suite invocations reproduced their pass lines. The RC reboot and persistence candidate runs stop at their reviewed digest guards, which is expected because they pin historical images. Run them from the commit that produced each archived image.

Moving the connection model into `dygma-connection` changed the ordinary image digests only. All 241 functions matched `3be676b` apart from call offsets and address literals, because the device build does not link the model and crate identities still reorder symbols. The `rf-samples` replay now calls the battery sample helpers across a crate boundary. With fat LTO two of its ten figures moved by one guest instruction: three extra samples average 61 instead of 62, and fifteen peak at 291 instead of 292.

The USB runtime then moved into `usb-composite`. Boards now reach loader entry, the first save, the settings page scan, key confirmation timing and the SPI sampler through a `Platform` trait, implemented for the Defy by `Neuron` in the board crate. The ordinary image keeps every range and size. Most of its functions changed only their crate name, which the [rename table](../tools/xtask/renames.tsv) maps. Generic instantiations over `Neuron` cannot be paired by name. The main task grew by 12 bytes and the linker added `__aeabi_memclr8`. All 38 suite invocations passed on 20 December 2026. Plain rearm still fails at the known `retry.rs:325`. Pass lines matched, apart from timing and temporary paths. The later edit and mode journal runs kept every poll count and peak position. Each peak fell by one to three guest instructions and totals by about 0.04 percent.

`split-matrix` now joins the two half bitmaps through a per board column mapping, and the Defy `Matrix` wraps it with the mirrored right half. The main task shrank by 6 bytes against an ELF built from `78086f6` and every other function matched. Nine scan, bridge, journal, alarm and DMA suites reproduced their pass lines, including the journal timing lines.

**Focus removal, phase 1.** `focus_protocol::Model` now holds the configuration that `Focus` used to own: settings, keymap, transparency, aliases, keyscan and pending engine changes. It applies them to the engine and offers typed, strictly validated setters that the HID protocol will use. Host tests check that the typed setters leave the same model state as the matching Focus commands. The ordinary image grew by 18 bytes. Against `fdd0f09`, six functions changed in presence or size, mostly because `remap_step` moved onto `Model`. `Focus` grew by 8 bytes for two bookkeeping fields. Every parallel suite passed. Journal peaks moved by up to 18 guest instructions, with poll counts and peak positions unchanged.

**Focus removal, phase 2.** The ordinary image gained 8 bytes of flash and 240 bytes of RAM for the layer names in `Model`. The persistence build replaces the pinned first save with the [settings store](settings-store.md) and no longer embeds a profile pin. Every parallel suite passed after the alarm first save cases were rewritten for the store.

**Focus removal, phase 3.** The [configuration interface](config-protocol.md) adds about 8 KiB of flash and 2.5 KiB of RAM to the ordinary image. Journal replay peaks rose by up to 56 guest instructions with poll counts unchanged.

**Focus removal, phase 5.** Focus, the CDC interface, Layer Lens report 5, the stock page migration and the stock image codec are gone. `focus-protocol` became `keyboard-settings`. The [record](../tools/xtask/baseline/neuron.txt) was refreshed on 20 December 2026 because the behaviour changed on purpose. The ordinary image fell from 102,248 to 82,776 bytes: `.text` from 94,652 to 78,504 and `.rodata` from 6,592 to 3,268. Flash now ends at `0x42358` and static RAM at `0x2001201C`, about 6 KiB less. Configuration edits now apply before their reply, a half received request no longer survives a USB reset and queued events are cleared on reconnect. The 14 remaining parallel suites passed, and plain rearm no longer fails at `retry.rs:325`. The function baseline at `3be676b` no longer applies; compare future refactors against this commit.

**Identity and layer names.** `Describe` now carries vendor, model, board and firmware version from the board `Platform`, and layer names shrank from 24 to 12 bytes. The ordinary image grew by 336 bytes to end at `0x424A8`, and static RAM fell by 88 bytes to `0x20011FC4`. The record was refreshed on 20 December 2026.

The first save build embeds the private profile pin. Its record stays under `target/xtask/image/` with `DEFY_SETTINGS_PIN` exported. It differs from the reviewed persistence image because the reviewed image also carries the patched RC clock startup from the scratch workspace.

The reference run of every documented shell suite before conversion is stored under `target/xtask/reference/` with a status summary and the extracted pass lines. Each Cargo replacement must reproduce those pass lines and case counts.

| Suites | Invocations | Result |
| --- | ---: | --- |
| Connection run, template, five replay modes and samples | 9 | passed |
| Rearm registration, with and without SPI diagnostics | 2 | passed |
| Rearm plain, stack trace and expiry trace | 3 | failed at `examples/rearm/retry.rs:325`, also at `61efd15` before the refactor |
| Journal and volume variants | 14 | passed |
| Trial plain, historical, candidate, RC reboot and persistence | 5 | passed, the persistence rebuild matched the reviewed digest |
| RC startup, four alarm variants | 5 | passed, 288 RC cases, 42, 14 and 22 alarm cases |
| CDC DMA at 8 and 64 failed reads, both sockets first | 4 | passed |

Phase 2 replaced the 80 `target_os` gates in `defy-core` with a `host-model` feature. The ordinary image stayed identical and the connection, journal, volume, registration, historical trial and alarm suites reproduced their pass lines apart from timings. A plain host build of `defy-core` now compiles the device subset, 148 unit tests run without the host model and 255 with it.

The first attempt at the candidate, RC and alarm suites failed because their scratch copy lists omitted the new `tools/xtask` member. Both copy lists now include it. The rearm retry failure predates this work and needs a separate bisect before its harness is converted.
