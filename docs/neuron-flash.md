# Wireless Neuron flashing tool

**Experimental.** The [fourth trial](physical-recovery.md#fourth-wired-rust-trial) passed wired typing and a volatile settings restore. The [first wired Rust trial](physical-recovery.md#first-wired-rust-trial) reached USB and restored settings, but neither half registered and software reboot failed. The [physical stock rollback](physical-recovery.md#first-physical-stock-rollback) succeeded. Do not reinstall the failed first trial. Review the [recovery checklist](recovery.md#approval-and-rollback-checklist) before another operation.

**Historical framing verified offline.** The [published N2 loader](n2-bootloader.md#usb-and-acknowledgements) queues five byte responses. The Rust client now checks the entire frame. The installed loader matched historical code and MBR comparisons. The installed loader also acknowledged a sized application erase, writes, payload CRC and start during the first trial.

## Settings backup and restore

The Rust firmware is configured over its [HID configuration interface](config-protocol.md) through [these commands](../tools/neuron-inspect/src/hid.rs). Files are versioned [settings records](settings-store.md), not Bazecor exports. Without `--device`, each command only lists matching `/dev/hidraw*` nodes.

```sh
cargo flash-neuron --identify --device /dev/hidrawN
cargo flash-neuron --backup settings.record --device /dev/hidrawN
cargo flash-neuron --restore settings.record
cargo flash-neuron --restore settings.record --device /dev/hidrawN --confirm-restore
cargo flash-neuron --save --device /dev/hidrawN --confirm-save
```

* Identify prints the firmware version, geometry, layer count and scalar count from `Describe`.
* Backup reads every table, scalar, the lighting mode and the layer names, and writes a new owner only file.
* Restore without a device previews the record. With `--confirm-restore` it writes the whole model, reads it back and requires an identical record. Settings are live but not saved.
* Save asks the keyboard to write the record to its own pages and waits for the verified result.

Keep records private. They can contain sensitive macros. Restore and save need separate approval on hardware.

## Software bootloader entry

The Rust firmware enters the loader over the configuration interface. The stock 2.6.0 firmware still needs the Focus [stock entry client](../tools/neuron-inspect/src/entry.rs). Previews do not open devices or ports.

```sh
cargo flash-neuron --enter-bootloader
cargo flash-neuron --enter-bootloader --device /dev/hidrawN --confirm-request-page
cargo flash-neuron --enter-bootloader stock
```

**Live entry can change flash even without an upload.** All paths require separate approval.

| Profile | Required acknowledgement | Behaviour |
| --- | --- | --- |
| Rust | `--confirm-request-page` | Sends `Loader(Arm)`, prompts for a fresh press of the top left key on the left half within 30 seconds, polls `Loader(Status)` and sends `Loader(Confirm)` once the key confirmed it. The [final request page](n2-reboot.md) can be erased and rewritten. Builds without `n2-reboot` report unavailable. |
| Stock | `--confirm-settings-erase` | Needs `--port` with an explicit Linux application tty. Checks Defy Wireless, package 2.6.0 and Neuron 2.2.1. Sends `upgrade.start` once, resetting both halves. Waits for an empty response, then polls `upgrade.isReady` up to 100 times within a 30 second window. Press the top left key when prompted. `upgrade.neuron` then requests erasure of both settings pages before reboot. Back up settings with Bazecor first. |

The stock client requires `35ef:0012` with the stock descriptors and CDC interface, and two stable observations of a fresh `35ef:0013` device with the 93 captured descriptor bytes on the same physical port within ten seconds. The Rust path stops after the keyboard reports `Entering`; confirm the loader with `--identify-crc` before any other step. No automatic retry, upload or exit follows. Software entry depends on working application USB and cannot replace [physical recovery](physical-recovery.md).

### Entry replay

The [extended rehearsal](#offline-trial-rehearsal) captures the actual host command bytes from simulated replies. The [QEMU guest](../qemu/trial-guest/src/bin/startup/button/software.rs) checks the three stock identification queries and dispatches the remaining lines through the pinned upgrade handler. It checks the stock readiness strings and separator with responding and missing halves. The [alarm suite](harness.md) covers HID loader entry with and without key confirmation. A separate host guard test supplies the verified request page for [N2 entry and reset](n2-reboot.md#software-entry-in-qemu). Serial fragmentation, rejected replies, timeouts and USB reattachment use host mocks and synthetic sysfs. [Stock entry and return](physical-recovery.md#stock-software-entry-over-usb) passed once on hardware. The [Rust reboot request](physical-recovery.md#first-wired-rust-trial) failed to enumerate N2.

## CRC identification

Run `cargo flash-neuron --identify-crc` to preview the comparisons offline. This needs no firmware files or serial port.

**Adding `--port <bootloader-port>` enables live serial access.** See the [live comparison](physical-recovery.md#live-crc-identification) on the owner’s unit. The [identification mode](../tools/neuron-inspect/src/identify.rs) requires an already running loader and checks the named USB port for `35ef:0013` before and after opening it. It cannot request bootloader entry, erase, upload, start or automatically retry. Loader entry itself can write flash.

The only permitted requests are four fixed CRC32 comparisons in this order.

| Range | Expected data |
| --- | --- |
| `0x77000..0x7DF54` | Historical N2 code with CRC32 `080F9450` |
| Four bytes at `0xFF8` | Little endian `0x75000`, then `0x77000`, then `0xFFFFFFFF` |

Each comparison requires a complete `ACK\r\n` or `ERR\r\n` within two seconds. An error reply leaves that match unconfirmed. Unexpected data, missing replies and contradictory pointer matches stop the session. A live run succeeds only if both the code and the unique upper pointer match. An erased MBR word leaves UICR unresolved. [Historical replay](n2-bootloader.md#identifying-historical-code-by-crc32) demonstrates why neither result authenticates the installed loader. No result grants write approval.

## Stock CRC check

Preview the [six stock comparisons](../tools/neuron-inspect/src/guarded.rs) offline using the [pinned input paths](#offline-plans).

```sh
cargo flash-neuron --check-stock-crc "$release" "$radio"
```

Only with separate approval, adding `--port <bootloader-port>` runs the trial preflight on an already connected N2 loader. The command accepts no write option, candidate or custom CRC fields. It checks USB continuity and stops after the historical code, three MBR values, RF prefix and stock application comparisons. It cannot enter or exit the loader. [Software entry](#software-bootloader-entry) can erase settings independently. [The live check](physical-recovery.md#live-rf-and-application-crc-checks) passed on stock. Results are never cached for writes.

## Second wired trial with SPI diagnostics

**Completed.** The [hardware evidence](physical-recovery.md#second-wired-rust-trial) shows neither half registered. Stock was restored. Keep this build for offline reproduction only.

**Purpose.** Capture the first failing step if the [first trial](physical-recovery.md#first-wired-rust-trial) repeats. Expect a possible loss of typing on both halves. The candidate adds counters and readback only. It still adopts the running LF clock, leaves P0.28 and P0.29 as inputs and uses the same protocol. The [reset and clock experiment](spis-timing.md#internal-rc-and-reset-experiment) remains in QEMU. We have no measurement of clock ownership, the reset circuitry or the actual bus activity. Forcing a switch would destroy the initial evidence and could stop an existing clock user.

Run the current offline diagnostics in the development shell with a private backup. The trial below omits software reboot. Both failed images are rejected by the guarded installer. Use the [third trial](#third-wired-trial-with-internal-rc) for the current pinned build.

```sh
cargo xtask rearm --registration --spi-diagnostics
DYGMA_BACKUP=/private/path/export.json cargo xtask trial --historical --candidate --spi-diagnostics
cargo flash-neuron --diagnose-spi
```

The retired format 1 application occupied 97,032 bytes from `0x2E000` to `0x45B08` exclusive. Static allocation leaves 53,800 bytes below initial SP. This is not a measured stack margin. N2's modelled final extra word ends at `0x45B0C`. The guarded erase still covers 24 pages. Rehearsal covered both loader limits, 48 interrupted installs and 74 interrupted restores at each limit, 216 clock cases and 43 settings. The registration guest uses the instrumented SPI and controller code with injected events. It checks the original 417 cases and 32 new fault cases. The separate Focus and host tests cover response formatting and fragmented input. These tests do not measure hardware timing.

### Capturing evidence after separate authorisation

1. Confirm alternate input, both wired halves, Bazecor closed, physical button access and permission for stock entry, application install and contingency recovery. Refresh and verify the stock backup before entry. Stock software entry erases settings. Pairing is outside the backup. Use the [guarded previews](#guarded-trial-and-stock-rollback) and require fresh CRC checks on the upload connection. Stop on a mismatch.
2. Once Rust enumerates, read diagnostics **before restoring anything**. With explicit live approval, add `--port <Rust-application-port>` to the diagnostic preview above. The [reader](https://github.com/mbwilding/keyboard/blob/0bbc045/tools/neuron-inspect/src/spi.rs) checks Embassy USB identity twice and queries only hardware version, firmware version, `hardware.spi` and both current side IDs. For format 2 the reader automatically repeats the snapshot after two seconds. Keep the results local. No keys or key payloads are logged.
3. Check for IDs 1 and 2 and typing from each half. If either fails, keep the evidence and prioritise the approved stock rollback. Restoring settings cannot correct missing SPI traffic. If both work, restore the verified backup to RAM, verify again and retest typing, lighting and layout. Rust remains wired only and loses the settings on power loss.
4. Plan for [physical recovery](physical-recovery.md#first-physical-stock-rollback). Rust software entry stalled in the first trial. Do not depend on it. Recovery from an interrupted erase is unproven. No live authorisation carries over from a previous trial.

### Reading the snapshot

The optional `spi-diagnostics` feature adds a read only Focus extension outside stock help and backup lists. The reply starts with the format number (1 or 2), LFCLKSRC, LFCLKSRCCOPY, LFCLKSTAT source plus 256 when running, LFCLKRUN and a reset high mask for pins 28 and 29. Clock and initial pin samples come after HAL and socket setup. Source 0 is RC and 1 is crystal. They cannot prove actual pin ownership.

Each socket then reports eleven unsigned words in [snapshot order](../crates/dygma-split-link/src/diagnostics.rs). These original counters saturate at 65535. Reads are individually atomic and may span transfers. The interrupt timestamp wraps every 65,536 ms. Socket order need not match hand order.

Format 1 ends here. [Format 2](../crates/dygma-device/src/diagnostic_wire.rs) appends 26 unsigned 32 bit values as pairs of decimal words, low word first, for 80 words overall.

1. The [live sample](../keyboards/dygma/defy/neuron-wireless/src/diagnostics.rs) contains RTC1 COUNTER, PRESCALER, LFCLKSRC, LFCLKSRCCOPY, raw LFCLKSTAT (running is bit 16), LFCLKRUN request, completed housekeeping passes and RTC1 COUNTER at the last completion. Focus samples the registers on request even if the housekeeping timer has stopped.
2. Each socket contributes nine counts of RX DMA lengths in bytes, in order of 0, 1, 2, 34, 66, 98, 130, other valid lengths and invalid DMA. These are END events, regardless of subsequent packet acceptance. The histogram and pass counts wrap at 32 bits. The RTC1 counter wraps at 24 bits.
3. The reader reports changes between samples and bounds the sample interval using the host monotonic clock. The minimum spans the gap between transactions and the maximum includes both transactions. With a stable prescaler and running clock, expect roughly 32768 / (PRESCALER + 1) ticks per second. Avoid comparing across resets or multiple wraps. See the [QEMU checks](spis-timing.md#live-clock-and-transfer-diagnostics).

| Observation | Interpretation |
| --- | --- |
| Arm 0, 1 or 2 | No first RELEASE yet, already owned the semaphore, or armed after an ACQUIRED interrupt |
| Completed transfers, first and latest RX length, invalid DMA count | Zero completions can mean no clocks or a missing interrupt. A length of 65535 marks an invalid or overflowed transfer |
| Rejected slots, first side ID, ever connected | Slot parsing or dispatch failures include CRC errors. First ID survives a later disconnect. An ID can precede CONNECTED |
| Idle timeouts and last completion time | Distinguish prior activity from a silent socket. A timeout can also follow status polls without a known side |
| Latest register sample | Bits 0 and 1 encode SEMSTAT, bit 2 ACQUIRED, bit 3 END and bit 4 reset high. Housekeeping samples can miss short events |

## Third wired trial with internal RC

**[Hardware trial passed](physical-recovery.md#third-wired-rust-trial) on 19 December 2026. No remaining live authorisation.** The application from `d771d04` tests the [clock takeover](startup.md#internal-rc-trial-guards) with format 2 diagnostics. It retains both reset pins as inputs. Its clock checks can stop the application before USB, so plan on the internal button for recovery. A busy or unobserved peripheral, failure to release XL1 or XL2, or an unrelated half startup problem could still prevent typing.

Rebuild and rehearse offline from the root with a private backup.

```sh
DYGMA_BACKUP=/private/path/export.json cargo xtask trial --historical --candidate --rc-trial --n2-reboot --spi-diagnostics
cargo xtask alarm
cargo xtask rearm --registration --spi-diagnostics
```

The reviewed 98,104 byte application ends at `0x45F38` exclusive. The final extra word ends at `0x45F3C`, leaving 196 bytes inside the requested 24 pages. Static allocation leaves 53,712 bytes below initial SP, with peak stack use unmeasured. The historical rehearsal checked CRC, installation and stock restoration with 48 interrupted installs and 74 interrupted restores at each of two limits. The 43 setting backup passed offline replay and emulated CDC restore. This gives no evidence of actual USB enumeration, SPI registration or storage persistence with this candidate.

Before any live operation, obtain fresh approval for installation, physical recovery and rollback. Confirm alternate input, physical access, both halves wired, Bazecor closed and a fresh verified stock backup. Stock software entry erases settings. Apply the [same connection checks](#guarded-trial-and-stock-rollback). Read [diagnostics before restore](#capturing-evidence-after-separate-authorisation). Expect RC source, copy and active source all zero, running and requested both one, PRESCALER zero, roughly 65,536 ticks in two seconds and increasing housekeeping passes. Require both side IDs and actual typing on both halves before loading the backup into volatile RAM. If unavailable, preserve evidence and follow the approved physical rollback procedure. Do not rely on Rust software entry. Hardware erase and interrupted recovery remain uncertain.

## Settings page diagnostic

Run `cargo flash-neuron --diagnose-settings` for an offline preview. The optional `--port <Rust-application-port>` selects a live read on a separately authorised diagnostic build. The reader checks USB identity and the Rust prototype version before requesting `hardware.settingsPages`. Missing, malformed, unknown or failed responses are inconclusive. An occupied page is a valid observation and blocks first provisioning.

The [snapshot](history/focus-storage.md#read-only-settings-page-diagnostic) reports the state at boot. Bootloader entry or an intervening update could already have changed the pages. The [fourth wired trial](physical-recovery.md#fourth-wired-rust-trial) returned two blank pages on two boots. The guarded settings upgrade requires the previous RC build as its source.

To rehearse the diagnostic candidate offline, add `SETTINGS_DIAGNOSTICS=1` to the RC trial command above. Keep the existing clock and SPI options. Run `cargo xtask alarm` separately to test diagnostic replies.

The offline RC build `b9bce5ef9bad43994af219579c1c36bb537d182ae637f3558d19bfa0d7420a8a` occupies 99,248 bytes through `0x463b0` exclusive. The requested 25 pages end at `0x47000`. QEMU passed 288 RC cases and simulated installation and rollback at both limits, including 50 install interruptions and 74 rollback interruptions per limit. The rehearsal requires the archived third trial ELF in its original candidate directory. It verifies the extracted SHA256 and checks the installed application CRC request against those bytes. QEMU seeds that image before the upgrade and each interrupted installation. The host rollback model separately starts from stock.

## Persistence upgrade in QEMU

The rehearsal starts from the archived [fourth trial](physical-recovery.md#fourth-wired-rust-trial) application. The test reads the archived ELF, verifies the extracted payload SHA256 and checks the CRC request against its 99,248 bytes. It does not query the keyboard. The test guard requires the historical loader, upper pointer, preserved RF prefix and fourth trial application. Stock rollback omits the application comparison so it can replace a damaged application.

First build and inspect the [private RC image](history/focus-storage.md#first-save-with-embassy-nvmc). Keep the backup, profile pin, application digest and ELF private. Set `REVIEW_SHA256` to the application SHA256 from the independent inspection. Leave `DYGMA_BACKUP` and `DEFY_SETTINGS_PIN` exported. The rehearsal rebuilds the application, checks the digest, regenerates the profile from the backup and compares the pin. It uses a private temporary directory in memory for the profile pages.

```sh
cargo xtask trial --historical --candidate --rc-trial --n2-reboot --spi-diagnostics --settings-diagnostics --first-save --review-sha256 "$REVIEW_SHA256"
```

All transfers start at `0x2e000`. Bounds are exclusive. The historical loader programmes one existing word beyond each aligned chunk.

| Application | Bytes | Erase pages | Erase end | Last write end |
| --- | ---: | ---: | --- | --- |
| Fourth trial source | 99,248 | 25 | `0x47000` | `0x463b4` |
| First save with key confirmation | 108,984 | 27 | `0x49000` | `0x489bc` |
| Stock 2.6.0 | 149,336 | 37 | `0x53000` | `0x5275c` |

The [guest](../qemu/trial-guest/src/bin/startup/pages/rollback.rs) applies each prefix of the loader's erase and programme callbacks to RAM. It checks programmed data, erased padding and untouched bytes. The historical parser compares the target CRC before each recovery. The final short write of each transfer is a complete image control.

| Transfer at each erase limit | Erase stops | Write stops up to 128 bytes apart | Total |
| --- | ---: | ---: | ---: |
| Fourth trial to persistence with blank pages | 27 | 852 | 879 |
| Persistence to stock with blank pages | 37 | 1,167 | 1,204 |
| Persistence to stock with saved profile | 37 | 1,167 | 1,204 |

Across both limits the target CRC rejected 6,568 incomplete images and accepted six complete images. All 6,574 states recovered through the full stock command stream, including a fresh sized erase, CRC and start command. The guest compared every word from address 4 through the end of flash against the expected stock snapshot, including RF, padding, loader and the two settings pages. Address zero belongs to the QEMU harness.

The historical limit uses `0x75000..0x77000` for settings. The lower simulation uses `0x73000..0x75000` with the same historical loader code and adjusted bounds. The persistence firmware only enables saving on the verified upper layout. The saved case seeds the profile bytes separately from the [asynchronous save tests](history/focus-storage.md#first-save-with-embassy-nvmc).

**Recovery assumes the loader can be entered again.** The guest resets the parser and replays commands. Physical interruption within an NVMC operation, USB reattachment and stock behaviour after boot remain unverified. The [guarded persistence installer](#guarded-persistence-installer) now carries the same guard in production. The guarded settings installer still rejects this image.

## Return to stock with Bazecor

Use desktop Bazecor and the original N2 bootloader for the **Defy Wireless Neuron**. Both Configurator builds leave stock recovery to Bazecor. The custom Neuron uses HID and does not implement the Focus flasher. We [observed physical recovery](physical-recovery.md#observed-usb-cycle) on this controller. The full restore from custom halves has only been [rehearsed offline](defy-halves.md#restoring-stock-with-bazecor).

1. Keep another input device available. Back up the current layout and keep any original Bazecor backup separately. Restoring stock can erase settings and Bazecor cannot import the Configurator record.
2. Close the Configurator. Disconnect other Dygma keyboards, switch wireless off on both halves and cable them to the Neuron.
3. Follow [Dygma’s recovery instructions](https://support.dygma.com/hc/en-us/articles/22654356564893-How-can-I-reset-my-Dygma-Keyboard) for the internal Neuron button. This may require opening the Neuron. Confirm that desktop Bazecor detects the [Defy Wireless bootloader](https://github.com/Dygmalab/Bazecor/blob/v1.13.0/src/api/hardware-dygma-defy-wireless/index.ts#L81-L97) (`35ef:0013`).
4. Restore the official controller firmware in Bazecor. This first pass skips the halves.
5. After the stock Neuron reconnects, run the official update again with both halves cabled. Follow the confirmation prompts and keep power connected. The stock controller can now reset each half and address its original loader over I2C. Check typing on both halves before restoring a Bazecor backup.

The original bootloaders and working cables are essential. The Neuron button only recovers the controller. See the [interrupted restore limitation](defy-halves.md#restoring-stock-with-bazecor) before considering any change to the halves.

## Installing from the Configurator

The Configurator's Firmware Update page installs an application image chosen from disk. The loader exchanges live in the `neuron-loader` crate as a script with no I/O, and a host test proves it sends byte for byte what the guarded installer sends. The desktop build finds the loader's tty by its USB identity; the browser build asks for it through Web Serial, which needs Chrome or Edge.

```sh
cargo xtask image bin <application.elf> <output.bin>
```

| Step | Check |
| --- | --- |
| Choose image | whole words, a stack pointer in RAM, a Thumb reset address inside the image, an end below `0x6E000` |
| Install | the keyboard identifies as `dygma defy` on `neuron-wireless` over HID; any version of this firmware is accepted |
| Loader entry | `Loader(Arm)`, the top left key, `Loader(Confirm)`, as the command line does |
| Before erase | historical N2 at `0x77000`, the MBR pointer and the radio host's CRC32 all match |
| Erase | the image's own pages only, never the settings slots or stock pages |
| Before start | the loader's CRC32 of the written image matches |
| Afterwards | the keyboard reconnects and its settings record is compared with the one taken before |

The app does not check which build is installed and cannot tell whether an image includes loader entry by key; an image without it leaves the internal button as the only way back into the loader. Setting `CONFIGURATOR_FIRMWARE` to a path preloads the image on the desktop.

**First install on 20 December 2026.** The desktop app reinstalled the image already on the keyboard (CRC32 `a14167c5`) with the owner's approval. Key entry, the checks, erase, write, CRC32 and start all passed, the app reconnected and reported the settings unchanged, and an independent backup matched the one from before byte for byte. The owner then ran the same install from the Pages build in Chrome over WebHID and Web Serial; it passed and an independent backup again matched. The loader is a separate USB device, so the browser asks for its serial port on the first install; later installs reuse the allowed port, and the keyboard is reopened without the chooser.

## Guarded stock capture

This temporary Neuron application can read the [stock half applications](defy-halves.md#usb-stock-capture). It contains no half flash writer. Use it only with both halves on cables and access to the Neuron recovery button. The controller must already run the [sixth HID build](#guarded-hid-upgrade). The capture build waits ten seconds for the host on every start before normal keyboard operation. Opening a port alone does not start a capture.

| Direction | Required source CRC32 | Target CRC32 | Target bytes | Erase range |
| --- | --- | --- | ---: | --- |
| `--guarded-capture-install` | `d54abd9a` | `48ce1e26` | 95,952 | `0x2E000..0x46000` |
| `--guarded-capture-return` | `48ce1e26` | `d54abd9a` | 85,168 | `0x2E000..0x43000` |

Both directions require the historical N2 CRC, the unique MBR pointer to `0x77000`, the RF prefix, the expected application CRC at its exact length and the target application SHA256. The application erases exclude the settings pages. Returning to the shorter image leaves the remaining diagnostic pages outside the running application. The controller recovery button does not recover either half.

### Offline preparation

Use the committed firmware sources. The rehearsal needs the private Bazecor export, the local releases and the archived sixth HID ELF. The capture digest was reproduced with the RF changes in `8231e1b`. The final two commands preview the exact files without opening USB. A different image or an absent return archive must be resolved before a hardware test.

```sh
DYGMA_BACKUP=/private/path/export.json cargo xtask trial --historical --candidate --rc-trial \
  --n2-reboot --spi-diagnostics --settings-diagnostics --first-save --upgrade --half-capture
cargo build --locked --release -p neuron-inspect --features flash,half-capture --bin half-capture --bin neuron-flash
release='official/Firmware-release/Defy/Wireless Neuron/2.6.0'
radio=official/NeuronWireless_defy/libraries/rf_host_device/rf_host_device/bin/rf_host_device.hex
capture=8404b7c3baf3bfab4c5156e273a8a2bc07a2cfe6d8b2214edd63dec55f6a1dd1
normal=739392db64b524c3efb6a3435e7d59b664500fb80ddd9506e033f45beede16ca
cargo flash-neuron --guarded-capture-install "$release/Wireless_neuron.hex" "$radio" "target/trial-candidate/$capture/neuron-wireless.elf"
cargo flash-neuron --guarded-capture-return "$release/Wireless_neuron.hex" "$radio" "target/trial-candidate/$normal/neuron-wireless.elf"
```

On 21 December 2026 the historical loader simulation passed twice at both erase limits. Each limit covered 774 capture install states, 687 return states and 1,204 stock rollback states, each with blank and patterned settings. It replayed stock recovery over all 5,330 states, checking the flash from address 4 through the end, including both settings slots at `0x6F000..0x75000` and stock pages below the selected limit. Damaged RF or source images failed the upgrade guards. Swapping the target files failed both previews. The 288 startup cases stop at or before USB setup. They do not test physical reset timing, capture or typing.

### Physical trial sequence

1. With the owner's approval, identify the controller and [back up its settings](#settings-backup-and-restore) to a fresh private file. Close other clients. Check for unsaved changes before resetting.
2. Use the [HID entry procedure](#guarded-hid-upgrade) with the top left key. Use the capture install direction above with `--write`, the newly identified N2 port and `"$capture"`. First let the diagnostic window expire. Verify HID, typing and the settings bytes before requesting a capture.
3. For a capture, start `target/release/half-capture "$release/keyscanner.bin" /private/path/new-directory` before restarting the Neuron. The receiver waits up to 45 seconds for a single matching device. Both halves will reset. Expect up to 90 seconds per side. Check the two files with the [offline checker](defy-halves.md#stock-backup-preparation). A failed capture does not authorise a write.
4. Once HID returns, identify and back up again. Return through HID entry and the capture return direction with `--write`, the newly identified N2 port and `"$normal"`. Check the settings byte for byte, test typing and power cycle. A failed source guard must be investigated. After an interrupted transfer, the guarded return requires an intact capture image. Only the separate stock rollback was rehearsed for arbitrary partial images.

## Guarded HID upgrade

`--guarded-upgrade` replaces the installed HID build with the current one. Neither image holds private data, so both are pinned in the [installer](../tools/neuron-inspect/src/guarded.rs). Earlier directions, from the persistence build to the first HID build and from that to the second, are recorded below and in the history of this file.

| Item | Value |
| --- | --- |
| Source required before erase | fifth HID build `C0002e000,00014878,0019b822#` |
| Candidate | `0x2E000..0x42CB0`, 85,168 bytes, CRC32 `d54abd9a` |
| Candidate SHA256 | `739392db64b524c3efb6a3435e7d59b664500fb80ddd9506e033f45beede16ca` |
| Erase | `0x2E000..0x43000`, refused above `0x49000` |
| Features | first save, key confirmation, N2 reboot, SPI and settings diagnostics, patched internal RC startup |
| Changes | Earlier letter releases during pending gestures and battery events. No half probe. |

Build and rehearse it with the fifth HID build archived as the installed image:

```sh
DYGMA_BACKUP=/private/path/export.json cargo xtask trial --historical --candidate --rc-trial --n2-reboot --spi-diagnostics \
  --settings-diagnostics --first-save --upgrade
```

The rehearsal seeds the installed build and occupied stock pages, checks the guard prefix with damaged application and RF controls, installs the candidate through historical N2 at both erase limits and interrupts it at 687 install states, then replays stock rollback over 1,204 states with blank and saved settings, 3,095 in all. The candidate is archived under `target/trial-candidate/<sha256>/`.

```sh
cargo flash-neuron --enter-bootloader --device /dev/hidrawN --confirm-request-page
cargo flash-neuron --guarded-upgrade <release.hex> <radio.hex> target/trial-candidate/<sha256>/neuron-wireless.elf \
  --write <bootloader-port> 739392db64b524c3efb6a3435e7d59b664500fb80ddd9506e033f45beede16ca
cargo flash-neuron --identify --device /dev/hidrawN
```

The loader port can differ from any earlier one; list `/dev/serial/by-id` first. Every step needs separate approval on hardware.

**Sixth HID build installed on 20 December 2026.** The first arm returned Unavailable. The second reached N2. The loader verified the application CRC32 and acknowledged start. USB enumeration was delayed. The controller returned as Dygma Defy with settings Loaded. All 7,852 bytes matched the backup and the attached Configurator test passed. Typing remains to be confirmed.

**Fifth HID build installed on 20 December 2026.** Rebuilding `c9aeeed` reproduced the installed application digest. The owner tapped the top left key and N2 acknowledged the upgrade CRC32 and start. The Defy returned as Dygma Defy with settings `Loaded`. The Configurator read all ten layers and the 7,852 byte backup matched the one from before the upgrade exactly.

**Fourth HID build installed on 20 December 2026.** With the owner's approval and the owner at the keyboard. A backup was taken first with the client built from the commit that matched the installed 35 scalars, because the current client cannot build a record from the older firmware. HID loader entry with the top left key worked first time, the loader came up on `ttyACM0`, the guard matched the third HID build and the loader acknowledged CRC32 and start. The firmware identified with 31 scalars and settings `Loaded`, the key maps having loaded from the old record with its scalars skipped. The backup, converted with the `convert-record` example and with auto shift turned off at the owner's request, was restored, verified by readback and saved; a fresh backup matched the restored 7,852 byte record byte for byte and the firmware reported `Saved`. Not yet done: an unplugged power cycle and the owner's typing trial of tap-hold keys.

**Third HID build installed on 20 December 2026.** HID loader entry with the top left key worked first time, the guard matched the second HID build and the loader acknowledged CRC32 and start on `ttyACM0`. The firmware reported settings `Loaded` and a backup matched the one taken just before the flash byte for byte; the record format did not change. The desktop Configurator then opened its Live tab against the keyboard without a rejection.

**Second HID build installed on 20 December 2026.** HID loader entry with the top left key worked first time, the guard matched the first HID build and the loader acknowledged CRC32 and start. `--identify` then reported settings `Failed`: shrinking layer names lowered `MAX_RECORD` below the 7,980 byte record saved by the previous build, so the store refused it and the keyboard served defaults. Nothing was overwritten. Restoring the private record over HID and saving it in the new 7,860 byte form fixed it. Any change that shrinks `MAX_RECORD` needs a restore and save after install, and the rehearsal does not yet load a record saved by the previous build. After an unplugged power cycle the firmware reported `Loaded` and every section matched the private record.

### Hardware install on 20 December 2026

Keyed persistence entry reached N2 on the second attempt; the first timed out without a reboot request. The loader enumerated as `ttyACM1` instead of the application's `ttyACM0`, so pass the loader port explicitly. The guarded upgrade installed the candidate and the loader acknowledged CRC32 and start. The firmware identified over HID, the private record restored and saved, and a later backup matched it byte for byte. After an unplugged power cycle the firmware reported `Loaded` and the backup matched again.

## Guarded persistence installer

**Installed on 19 December 2026 in the [fifth wired trial](physical-recovery.md#fifth-wired-rust-trial).** The production client exposes `--guarded-persistence`. It defaults to an offline preview and follows the same [guarded sequence](#guarded-trial-and-stock-rollback) as the other directions. Its source is the [fourth wired trial](physical-recovery.md#fourth-wired-rust-trial), so it cannot reinstall or replace the build it installed. The [verified start and reinstall](#leaving-the-loader-after-software-entry) directions take the persistence build as source. The live run confirmed every comparison on the first attempt and N2 acknowledged the payload CRC and start.

```sh
cargo flash-neuron --guarded-persistence "$release" "$radio" \
  "target/trial-candidate/$REVIEW_SHA256/neuron-wireless.elf" target/persistence-review.pin
```

The review pin is a private one line file holding the independently reviewed application SHA256. The source binds to that digest without recording it. [The guard](../tools/neuron-inspect/src/guarded.rs) stores only the SHA256 of the digest text and rejects any pin whose own digest differs. Recompute it with `printf '%s' "$REVIEW_SHA256" | sha256sum` against the committed constant. A digest supplied beside an arbitrary ELF therefore cannot select that ELF. The pin, backup, profile pin and archived ELF stay under `target/` and outside Git. A rebuilt image with a different payload digest needs a new review and a new commitment before the installer accepts it.

Before any erase the client checks, in order:

1. The selected ELF rebuilds to an application starting at `0x2e000`, ending at `0x489b8` with a `0x49000` erase ceiling, and its payload SHA256 equals the pinned digest. Any other bounds or bytes stop before a port is opened. The ELF checksum and profile fingerprint are not substitutes for the payload digest.
2. The RAM rollback and upload rehearsals pass for the selected image.
3. With `--write`, the port argument must repeat the pinned digest. The client matches the historical N2 descriptors and placeholder serial, opens the port and checks the same physical path and device number.
4. On that connection it repeats the four identification comparisons, requires historical code with the `0x77000` pointer, the full RF prefix CRC32 and then the fourth trial payload with `C0002e000,000183b0,0c985ff7#` over 99,248 bytes. A missing, truncated, contradictory or extra reply stops at that request.
5. It checks device continuity again and only then sends the sized erase of 27 pages, the blocks, the payload CRC32 `483f2822` and start. Stock rollback still omits the application comparison so a damaged application can be replaced.

The host tests cover the production path with mock transports. The synthetic cases check the exact 168 byte prefix, the first erase request, rejection of the settings digest, uppercase digest, combined start, four wrong lengths and every other guarded mode against the persistence image, plus the settings guard against the persistence image. They stop at each failing comparison with clean and malformed replies, the `0x75000` and erased pointers, pending input before each request and a changed connection after the prefix. The pin parser rejects empty, uppercase, truncated, extended, padded, doubled and non hex text, every other known digest and the commitment itself. The [capture test](../tools/neuron-inspect/src/flash_tests.rs) verifies the review pin through the same parser, asserts the exact request count when a check fails after identification and feeds the production prefix to the [QEMU identity guest](../qemu/trial-guest/src/bin/startup/pages/wire/identity.rs), which replays it against the historical parser with stock, fourth trial, damaged application and damaged RF contents.

Offline previews on this machine accepted the reviewed image and rejected the settings diagnostic ELF on bounds, the persistence ELF under `--guarded-settings` on digest, a non pin file and a `--write` suffix with another digest. The private rehearsal below was rerun after the change. See the [progress list](../PLAN.md#checklist) for the outcome.

**Still unverified.** Recovery after an interrupted NVMC operation, software loader entry on this unit and loader exit without a write. The command cannot enter the loader, restore settings or retry. Any further hardware use needs separate approval with the [recovery checklist](recovery.md#approval-and-rollback-checklist) open and the internal button accessible.

## Leaving the loader after software entry

[Top left key entry](n2-reboot.md#key-confirmation-in-qemu) leaves the installed application intact. Historical N2 consumes the request record and selects normal startup on the next boot, and its start path performs no application validation. Two guarded directions return to the application without opening the Neuron.

```sh
cargo flash-neuron --guarded-start "$release" "$radio"
cargo flash-neuron --guarded-reinstall "$release" "$radio" \
  "target/trial-candidate/$REVIEW_SHA256/neuron-wireless.elf" target/persistence-review.pin
```

Both preview offline. `--guarded-start` takes `--port <bootloader-port>` and `--guarded-reinstall` takes the usual `--write <bootloader-port> <persistence-sha256>`.

* **Verified start sends no erase, upload or write.** On the open port it repeats the four identification comparisons, the RF prefix CRC and then compares the installed application against the persistence build `C0002e000,0001a9b8,483f2822#`, the fourth trial and stock 2.6.0 in that order. It sends `S#` only after one matches and the USB path and device number are unchanged. A missing or partial start reply follows the [lost reply procedure](#automatic-usb-check-after-a-lost-start-reply) with the profile of the matched image.
* **Reinstall rewrites the same reviewed persistence image.** It requires the private review pin, the exact `0x2E000..0x489B8` image with a `0x49000` ceiling and the persistence CRC as the fresh source comparison. Any other installed application stops before erase. Use it when a verified start fails or the application CRC is damaged by an interrupted write. Stock rollback remains the fallback for any other state.

The host tests check the exact request bytes for each installed image, refusal when no image matches, a changed connection, pending input and malformed, missing or partial replies at every comparison, and that no `E`, `U` or `W` request is ever sent by a start. The reinstall tests require the persistence source and refuse the settings direction and mismatched images. The [capture test](../tools/neuron-inspect/src/flash_tests.rs) writes the production reinstall prefix during the persistence rehearsal. The [QEMU identity guest](../qemu/trial-guest/src/bin/startup/pages/wire/identity.rs) loads the persistence application at `0x2E000`, fills both settings pages and replays the prefix against the historical parser with intact, damaged application and damaged RF contents. Flash from address 4 matched before and after every comparison. With the persistence build installed the verified start sends the same 168 bytes followed by `S#`. The [N2 start tests](n2-bootloader.md#start-acknowledgement-in-qemu) replay the historical start path separately.

Passed on 19 December 2026 offline with the private persistence rehearsal, `--historical` and `ENTRY=key` alarm suites. Not exercised on hardware. Software entry and either exit need separate approval with the internal button accessible.

## Guarded trial and stock rollback

The [guarded client](../tools/neuron-inspect/src/guarded.rs) accepts only the reviewed application payloads below. All four commands default to offline previews. The [persistence mode](#guarded-persistence-installer) takes its digest from a private review pin. Use the pinned release and RF paths from [offline plans](#offline-plans) and the ELF from the rehearsal with `--rc-trial --n2-reboot --historical --candidate`.

```sh
trial=90aece281d7a576d709973e804066bf604333a6b9c7b98e6b4e4e8f2e4d25ac5
cargo flash-neuron --guarded-trial "$release" "$radio" "target/trial-candidate/$trial/neuron-wireless.elf"
settings=b9bce5ef9bad43994af219579c1c36bb537d182ae637f3558d19bfa0d7420a8a
cargo flash-neuron --guarded-settings "$release" "$radio" "target/trial-candidate/$settings/neuron-wireless.elf"
cargo flash-neuron --guarded-persistence "$release" "$radio" "target/trial-candidate/$REVIEW_SHA256/neuron-wireless.elf" target/persistence-review.pin
cargo flash-neuron --guarded-rollback "$release" "$radio"
```

| Direction | Application SHA256 | Requested erase | CRC32 before start |
| --- | --- | --- | --- |
| Wired diagnostic trial | `90aece281d7a576d709973e804066bf604333a6b9c7b98e6b4e4e8f2e4d25ac5` | `0x2E000..0x46000` | `0986121D` |
| Settings diagnostic from wired RC | `b9bce5ef9bad43994af219579c1c36bb537d182ae637f3558d19bfa0d7420a8a` | `0x2E000..0x47000` | `0C985FF7` |
| Persistence from the fourth trial | private review pin | `0x2E000..0x49000` | `483F2822` |
| Stock 2.6.0 | `03472e7b43d94cf45d22b051f8678261b9ec0525885fd058463bf4b8c532e746` | `0x2E000..0x53000` | `EA0A24E6` |

**A live operation is destructive and still needs separate approval.** The optional suffix `--write <bootloader-port> <application-sha256>` selects the already enumerated loader. No guarded command enters the loader, restores settings or retries. The client verifies the pinned source files and selected payload before opening a port. Combined images and pointer files are excluded from these two modes.

1. Match the captured N2 descriptors, placeholder serial and CDC interface. Check the same physical USB path and device number after opening and again immediately before erase.
2. On this open port, repeat the four [CRC comparisons](#crc-identification). Require historical code and the unique MBR pointer at `0x77000`. Saved results cannot satisfy this check.
3. Require a matching CRC32 for the entire preserved RF prefix including padding at `0x27000..0x2E000`. The first trial requires stock 2.6.0. The settings upgrade requires the installed 98,104 byte RC image CRC32 `0986121D`. The persistence upgrade requires the installed 99,248 byte fourth trial CRC32 `0C985FF7`. Rollback accepts a damaged application so an interrupted install can still be replaced.
4. Only after all checks pass, send the sized erase and application blocks on that same connection. Require [payload CRC32](#crc32-before-start) before start. Follow the [lost reply procedure](#automatic-usb-check-after-a-lost-start-reply) if needed.

The [capture test](../tools/neuron-inspect/src/flash_tests.rs) checks that each guarded transfer begins with fresh requests and continues with the exact [historical replay](#historical-command-replay) bytes. It injects missing, truncated, contradictory and extra replies, a changed connection, pending input and a failed final CRC. The [QEMU guest](../qemu/trial-guest/src/bin/startup/pages/wire/identity.rs) replays the captured prefixes against the original N2 parser with intact stock, damaged application and damaged RF bytes. It checks memory snapshots around every comparison. The upload sequences run separately with simulated flash. This separation keeps the loader code intact for its own CRC.

CRC32 cannot authenticate a device, establish physical erase behaviour or guarantee a working recovery path. The placeholder serial is shared. Check the intended physical port separately. If the loader cannot enumerate or the RF prefix fails verification, guarded rollback cannot proceed. Keep the [recovery checklist](recovery.md#approval-and-rollback-checklist) open.

## Offline plans

Run from the repository root with the [local 2.6.0 files](defy-2.6.0.md#repeat-the-release-check).

```sh
release='official/Firmware-release/Defy/Wireless Neuron/2.6.0/Wireless_neuron.hex'
radio=official/NeuronWireless_defy/libraries/rf_host_device/rf_host_device/bin/rf_host_device.hex
elf=target/thumbv7em-none-eabihf/release/dygma-neuron-wireless
cargo neuron
cargo flash-neuron "$release" "$radio"
cargo flash-neuron "$release" "$radio" --combined
cargo flash-neuron "$release" "$radio" --elf "$elf"
cargo flash-neuron "$release" "$radio" --elf "$elf" --combined
```

Every dry run now sends the real upload sequence to a [simulated peer](../tools/neuron-inspect/src/rehearsal.rs) in memory. It checks the sized erase request, sequential blocks, final partial page, CRC32 comparison, start request, payload, erased tail and surrounding guard bytes. The model assumes the requested erase is honoured and the expected acknowledgements arrive. It cannot verify the physical bootloader. See the [passive USB checks](recovery.md#passive-usb-checks) for the connected application.

The tool verifies both stock file hashes and reconstructs the stock bytes. With `--elf` it also runs the [ELF checks](memory.md#repeat-the-offline-check). The selected SHA256 covers only bytes to write. The final partial page is rounded up for the erase request. Each operation below is a proposed range, with the upper bound excluded.

| Selected bytes | Payload range | Requested erase | Pages |
| --- | --- | --- | ---: |
| Stock application | `0x2E000..0x52758` | `0x2E000..0x53000` | 37 |
| Stock combined | `0x27000..0x52758` | `0x27000..0x53000` | 44 |
| Rust application at `e5c5b6f` | `0x2E000..0x44D88` | `0x2E000..0x45000` | 23 |
| Rust combined at `e5c5b6f` | `0x27000..0x44D88` | `0x27000..0x45000` | 30 |

The historical loader [requests an extra word](n2-bootloader.md#page-and-word-requests-in-qemu) after aligned chunks. The application and combined payloads end four bytes before the exclusive programming bounds of `0x44D8C` for Rust and `0x5275C` for stock. Plans that would cross the requested erase boundary are rejected.

The default preserves the installed radio region if the bootloader honours the requested range. Confirm that the installed RF component matches and that the bootloader accepts an application start at `0x2E000`. A shorter replacement leaves old bytes beyond the last requested page. Confirm boot validation and any requirements for clearing trailing pages. The `--combined` option deliberately includes the pinned RF host and padding. An interrupted combined write risks losing the RF entry point. Neither mode includes a half image, MBR, SoftDevice, bootloader or user settings.

## Offline trial rehearsal

Run [the trial script](../tools/xtask/src/trial.rs) from the repository root with cached dependencies and the private Defy export.

```sh
DYGMA_BACKUP=/private/path/export.json cargo xtask trial
```

With both the [historical combined image](n2-bootloader.md#provenance) and SDK 17.1.0 cached locally, set `--historical` alongside `DYGMA_BACKUP` for the extended rehearsal. It checks the [N2 handoff](startup.md#historical-n2-through-s140), [entry and exit flash changes](n2-bootloader.md#flash-during-entry-and-exit), [watchdog through Rust entry](startup.md#watchdog-trace-in-qemu), [clocks through Embassy startup](startup.md#clock-trace-in-qemu), [button decisions](n2-bootloader.md#recovery-selection-in-qemu) and [actual request lengths](n2-bootloader.md#page-and-word-requests-in-qemu) on simulated peripherals. The historical reference has no role in the real upload path.

With `--historical`, add `--bounded-clocks` to compare the [bounded startup experiment](startup.md#bounded-clock-startup-in-qemu) against the ordinary build. This uses a temporary copy of cached Embassy nRF 0.11.0 and a separate target directory. This mode only uses the modified build for the clock matrix.

The ordinary wired build leaves the half reset pins as inputs, N2 reboot disabled and settings volatile. It has 53,884 bytes between static RAM and the initial stack pointer. The script checks the [RF handoff](startup.md#executing-the-final-rf-call) and [interrupt masks from RF reset](startup.md#interrupt-masks-from-rf-reset) before both simulated upload plans. It leaves the release ELF under `target/thumbv7em-none-eabihf/release/dygma-neuron-wireless`. It removes temporary raw images on exit. It never supplies a serial port or enables writing.

The measured application SHA256 was `d72e89c598de93646e306e092ec6499582fec92917bf962e8ae7c2fb3c6aed9e`. Including the RF prefix gave `d2f6c62548fa51c72f0a9d9c66e785c176e47945285ba696b5be0a2ee25568d5`. Recheck after each build.

For each plan the simulated peer starts with stock 2.6.0 in guarded RAM. It interrupts after every page erase and every block write, including the last short block. Each interrupted install is followed by a complete stock restore. Separately, each interrupted restore starts with the complete candidate and is retried from scratch. All 120 application cases (46 install and 74 restore) and 148 combined cases (60 and 88) returned the entire 512 KiB model to its initial contents. The complete uninterrupted round trips passed too. The tool rejects plans that would leave extra candidate pages after rollback.

The model assumes exact sized erase, successful bootloader re-entry and no independent storage changes. It leaves old stock bytes from `0x45000` to `0x52758` during the trial. It cannot test interrupted operations within a page, boot validation, actual erase behaviour or recovery after losing the RF entry point.

The private export check replays the original 35 settings or the full 43 settings captured over USB through emulated CDC, checks the complete command set for each format, omits pairing and sends Superkeys before the keymap. After a simulated USB bus reset the [volatile test](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/trial.rs) checks readback and plays a two letter chord from the custom map across both simulated halves. Both press orders and both release orders passed with 16 exact keyboard reports. The separate RAM persistence test includes a cold start. The volatile build requires reloading settings after power loss. Live Bazecor remains untested. The first Rust trial failed to identify either physical half.

## Native trial candidate

**Offline review only.** Run this from the repository root with the cached references and a local export.

```sh
DYGMA_BACKUP=/private/path/export.json cargo xtask trial --historical --candidate
```

The script selects the [bounded clock build](startup.md#bounded-clock-startup-in-qemu) for inspection, flasher streams, RF handoff, historical startup and rollback. It compares the clock harness input against the inspected payload and runs the 216 status cases in place of the ordinary 81 event cases. The private configuration tests run on the host. After success, `target/trial-candidate/<application SHA256>/` contains the native ELF and a manifest with both application plans. Neither file includes the export.

| Application | Bytes | Requested erase | Payload CRC32 |
| --- | ---: | --- | --- |
| Wired trial | 93,904 | `0x2e000..0x45000` | `5fe95ed2` |
| Stock 2.6.0 | 149,336 | `0x2e000..0x53000` | `ea0a24e6` |

The trial payload SHA256 was `e6ef41c1bacdd3406b6e322ab8ebcfc337b6d86ad44a35915c5966785ae88cb6`. Check the manifest after each run. The RF prefix and stock halves remain unchanged in this plan. Settings are volatile. This build has no wireless operation and leaves software reboot disabled. The [optional reboot candidate](n2-reboot.md#offline-candidate-with-software-reboot) has a distinct payload and manifest. A clock failure can leave USB unavailable. The [recovery requirements](recovery.md#approval-and-rollback-checklist) still apply.

## Application rollback in QEMU

The two candidate layouts allow the same application ranges. Both end below the conservative common ceiling of `0x6E000`. Selecting a range is independent of identifying the installed binary. Using it on hardware still depends on the loader honouring the sized request, accepting the application start, and allowing recovery after an incomplete write. The hardware guard still requires independent layout evidence.

The extended rehearsal runs the [rollback guest](../qemu/trial-guest/src/bin/startup/pages/rollback.rs) against the [historical command callback](n2-bootloader.md#page-and-word-requests-in-qemu) at both limits. The lower limit uses the same historical code with adjusted region and driver bounds. No lower loader binary was available. The guest checks the RF prefix against the pinned stock release before redirecting RF peripherals.

| Transfer from `0x2E000` | Exclusive erase end | Erase cuts | Block cuts |
| --- | --- | ---: | ---: |
| Rust application | `0x45000` | 23 | 23 |
| Stock 2.6.0 application | `0x53000` | 37 | 37 |

Both uninterrupted round trips passed. At each limit the loader's CRC comparison accepted an independently calculated CRC32 for each full image and rejected a one bit change to the expected CRC. The [serial CRC32 check](#crc32-before-start) also exercises the historical parser.

The RAM model applies the loader's page and word requests, including the trailing word, and rejects programming that would set a cleared bit. For an erase interruption it applies only the requested prefix of the page callbacks while letting the dispatcher finish. For a write interruption it stops after the selected upload block. It checks programmed bytes, erased padding, untouched pages, the RF host and storage before retrying. Stock restoration begins from a fresh sized erase. All 240 interruption cases restored the stock application and erased tail exactly. The final historical startup test uses a fresh loader installation of Rust before instrumenting its entry point.

These are flash content tests. They assume renewed access to the dispatcher. They do not simulate a power cut inside a word or page, USB delivery, independent entry writes, installed boot validation or a physical boot of restored stock.

The retired [software reboot candidate](n2-reboot.md#offline-candidate-with-software-reboot) passed the rehearsal with the 43 setting USB backup. Its 96,096 byte payload requests 24 pages through `0x46000` exclusive. Each limit passed 48 install interruptions and 74 rollback interruptions, giving 244 across both limits. The ARM Focus guest verified the backup. Both export formats also passed the host typing and emulated CDC tests. Hardware recovery still depends on reaching a responsive loader after failure. The original write path requires a measured pointer file for both installation and stock rollback. The [guarded modes](#guarded-trial-and-stock-rollback) instead repeat live comparisons. The [USB CRC results](physical-recovery.md#live-crc-identification) do not provide that file.

## Historical command replay

With `--historical`, the [capture test](../tools/neuron-inspect/src/flash_tests.rs) runs the production Rust upload sequence against an in memory port. The [QEMU guest](../qemu/trial-guest/src/bin/startup/pages/wire.rs) feeds those bytes to the original command and raw data paths at `0x7BBBA`. It supplies RAM queues, returns at the next poll and bypasses timer scheduling on start. The original parser, dispatcher, reply producer and page routines run together. The interruption tests above still use direct callbacks.

| Application | Stream bytes | Exclusive erase range | Pages | Queued acknowledgements |
| --- | ---: | --- | ---: | ---: |
| Rust | 94,292 | `0x2E000..0x45000` | 23 | 49 |
| Stock 2.6.0 | 150,458 | `0x2E000..0x53000` | 37 | 77 |

Both streams passed at the historical and simulated lower limits. The guest checked every page and programming request, final contents, CRC and the five byte reply for erase, buffer preparation, write, CRC32 and start. Raw payloads in 200 byte chunks produced no reply. Start selected state 4. The [timed start rehearsal](n2-bootloader.md#start-acknowledgement-in-qemu) separately tests completion and cancellation before handoff.

At all 18 internal splits of each erase frame at each limit, the prefix stayed queued without erasing or replying. Publishing the remaining bytes completed the correct request in all 72 cases. Separate tests recorded page addresses without applying changes. A 4,096 byte request selected one page and 4,097 bytes selected two. A range beyond both limits returned an error with no page requests. The Bazecor sized example requested 75 pages from `0x27000` and its unsized form reached the configured limit.

**A terminated frame with an empty length selected unsized erase and returned success.** The historical parser at `0x79A94` falls back to one argument when the second number is missing and the terminator is present. Both Rust streams supplied eight hexadecimal digits for the length. Keep the fixed width encoding and never use an erase as a device probe.

The cached Firmware-release history at `5c1481774b8b17c68daf6d7106c6aa80e4e7adca` contained 36 distinct HEX blobs under `Defy/Wireless Neuron/`. All first data records began at `0x27000` after resolving segment or linear address records. None demonstrates a vendor update starting at `0x2E000`. The [installed uploader](installed-uploader.md) derives its start from the file. Neither its implementation nor the captured descriptors establish what the installed loader accepts.

## CRC32 before start

The Rust flasher computes CRC32 over the exact bytes selected by the plan. After the last write acknowledgement and the existing settling delay it sends `C<start>,<byte count>,<crc32>#` with eight hexadecimal digits per field. The reflected polynomial is `0xEDB88320` with initial and final XOR of `0xFFFFFFFF`. Erase padding and the loader's additional word are excluded. Combined plans include the RF prefix and its padding.

Only a complete `ACK\r\n` with no pending input allows start. If verification fails, the flasher stops without sending start, polling for enumeration or retrying. The two second deadline is a host policy. Physical timing and support on the installed revision remain unverified. The loader compares a supplied checksum. This gives no independent readback or proof of firmware identity.

| Payload | Bytes | CRC32 for the rehearsed build |
| --- | ---: | --- |
| Rust application | 93,576 | `D691D627` |
| Rust with RF | 122,248 | `622621EC` |
| Stock 2.6.0 application | 149,336 | `EA0A24E6` |
| Stock 2.6.0 with RF | 178,008 | `5D84FB7E` |

The historical parser at `0x79B02` and dispatcher at `0x7C094` reached the comparison at `0x79DEE` in QEMU. Both application streams passed at both modelled limits. Separate combined requests checked each installed application with the original RF bytes. All 108 splits of the application CRC frames waited for the complete request. In 40 boundary checks, single bit changes in the first application word, second page or final byte failed both comparisons. A change at the RF start failed only the combined check. A change immediately after the payload affected neither result.

## Address evidence without flashing

The [tagged firmware](memory.md#storage-follows-the-installed-bootloader) uses the MBR word at `0x00000FF8`. If it equals `0xFFFFFFFF`, the next source is UICR.NRFFW[0] at `0x10001014`. Given authorised captures, supply each as a separate four byte little endian file outside Git.

```sh
cargo inspect-neuron --layout "$mbr_word"
cargo inspect-neuron --layout "$mbr_word" "$uicr_word"
```

The inspector applies Nordic pointer precedence, rejects missing or invalid addresses and reports potential overlap with the vendor sized erase. It reads files only. A pointer can establish the configured base. It cannot establish the bootloader version, code integrity or behaviour. Do not infer a pointer from the release, USB product ID, Bazecor export or EEPROM capacity. Do not substitute synthetic data for measurements. Stop if read protection blocks access.

The [vendor correction](https://github.com/Dygmalab/NeuronWirelessLibs/commit/93fc02a81200489063f5d7311ac461f6e6e148bd) supports `0x75000` as a real N-2 layout. The [live CRC results](physical-recovery.md#live-crc-identification) support the upper layout on this unit. The stock Focus implementation supplies no documented address query. `hardware.chip_info` reports FICR information, `eeprom.free` [negates the allocated count](recovery.md#why-settings-cannot-distinguish-the-layouts) and `upgrade.keyscanner` concerns the halves. The [standalone flasher](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/main.js#L54-L105) enters the [destructive update path](recovery.md#software-entry-can-erase-settings) before opening its image. Its [CRC comment](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/nRF-flasher.js#L182-L194) does not specify a readback interface. The [installed Bazecor uploader](installed-uploader.md) supplies no independent address evidence either.

## Serial implementation and limits

The optional `flash` feature adds the Rust `serialport` crate to the host tool. `cargo flash-neuron --help` describes its argument order. The original positional `--write` path requires a port, the exact planned SHA256 and the measured pointer files. It accepts only the two modelled bases and reserves at least seven pages below the bootloader. The files are operator supplied. The tool cannot bind those measurements to the connected hardware or certify the erase implementation.

For writing and CRC identification, the port must already enumerate as Defy Wireless bootloader `35ef:0013`. The tool checks the named port before and after opening at 115200 baud and rejects pending input. Only the separate entry and settings modes send Focus commands. Opening a serial port can still assert DTR on Linux. USB metadata alone cannot rule out swapping devices.

The [Rust implementation](../tools/neuron-inspect/src/flash.rs) requests a sized erase only. It follows [Bazecor 1.13.0](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/flash/defyFlasher/NRf52833-flasher.ts#L89-L175) for sequencing and follows the standalone uploader's 200 byte transmission chunks within each block of up to 4096 bytes. The [Bazecor serial handler](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/flash/serialConnection.ts#L83-L106) returns short data events intact. Bazecor checks only the first byte of the last write reply after requesting start. That check cannot establish the reply length.

The Rust client requires `ACK\r\n` for erase, buffer preparation, write, CRC32 and start. It sends the binary payload without a separate reply. A single deadline applies across all fragments of each response, 20 seconds for erase, two seconds for CRC32 and one second otherwise. A lone A never completes a command. `ERR\r\n`, malformed frames, pending input, timeouts and disconnection stop the sequence without retry. A late duplicate arriving during another response cannot be reliably distinguished because replies carry no transaction ID.

The simulated peer delivers one byte per read. [Mock tests](../tools/neuron-inspect/src/flash_tests.rs) exercise full replies, all two part splits, truncated prefixes, extra bytes, pending input and errors at each command. The [historical start handler](n2-bootloader.md#start-acknowledgement-in-qemu) schedules handoff after about 100 ms and can cancel outstanding transfers. After all writes are acknowledged, a missing or partial start reply leaves start unconfirmed. The client stops without retrying. The [automatic USB check](#automatic-usb-check-after-a-lost-start-reply) reports what enumerated. Even a complete acknowledgement cannot verify boot or flash contents.

**Before enabling a trial**, confirm the accepted starts, length units, rounding, erase limits, ACK framing, CRC or independent verification method and recovery on matching hardware. Both vendor clients lack verified readback. A mismatch may leave the device erased. Keep a stock rollback plan and the separate Bazecor backup. Obtain explicit approval for the exact operation.


## Automatic USB check after a lost start reply

On Linux the guarded write path records the physical USB port of the selected bootloader via the tty interface in sysfs. The [watcher](../tools/neuron-inspect/src/enumeration.rs) runs after the flasher closes the serial port if all writes and the CRC32 comparison were acknowledged, the entire start command was sent and the reply was missing or ended on a valid ACK prefix. An explicit rejection, malformed response or earlier failure stops the update without triggering detection. Dry runs never inspect USB.

The watcher polls for up to ten seconds at 100 ms intervals. Two consecutive samples must agree on the same physical port, a new USB device number, application ID `35ef:0012`, application serial, recognised configuration, HID report descriptor and CDC ACM binding. A changed tty number is allowed. A meaningful loader serial must match the application. The twelve zero placeholder requires the captured 93 byte loader descriptors and permits only port correlation. A missing loader serial also permits only port correlation.

The release plan expects stock. An ELF plan expects the [Embassy descriptor differences](../keyboards/dygma/defy/neuron-wireless/tests/usb/main.rs). The flasher reports a matching profile, a different recognised profile, timeout or unavailable port tracking. Even a match leaves the command exit status unsuccessful because the full start acknowledgement is missing. It cannot prove the exact firmware contents or keyboard operation. The flasher never automatically retries, opens the application serial port or sends a Focus query.
