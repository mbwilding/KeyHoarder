# Defy half firmware

On 20 December 2026 we verified the [Defy 2.6.0 keyscanner package](https://github.com/Dygmalab/Firmware-release/blob/main/Defy/Wireless%20Neuron/2.6.0/keyscanner.bin) against the [release](https://github.com/Dygmalab/Firmware-release/releases/tag/Defy_v2.6.0). The file from the repository, the local copy and GitHub's release digest agree. On 21 December the [cabled capture](#usb-stock-capture) matched that package on both installed halves.

## Wired reference for recovery

The recovery scripts expect the wired package `30d1996b` at `target/half/defy-bright-lab.bin`. It is a fixed reference built from `ff99966` and read back from both halves. Later sources build a different package, currently `9bbb2381`, and `layout/test.sh` overwrites that file. Copy the archived reference back before `scanner-budget --monitor`, or build it from `ff99966`. A mismatch stops with `unexpected wired image`.

## Wired lab build

**Experimental wired trial only.** The [key LED trials](neuron-flash.md#both-halves-on-our-firmware), [strip installs](neuron-flash.md#both-strips-on-hardware) and [stock brightness trial](neuron-flash.md#stock-brightness-on-hardware) ran with both halves cabled and battery switches off. The [coprocessor protocol](defy-power.md) is tested offline only. The board build has no physical battery monitoring, charging control, radio or Bluetooth pairing. Recovery through the Neuron relies on an intact, reachable scanner loader. Independent recovery and board power limits remain unverified. [Dygma’s recovery guide](https://support.dygma.com/hc/en-us/articles/15268333842333-I-can-t-flash-the-firmware-of-my-Dygma-Defy-or-Dygma-Raise-2) covers the Neuron.

Run the [lab tests](../firmware/dygma/defy/rp2040/layout/test.sh) from the repository root in the project Nix shell. They need `uv`, the stock [2.6.0 release](stock-half.md#reproduce-the-trace) and the local Git mirror below. The [historical RF loader replay](defy-power.md#historical-rf-loader-replay) uses the same mirror. The [reply queue replay](defy-power.md#delayed-radio-replies) then checks the embedded coprocessor application. The script reads local files and uses no keyboard transport. It replaces the output only after replay, readback and rollback tests pass.

```sh
mkdir -p official/boot-audit
if [ ! -d official/boot-audit/firmware-history.git ]; then
  git clone --mirror https://github.com/Dygmalab/Firmware-release.git official/boot-audit/firmware-history.git
fi
firmware/dygma/defy/rp2040/layout/test.sh
sha256sum target/half/defy-{wired,keys,strip,bright}-lab.bin
```

The Bluetooth number pad build produced these files on 23 December. Compare each downloaded or rebuilt file before use.

| File in `target/half` | Bytes | SHA256 |
| --- | ---: | --- |
| `defy-keys-lab.bin` | 15,104 | `ce4bcfec3487f005f1389a239f73f5a4912c9d61c8d22e22dbabe0ca6f9ad819` |
| `defy-wired-lab.bin` | 15,872 | `98da8d5abb03f596d25bd81d5c16675b1d55af525c287b4cac11fc953eb67051` |
| `defy-strip-lab.bin` | 15,872 | `bf594cc6f1b5fd2db866efddde2a35f93e9cc29370bc6f454136388fa5a4b166` |
| `defy-bright-lab.bin` | 15,872 | `30d1996b1e08a466879da9b14e609022a31ea8ac29d4eb3fe5f042a8bff89c66` |

The 16,384 byte write window includes a 4,096 byte seal page and 512 bytes before the code. The lit build uses 11,108 of the remaining 11,776 bytes, leaving 668 bytes spare. BSS is 416 bytes. The lit package needs 62 writes. The last 512 bytes of the four sector window stay erased and are checked on readback.

The package digests cover the files as built. The loader also checks all four sectors after filling the remaining bytes with `0xff`.

The key LED build includes the [per switch timing changes](defy-power.md#switch-timing-across-both-halves). The [packager](../firmware/dygma/defy/rp2040/layout/package.py) uses program version `0x00010000`, a 28 byte seal at offset zero, a checksummed program at file offset 4096 and zero fill to a 256 byte boundary. Program offset 0x100 holds the exception table, 0x1c0 holds the two lighting parameters and 0x200 holds linked code. The published loader already runs from XIP. This package relies on that loader and contains no boot ROM flash setup or replacement loader. Both halves use the same program and sample GPIO 25.

After the [RF changes](defy-power.md#repeated-presses-after-lost-releases), the compiler emitted separate functions for `Half::new` and `Half::reset` in the wired lab build. The 11,816 byte code section pushed the package into a fifth erase sector. Inlining those functions in the inspection build kept the original four sectors. The bytes differ from the earlier build, so the loader replay and rollback tests were repeated. RF is still absent from the wired lab image.

The key LED build sets the global current register to 12 and leaves strip power untouched. The register replay verifies shutdown, current, scaling, blank PWM and enable writes at startup, followed by PWM only. It checks the published loader's 325 startup writes separately. The [strip package](#underglow) uses the same current register. A second variant with register 37 and brightness capped at 64 runs only in simulation. Actual current and board limits remain unmeasured. Keep scanner images out of the Neuron and Voyager installers.

### Keys only

The first image (`c52ccca6…86a1`) did not type on the right in the [physical trial](neuron-flash.md#right-half-trial-on-21-december-2026). Stock recovery succeeded. The revised image explicitly deselects the radio before enabling the SPI clock.

For the first switch test on a recoverable wired board, the lab script also builds `defy-keys-lab.bin` with the `keys-only` feature. It leaves the LED driver disabled and deselected, skips PWM and never drives the strip pins. The Neuron can still send lighting messages. The [successful right trial](neuron-flash.md#revised-right-trial) used SHA256 `7a21961d8a1e8ce33963870262a8628ffbb8858eb12ab5d8aaf81d27987a7865`. The SPI revision was `1e30d823…4650`. See the [current package](#wired-lab-build) above. These packages are 15,104 bytes. It still relies on the existing loader, board pin assignments and power sequencing.

On 21 December 2026 the [ARM replay](../firmware/dygma/defy/rp2040/layout/replay.py) exercised every row and column combination on each half, including unused positions. All 80 injected presses and releases produced the expected matrix bytes between 3 and 6 simulated ms after each edge. The two ARM instances changed and released a layer from either hand through the Neuron model. The sleep and wake tests checked peripheral writes even when the image parameters requested LED current 37 and strip limit 64. No lighting traffic occurred. The loader model restored stock after 252 interrupted and two complete installs of this package. The lit build passed 272 interrupted and two complete installs.

The [on demand recovery trial](neuron-flash.md#on-demand-recovery-on-hardware) installed the reduced traffic build on the right. Both hands typed after a software restart and the owner confirmed the layer returned on release. The left was still on stock then. A [later trial](neuron-flash.md#both-halves-on-our-firmware) installed the lit package on both halves. Keep both halves cabled and the battery switches off.

### Hardware acceptance

1. Identify both board revisions and verify the actual recovery connections and procedure independently of the Neuron. Confirm the current limits, power sequencing, battery isolation, GPIO functions, strip polarity and clock source on those boards.
2. Check both stock spans with the read only diagnostic. The [physical trial](neuron-flash.md#physical-capture-on-21-december-2026) passed on the owner's unit. Stop on a different loader profile, seal, program or tail.
3. On a recoverable test board, verify a complete stock backup and restore, then interrupt a test update and recover it. Check power draw and heat before enabling any LED outputs. The [scanner recovery trial](#forced-scanner-recovery) is restricted to four sectors.
4. Verify every switch, both socket assignments, USB reports, held layers, idle and wake, reconnect and power cycling. Measure simultaneous layer changes on both sides with a logic analyser and optical capture. Record the press and release timings separately from debounce and the gap between visible updates.
5. Keep wireless use and charging out of scope for the wired lab build. They need separate implementation and the hardware tests in the [project plan](../PLAN.md#the-halves).

## Source inventory

No public Defy implementation was found in RMK. Its [matrix scanner](https://github.com/rmk-rs/rmk/blob/ecd26eca6b75a1e67c77b62bef1b6eada0f66ea8/rmk/src/matrix.rs#L314-L343) also waits for GPIO activity when idle. Its [RP2040 split example](https://github.com/rmk-rs/rmk/blob/ecd26eca6b75a1e67c77b62bef1b6eada0f66ea8/examples/use_config/rp2040_split/keyboard.toml#L44-L74) uses UART. The Defy needs the Neuron SPI protocol and its own loader sequence.

The public Dygmalab organisation listed 60 repositories. Searches found the includes for `Keyscanner.hpp`, `WiredCommunication.hpp` and `LEDManagement.hpp` but no implementations of those headers. The following reference checkouts are under ignored `official/`. The first column identifies the fresh checkouts. Use the revisions in the last column to trace 2.6.0.

| Repository | Evidence | Release revision |
| --- | --- | --- |
| [NeuronWired](https://github.com/Dygmalab/NeuronWired) `cb04c88` | Separate RP2040 controller application | Owner uses the wireless Neuron |
| [DefyCommunications](https://github.com/Dygmalab/DefyCommunications) `55bbaa7` | Half command handling in `src/device/keyScanner/CommunicationsKS.cpp` | `bd2d9b0` |
| [KaleidoscopePluginKeyScannerUpgrade](https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade) `7597e62` | Loader ABI, I2C transactions and host example | `c6af0e8` |
| [LedModeSerializable](https://github.com/Dygmalab/LedModeSerializable) `567dff2` | Layer and effect formats | `2ba2c6c` |

The pinned objects are in the existing [Neuron submodules](defy-2.6.0.md#source-revisions). The 2.6.0 Makefile builds `Upgrade.cpp` and `KeyScannerFlasher.cpp`. The newer checkout has different paths and behaviour.

## Restoring stock with Bazecor

The owner [returned a physical Defy Wireless to stock](physical-recovery.md#return-to-stock-with-desktop-bazecor) on 23 December 2026. Follow the [recovery steps](../README.md#return-to-stock), including the Bazecor restart before updating both halves.

The Defy Wireless Neuron keeps its original N2 bootloader. Both half packages start at flash offset `0x5000` and leave the RP2040 bootloaders in place. The [physical recovery button](neuron-flash.md#return-to-stock-with-bazecor) puts the Neuron into N2. [Bazecor 1.13.0](https://github.com/Dygmalab/Bazecor/blob/v1.13.0/src/renderer/controller/FlashingProcedure/machine.ts#L128-L145) skips the halves when it finds the Neuron in bootloader mode. After restoring the Neuron, its stock application handles the second pass over the cables.

The [stock Neuron](https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L76-L125) resets the halves, sends Begin to both loaders and checks the left half for confirmation. Its [connection handler](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/common/Communications_side.cpp#L200-L221) accepts CONNECTED by command and answers with an empty payload. The scanner advertises its faster timeout in the CONNECTED payload and still accepts this reply. The ARM tests include a press and release at row zero, bit zero.

Bazecor sends [Focus upgrade commands](history/focus-upgrade.md) to the stock application. It targets the right half first, then the left. The [stock bridge](https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L222-L300) forwards writes over I2C, erases each 4096 byte sector on its first write, checks the CRC32 of each 256 byte block, requests validation and resets both halves after Finish. The old Rust Focus handler discarded binary writes. The Rust controller continues to use HID and has no live half writer.

Run the [offline Bazecor test](../firmware/dygma/defy/tests/bazecor.mjs) after the [wired lab build](#wired-lab-build) from the repository root. Use Node 24.22.3 with the Bazecor v1.13.0 Git object in `official/Bazecor` and the local 2.6.0 release.

```sh
node --experimental-vm-modules firmware/dygma/defy/tests/bazecor.mjs
```

To check the exact scanner package built by [Pages](hosted-firmware.md#building-the-web-app), pass it as an argument.

```sh
node --experimental-vm-modules firmware/dygma/defy/tests/bazecor.mjs target/web-firmware/dygma-defy-neuron-wireless-keyscanner.bin
```

The number pad package `30d1996b` passed the offline Bazecor replay on 23 December. Normal installation wrote 62 blocks per half. Normal restoration wrote all 863 stock blocks per half. Interrupted cases still needed forced restoration.

On 23 December the simulated Bazecor update installed `aa30b203` in 62 blocks per half. A normal update then restored all 863 stock blocks on each half and both programs validated. This assumes the stock Neuron reached the scanner loaders. In four ARM replays of the same build the left scanner set row zero bit zero on press and cleared it on release. The [stock upgrade handler](https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L389-L427) checks row zero and column zero. The owner’s recovery report did not specify whether Bazecor requested this key press.

The test runs the pinned TypeScript Neuron and half flashers with simulated ports, delays, CRC32 and logging. It supplies the images directly. It checks contiguous addresses, the Neuron application payload digest, both half seals, every write and the final flash contents. This exercises the flashing routines only. It does not run the Electron interface, real USB, the stock bridge or physical flash.

| Starting state | Observed result |
| --- | --- |
| Two stock halves with either lab image supplied | 64 blocks per half with lighting or 58 for keys only, both valid |
| Neuron bootloader with stock HEX and pairing erase off | 178,008 bytes from `0x27000`, erase ended at `0x72000` exclusive |
| Both lab halves with the stock image supplied | 863 blocks and 54 sector erases per half, both restored |
| Stock right and lab left | Right skipped, left restored |
| Erased right seal and stock left seal over the wrong program | Right restored, invalid left skipped |
| Stock body with the first 23 seal bytes on the right and 24 on the left | Right restored, invalid left skipped |
| Same pair with the test calling the flasher's force flag directly | Both restored in simulation. The standard update sets this flag to false |

**An interrupted restore can leave a half unbootable.** The [side flasher](https://github.com/Dygmalab/Bazecor/blob/v1.13.0/src/api/flash/defyFlasher/sideFlasher.ts#L257-L319) compares the program CRC from the seal. The [normal update](https://github.com/Dygmalab/Bazecor/blob/v1.13.0/src/renderer/controller/FlashingProcedure/actions.ts#L168-L181) disables forced writes. A matching seal can therefore suppress repair even if the body fails validation. Dygma describes Force Sides Flash in a [separate factory tool](https://support.dygma.com/hc/en-us/articles/22654356564893-How-can-I-reset-my-Dygma-Keyboard). We have not verified that tool or independent recovery on this board.

## Recovery rehearsal

The [loader library](../crates/defy-half-loader/src/lib.rs) models a single selected half after reset. The tagged Neuron's `src/common.h` gives P0.04 SDA, P0.05 SCL and 100 kHz. `Twi_master.h` selects TWIM0. `KeyboardManager.h` gives left 0x5a and right 0x5b. `KeyboardManager.cpp` drives reset low for 10 ms, releases to an input and waits 50 ms. Check socket assignment and actual PCB wiring before using these signals.

The first 28 bytes form a seal. Its CRC32 with the checksum field zeroed is `ac961a9c`. The program begins at file offset 4096, runs for 216,804 bytes with CRC32 `16736873` and ends with 28 bytes of zero padding outside the checksum. The [vector table](stock-half.md#startup-and-clock) is 256 bytes into the program.

The simulated loader uses the example's flash offset 0x5000, program offset 0x6000, 4096 byte erase and 256 byte write units. The active loader must report its own geometry. The rehearsal reads the 44 byte info and current seal, checks the rounded extent, erases 54 pages covering 0x5000 to 0x3b000 exclusive, checks all 863 write replies, reads back all 864 blocks including the unused tail and requires validation before the jump. Both mock addresses produced identical bytes. CRC checks detect corruption. They do not establish device identity or authorise a write.

The restore rehearsal also protects the [stock RF address sector](defy-power.md#rf-startup-and-pairing). A valid test image extending 256 bytes into that sector failed before the first erase. An ordinary restore left the sector unchanged.

The separate [installed image comparison](../crates/defy-half-loader/src/lib.rs) checks the loader layout, available space and installed seal before reading the package in 256 byte blocks. It stops at the first mismatch and sends no erase, program, validation or jump commands. It ignores bytes after the package because the stock release does not specify them. The simulation compared all 220,928 bytes across 863 blocks on each mock address and rejected damage in every block of a smaller fixture. This checks a proposed recovery image against simulated flash. It does not make a backup or extend the physical Neuron survey beyond the seal.

The [interruption tests](../crates/defy-half-loader/tests/recovery.rs) stop each of the 54 erases and 863 writes halfway through or after completion before acknowledgement. All 1,834 cases stopped without a jump. Restarting with the retained flash and a fresh simulated loader restored the exact package and left the final 256 bytes erased. This assumes the loader remains accessible with a damaged seal. Real power loss can leave other patterns of damage.

The loader replay also checked each 256 byte stock read through the published read handler with the copy and I2C calls modelled. The Rust rehearsal rejects a mismatch in the seal, padding, program, vectors or erased tail before asking for validation. The current lit package needs four erase operations and 62 writes. Starting from stock on each side, the rehearsal interrupted each operation halfway and after completion before acknowledgement. All 264 interrupted installs and two successful installs rolled back to the exact stock bytes, with flash beyond the candidate erase span untouched during the install. Each reboot took its program version from retained flash.

The full 54 sector writer runs only against a model. Verify independent recovery, device identity, geometry, reset timing and rollback on a recoverable board before attempting a full erase. Keep the stock backup outside the build. The Neuron can stage the [limited scanner trial](#forced-scanner-recovery) in RAM.

### Verifying the program before writing the seal

Our [Rust rehearsal](../crates/defy-half-loader/src/lib.rs) now erases the first sector and checks that the first 256 bytes read as erased. It writes the other blocks, reads back the program, padding and unused tail, then writes and checks the block containing the seal. The loader must still validate the image before a jump. The model issues separate erase and write commands directly. The stock Focus bridge erases on a sector aligned write and uses its own order.

In the [ARM replay](../firmware/dygma/defy/rp2040/layout/replay.py) the published loader checked all 257 possible prefix lengths of the final 256 byte write over an intact body. For stock and both lab packages it rejected lengths 0 through 27 and accepted 28 through 256. Bazecor can already see the stock program CRC after 24 bytes. A cut after 24 through 27 bytes can still leave an invalid seal that a normal stock update skips. The [Bazecor replay](../firmware/dygma/defy/tests/bazecor.mjs) reproduced the boundary at 23 and 24 bytes. Actual flash damage may differ from a prefix.

To replay both directions in memory using verified captures, set `DEFY_HALF_BACKUPS` to a directory containing the two files from the [stock receiver](#usb-stock-capture). Use absolute paths. No hardware is opened.

```sh
export DEFY_HALF_BACKUPS=/private/path/to/halves
for build in keys wired; do
  DEFY_HALF_CANDIDATE="$PWD/target/half/defy-$build-lab.bin" \
    cargo test --locked --release -p defy-half-loader --test recovery rollback_to_stock -- --ignored --nocapture
done
```

Both physical backups passed this rehearsal on 21 December 2026. The two lab builds covered 252 and 272 interrupted installs respectively, plus two complete installs each. For each build the model also interrupted the return to stock at 1,834 points per hand. All 7,336 interrupted returns recovered the exact captured bytes on retry. This assumes a reachable loader after restart.

### Stock backup preparation

The [stock reader](../crates/defy-half-loader/src/backup.rs) accepts only the published loader 1.0.0 information and the exact 2.6.0 seal. A session fixes the half address, starts at 0x5000 and advances through 864 blocks of 256 bytes. It checks the first block against the surveyed seal and stops on a transfer fault. The [Neuron driver](../firmware/dygma/defy/neuron-wireless/src/half_probe.rs) uses separate command, region and data transactions. Both halves completed all reads within the 36 ms timeout per 256 byte reply at 100 kHz. Timing margins remain unknown. Only the separate [USB capture diagnostic](#usb-stock-capture) starts this reader.

The [offline checker](../crates/defy-half-loader/examples/check-half-backup.rs) takes the published package and two separate raw captures of 221,184 bytes each. It checks the package CRCs, vectors, all 220,928 release bytes and the remaining 256 bytes in the final erase page. A nonempty tail would be lost on a normal stock restore, so the checker rejects it. These files cover the application erase span only. They exclude the loader and other flash. Tests supplied simulated captures, including damaged and truncated data. Matching files cannot prove their source.

```sh
cargo run --locked -p defy-half-loader --example check-half-backup -- \
  'official/Firmware-release/Defy/Wireless Neuron/2.6.0/keyscanner.bin' left.bin right.bin
```

### Cable recovery limits

The published loader passed 18 Begin and Finish replays across the stock and lab images, including checks at 199,999 µs, 200,000 µs and 90 seconds. In 12 recovery cases a simulated repair followed by Finish left the loader servicing commands. Preserve the Neuron reset after Finish. Using the advertised `0x5100` as a jump target reads zero vectors. The [validated seal](#watchdog-recovery) points to `0x6000`.

In the [published loader replay](#watchdog-recovery), a reset followed by Begin at 50 ms kept the loader listening through 3 seconds. Without Begin, the last tested command opportunity was at 199,999 µs on the loader timer. Validation started at 200,000 µs. Startup consumes part of that window. A bad seal or program checksum returned to command handling. A valid application that hangs can still pass validation, so a fresh external reset and early Begin are needed to intercept it. A watchdog reset alone can start the same faulty image again.

This depends on an intact compatible loader, working Neuron, half reset lines, power, cables and I2C. No test establishes a cable recovery route if any of those fail. The Neuron recovery button only gives access to the Neuron. These simulated results do not demonstrate independent recovery on the installed halves.

### Forced scanner recovery

The [Neuron recovery service](neuron-flash.md#guarded-scanner-recovery) can restore the stock application after the [keys only trial](#keys-only) without relying on the scanner application or its reported CRC. Both reset lines pulse. The [bus guard](../crates/defy-half-loader/src/rescue.rs) accepts exactly one address per session, `0x5b` for right or `0x5a` for left. The Neuron selects the address at HID confirmation. The USB product, handshake and confirmation tags must agree with that selection. Recovery of the left scanner requires the top right switch and works without any confirmation from the left scanner. It restricts erase and write commands to `0x5000..0x9000` and reads to the 221,184 byte application span. No jump command is allowed.

The host and Neuron check the entire source before installing keys. They reject damaged, unknown or identical trial images. The key LED build accepts the pinned keys or underglow build on either half, or the verified stock image directly on the left. The dim strip build accepts any pinned key LED revision, either earlier strip revision or the stock brightness build. [Stock brightness](#stock-brightness) requires the working SPI strip revision or the current dim build. The previous lab packages are recognised as sources only. The separately pinned verified keys package remains available for rollback. Keep a verified copy of each tested build outside the build directory. A direct update does not need a stock restore. For a forced stock restore the first four sectors and the reported software version can differ. The other ten loader words, remaining 50 sectors and erased tail must match. A broken seal, a matching CRC on a damaged body and erased sectors can all be repaired within that window. Any damage outside the window requires another recovery method.

The Neuron checks the 16 KiB staged image against the selected digest before reset. The host must separately confirm after reading the current bytes. The Neuron then completes programming and loader validation without further host input while power remains available. It checks each write CRC, verifies the body before writing the seal and requires successful loader validation. Both ends check the full result before reporting success. A missing reply after confirmation leaves the result unknown. Recheck the installed image before starting another trial.

The [paired USB test](../firmware/dygma/defy/neuron-wireless/tests/capture/recovery.rs) interrupts each of the four erases and each write halfway through and after completion before acknowledgement. It covers 59 writes for each keys only build, 62 for lit builds and 64 for stock recovery. On 22 December all 4,194 interrupted installs and restores recovered, including updates from the installed `19844701…2763` build on both halves. Each successful update checked the erased tail and the unchanged bytes outside the window. Crossed sessions rejected the greeting before either reset line moved.

Run the ignored tests with `target/half/defy-keys-verified.bin`, the [first lab packages](neuron-flash.md#right-underglow-trial) at `target/half/defy-{keys,wired,strip}-first.bin`, `defy-strip-spi.bin` and `defy-bright-{levels,rejoin,retry}.bin` in the same directory. The retry input is the installed `17bccf53…8605` scanner. Recovery assumes the loader remains reachable and no other sectors change. There were no intentional power cuts on the owner's keyboard.

#### Loader lights

The owner saw pink breathing on the right key LEDs with no underglow and red breathing on the left during the write. The [published loader replay](../firmware/dygma/defy/rp2040/layout/replay.py) confirms that both erase (`0x5BC`) and write (`0x530`) set the flag at `0x20000932`. The command loop at `0x92A` calls `0x89C` when it is set. Both ramps select `80 00 00 80` from `0x41C6`. The key LED routine at `0x3C88` uses the channel tables and sends register writes via `0x3C0A`. That path does not send strip frames. Finish clears the flag. The replay checks the selected channels on both ramps. It does not measure the actual colour.

The left half is reset with the right, but its application gets no normal SPI traffic during recovery. Its red pulse could be due to the missing link. The colour alone cannot diagnose a fault. There was no observation of whether either pulse persisted after the keys image started. The keys image itself requests no lighting.

### USB stock capture

**Hardware observation, 21 December 2026.** The [temporary Neuron application](neuron-flash.md#physical-capture-on-21-december-2026) reset the cabled halves and read both stock application spans. Each loader returned all eleven expected information words, including hardware field 1 and advertised program offset `0x5100`. Both seals specified `0x6000`. The receiver and separate file checker matched all 220,928 published bytes and the erased 256 byte tail on each side. Each 221,184 byte file has SHA256 `796d136dc419791bd83b4aa54e11ad1101192f52362924cd5fd2434bd0ee731e`. The replies do not identify the PCB revision or establish the exact loader binary. No half was erased or programmed.

The [capture service](../firmware/dygma/defy/neuron-wireless/src/capture.rs) requires the Neuron feature `half-capture`. The standard controller and the existing `half-probe` build exclude that startup phase. If both features are present, the existing survey takes precedence. There is no half flash writer.

The separate [pairing survey](defy-power.md#read-only-pairing-survey) uses the same diagnostic. An ordinary application backup never reads the pairing sector.

On the capture build a temporary CDC ACM interface named `Defy stock capture` waits up to ten seconds for a handshake before normal keyboard service. Opening the port alone does not reset the halves. The [host receiver](../tools/neuron-inspect/src/capture.rs) takes a published `keyscanner.bin` and a new output directory. It checks the pinned SHA256 before discovery and waits up to 45 seconds for a unique matching USB vendor, product and name. After the handshake it explicitly starts the left session and then the right. Each start resets both halves and checks the selected loader. The host requests the next block by side and sequence. Four 64 byte packets carry the data and an eight byte echo checks the sequence. Neither address nor read length can be selected by the host.

The controller allows two seconds per block and 90 seconds per side. A stop, unexpected frame, timeout or bus error ends the session. The controller attempts another reset after each started transfer, including failures. It disables the capture interface and waits 250 ms before starting the normal USB and SPI services. The host verifies both complete spans before creating the directory, writes `left.bin` and `right.bin` without overwriting existing files, syncs each file and checks its contents again.

Run the following offline checks from the project Nix shell. The tests supply simulated devices and use the local stock release.

```sh
cargo test --locked -p dygma-neuron-wireless --features half-capture --test capture -- --include-ignored
cargo test --locked -p neuron-inspect --features half-capture --bin half-capture -- --include-ignored
```

The USB simulation captured both spans and exercised idle expiry, bad handshake, stuck reset, abort, short frame, wrong index, wrong side, block timeout, USB reset, I2C failure and blocked USB output. Separate host tests exercised fragmented input, corrupt frames, unknown reference files, truncation, duplicate output directories and readback. A loss of power can prevent the exit reset. Interrupted transfers have only been tested in simulation.

The [paired USB test](../firmware/dygma/defy/neuron-wireless/tests/capture.rs) now runs the [host receiver](../crates/defy-half-loader/src/receiver.rs) against the diagnostic with a single queued IN packet and reads of at most 17 bytes. It verifies both spans or rejects the pair. The tests rejected a damaged left body, an unexpected right seal, a nonempty right tail and a failure on the last right block. The shared protocol uses caller supplied buffers and needs no allocator. Each started session released the reset lines. No incomplete pair reached the save step.

## Neuron loader survey

The [diagnostic build](../firmware/dygma/defy/neuron-wireless/src/half_probe.rs) adds a physical transport only for [inspection](../crates/defy-half-loader/src/survey.rs). The standard firmware excludes it. **The diagnostic image resets both halves on every boot** if both reset lines read high. The lines are pulled low for 10 ms, released to inputs and checked after another 50 ms. Both must be high to proceed. The Neuron runs the survey before normal SPI service, drops TWIM0 and repeats the reset sequence to exit the loaders even after a transfer failure.

Tagged `Wire/Wire.h`, `Wire/Wire.cpp` and `Twi_master/Twi_master.cpp` confirm the pins, separate transactions, high drive for low levels and no internal pullups. The probe allows only six operations per half at 100 kHz. It sends `B` and `I`, reads 44 bytes, then sends `R` and a fixed request for 28 bytes at 0x5000 and reads the seal. A geometry mismatch preserves the reported fields and skips the seal. Each transfer has a 12 ms timeout. An address NACK allows the other half to respond. A timeout stops all remaining I2C transfers. The two reset waits and twelve transfer budgets total 264 ms before overhead, assuming RTC1 progresses.

The USB diagnostic returns two cached 74 byte records in left then right order. Each contains the step, fault, raw information and seal. The host checks the seal CRC and prints the stored program CRC. This does not verify the installed program bytes. Reading the report never starts a new probe.

```sh
cargo test --locked -p dygma-neuron-wireless --features half-probe --test usb
cargo xtask rc --half-probe
```

On 20 December 2026 the RC build measured 87,768 bytes, SHA256 `8f9dc82a8ade3a0c631c3df11193950da7249a56bd7b346a0ee5e71278f82b36`. The image inspector and all 288 QEMU startup cases passed. Successful startup cases stop at the USB power check before the survey. Host tests cover the reset sequence, failures at all twelve transfer boundaries, missing peers, mismatched geometry and repeated USB reads. No hardware trial has run.

For a later approved trial, add `--half-probe` to the [guarded rehearsal](../README.md#prepare-an-upgrade) after updating the image pins. The full installation and rollback rehearsal is outstanding. Only on a Neuron already running the diagnostic build, use `cargo flash-neuron --half-loaders --device /dev/hidrawN` with its configuration interface. The diagnostic command cannot write half flash. The provisional RC build is for offline checks only.

[Dygma’s reset guide](https://support.dygma.com/hc/en-us/articles/22654356564893-How-can-I-reset-my-Dygma-Keyboard) uses a working Neuron to update the sides. Its [disassembly guide](https://dygma.com/blogs/stories/how-to-disassemble-and-reassemble-the-dygma-defy-step-by-step) identifies the scanner boards but does not establish a separate recovery path. Obtain evidence of the USB and BOOTSEL or SWD connections for the actual PCB revision before relying on them.

## Scanner and key LEDs

These are [2.6.0 file offsets](stock-half.md#reproduce-the-trace). Check register functions against the [RP2040 datasheet](https://datasheets.raspberrypi.com/rp2040/rp2040-datasheet.pdf), especially SIO, GPIO function selection and TIMERAWL. The actual board revision remains unverified.

* Setup at `13EE..1402` samples GPIO 25 with a pull up. The device calculation at `10D94..10DA2` maps low to 1 (left) and high to 2 (right). A disconnected strap could therefore look like a right half.
* At `FCF8..FD54` GPIO 0 through 7 are inputs with pull ups and GPIO 8 through 12 are outputs. Follow `3D04`, `3CD2` and `6214` for the direction and pad settings. At `FDD4..FE7A` each row goes low, waits two timer ticks, reads inverted column levels in ascending bit order, then goes high and waits two ticks. See `3D70`, `3DB0`, `382C` and `477C`. The [Rust scanner](../firmware/dygma/defy/rp2040/src/matrix.rs) starts the rows high to avoid selecting several at startup and reads all eight bits together. The Neuron mirrors the right half.
* Setup at `1402..1420` and function selection at `43C6..43E2` indicate SPI0 RX on GPIO 20, TX on 23 and SCK on 22. The wired client uses CS 21. The LED setup at `1432..144A` takes the same bus handle.
* The key table at `203D4` goes through `BE9C`, `BF00` and `E5CC` to `E714`, which indexes a four byte slot by logical key. The packer at `E754` inserts two zero bytes after each group of four slots. The comparison and copy at `4F04..4F1A` use 198 bytes. The [Rust buffer](../firmware/dygma/defy/rp2040/src/lights.rs) computes the slot order, fills unused space with zeros and uses our RGBW values. The release test verifies all 35 slot indices. Channel order at the LEDs, brightness response and the transfer sequence still need checking. This buffer is internal to the driver.

## Shared SPI and key LED driver

The [board driver](../firmware/dygma/defy/rp2040/src/board.rs) uses the [RP2040 register map](https://datasheets.raspberrypi.com/rp2040/rp2040-datasheet.pdf) for GPIO, the timer, resets and SPI0. Only the ARM bare metal module accesses volatile registers. Its caller must supply exclusive ownership of the pins, SPI0 and the entire DMA controller, initialised IO and pads, a running microsecond timer, a 48 MHz peripheral clock and a verified LED current limit. The offline layout links it through the proposed wired loop.

The stock configuration at `1436` passes GPIO 19 and 15 to `4E50`. The latter becomes the output toggled by `4F30`. The former is the active low chip select set up through `3164`. At `4EAE..4EBA` the LED client requests 2 MHz and format 01 01, giving mode 0 via `44C0`. The Neuron uses mode 1. Both use 8 bit frames. The Rust driver disables SPI0 before switching mode, keeps at most eight bytes outstanding and waits for idle before deselecting. A stalled transfer releases select, resets SPI0 and DMA and reports a truncated exchange. All waits assume the timer runs.

The dispatch table at `20EC8` maps states 7, 4, 5, 6, 2 and 3 to startup. The writes at `51B0`, `51EE`, `522C` and `516A` select resistor settings B3, global current FF, configuration 29 and 198 scaling bytes of FF. States 8 through 11 send a PWM page starting with 50 01 at `52A0`. This matches the [IS31FL3743B register map](https://atta.szlcsc.com/upload/public/pdf/source/20220120/C262BAD72AB90C6032DEC0FF52D2FA27.pdf). Confirm the part, GPIO 15 enable polarity and board power sequencing before use. Rust requests software shutdown, uses a caller supplied current, sets scaling and clears PWM before enabling output. The 1 ms enable wait is provisional. GPIO 14 starts high at `BEC4`. The branch at `E01C..E04E` drives it low when the strip is disabled and high before the 53 pixel loop at `E060..E0D4`. The path at `D70C` can drive 14 low while leaving 15 high. GPIO 17 is sampled with a pull up at `BECC..BEDE` into `2000B6D8`. Its purpose and the electrical role of GPIO 14 are unconfirmed, so the default constructor leaves both alone.

The stock dirty flag and 15 ms timer at `511C..5136` and `527E` limit refresh. Rust services the Neuron first, then sends a changed PWM page immediately. It invalidates the cached page on a partial transfer. A 200 byte page takes at least 800 µs. A 131 µs interval between Neuron transactions approximates the [stock timing estimate](spis-timing.md). Neither that interval nor the faster refresh is verified on hardware.

### DMA timing

The [DMA driver](../firmware/dygma/defy/rp2040/src/board/dma.rs) uses SPI0 transmit and receive requests 16 and 17 as described in the [RP2040 datasheet](https://datasheets.raspberrypi.com/rp2040/rp2040-datasheet.pdf) and [Pico SPI example](https://github.com/raspberrypi/pico-examples/blob/master/spi/spi_dma/spi_dma.c). Channel 1 drains received bytes to a fixed sink. Channel 0 sends a static 200 byte PWM frame. Startup writes remain synchronous. Only reuse the buffers after completion or a peripheral reset. The error path stops optional underglow before resetting the whole DMA block. No other DMA users may share this controller.

The ARM loop checks completion after a DMA interrupt or timer wake. Manual tests call `Board::poll` between scans to release chip select once both channels and SPI0 are idle. A bus error or a pending transfer after 2,100 µs invalidates the cached frame and resets the bus. These checks require ongoing service. While the transfer owns SPI0, `scan` still samples and debounces keys. Neuron communication waits for a free bus.

The first DMA implementation still spent 1,293 µs in the scan that sent the layer key change. It waited synchronously for the Neuron between transactions. The following change addresses that overrun.

### Nonblocking Neuron exchange

The [wired lab entry](#idle-and-wake) schedules its own work. For manual driver tests, call `Board::scan(now_ms)` every millisecond and `Board::poll()` frequently between scans until it reports idle. Each scan samples and debounces the matrix, even during an unfinished exchange. The [protocol](../firmware/dygma/defy/rp2040/src/lib.rs) retains the transmitted rows until confirmation. A new stable matrix can then be sent on the next service. Multiple pending service requests collapse to the latest scan. The synchronous host adapter drives the same protocol to completion.

The [shared SPI tests](defy-power.md#shared-spi-scheduling) add a third client to this model. The wired lab keeps GPIO 18 high and leaves the ready input alone.

Once the first matrix snapshot is confirmed, a change to a debounced key starts a write request immediately. That saves one status transfer and its rearm delay on each key change. The request still validates the armed status and waits for the grant, data reply and confirmation. Startup and resynchronisation retain the initial status check. Idle scans still poll for Neuron traffic because only the halves can supply the SPI clock. The debounce loop skips a row only when the new sample matches both the previous sample and the stable state.

The [driver](../firmware/dygma/defy/rp2040/src/board.rs) returns while waiting for the 131 µs rearm interval, SPI FIFO space, incoming bytes or LED DMA. It does at most eight FIFO iterations per call. Each Neuron transaction retains its chip select and buffer until completion or timeout. Service gaps can exhaust the 120 µs header or 440 µs slot deadline. Only LED initialisation still uses blocking SPI writes.

Run `cargo test -p defy-half --lib board::tests -- --nocapture` for the [register model](../firmware/dygma/defy/rp2040/src/board/tests.rs). Each byte now becomes readable after four simulated microseconds on the wire. The right hand test starts both scans together, presses at 50 ms and releases at 70 ms. With 10 µs service, the right and left PWM writes finished 2,000 and 2,430 µs after the respective 4 ms debounce intervals. With underglow enabled the longest modelled call took 34 µs on either half.

The sweep runs both initiating hands, 20 offsets from 0 to 950 µs on the opposite half and two service intervals. All 80 cases completed press and release without missing a scheduled matrix scan. With 10 µs service, the Neuron engine changed layer 471 µs after debounce, down from 621 µs. With 50 µs service, this fell from 851 to 651 µs.

| Service interval | Largest gap between PWM completions | Latest PWM completion after debounce |
| --- | ---: | ---: |
| 10 µs | 830 µs | 2,830 µs |
| 50 µs | 800 µs | 3,300 µs |

These results assume immediate Neuron dispatch and account for wire time and simulated register accesses. Actual CPU costs, USB contention, interrupt delays and visible LED latency remain unmeasured. Tests also cover a stable matrix change injected during a write, timer wrap, incomplete transfers, bus errors and repaint after a timeout.

### Delayed replies and recovery

The [register model](../firmware/dygma/defy/rp2040/src/board/tests.rs) snapshots the Neuron reply when chip select falls. For the USB contention tests, it defers rearming the SPI peripheral and separately delays dispatching received slots to the keyboard engine. One profile allows 60 µs for rearm and blocks dispatch for the first 500 µs of each millisecond. The other uses 120 µs and 900 µs. These are synthetic stress cases. The [USB and SPI replay](spis-timing.md#staggered-arrivals-and-usb-contention) explains the limits of predicting board timing.

Across 160 runs with both hands, 20 scan offsets and 10 or 50 µs service intervals, every press and release produced one PWM update per half. No matrix scan was missed. With the immediate write request the latest Neuron layer change fell from 1,900 to 900 µs and the latest PWM completion fell from 4,400 to 3,400 µs. The largest gap between halves increased from 820 to 900 µs. These times exclude the 4 ms debounce interval. A separate replay alternated 16 bouncing presses between hands at 16 ms intervals under the heavier load. The engine observed exactly 32 layer changes, each within 900 µs of debounce, and both halves returned to the base layer.

If the Neuron was still waiting for data after missing a write, its next OK could be the previous grant. The old half accepted this as a successful write, leaving a held layer key unreported. The [protocol](../firmware/dygma/defy/rp2040/src/lib.rs) now checks the reply during the write itself. A whole transfer of FF, the [Neuron default fill](../firmware/dygma/defy/neuron-wireless/src/spis.rs), retries that step with the original key snapshot. All steps in the exchange [share a budget of 16 retries](#brief-wired-interruptions). A malformed header or a seventeenth blank reply restarts the session. This assumes an unarmed transaction clocks FF and the Neuron ignores its input. Verify these electrical details on hardware.

Tests delayed rearm across each of the seven active half exchanges and four opposite half exchanges on press and release. All 22 short delays reached the correct layer and PWM by the 6 ms check after debounce. A separate 3,300 µs delay exhausted the budget on press and release. Each run counted one link error. Both halves recovered by the later checks without a blank frame. These timings come from the register model.

### Restart during a momentary layer

With the original one second timeout, the [restart simulation](../firmware/dygma/defy/rp2040/src/board/tests/restart.rs) showed a problem when a half stopped after its last poll at 79 ms. A physical release at 100 ms went unseen until 1,079 ms during a simulated watchdog outage. The other half continued displaying the held layer.

The [wired controller](../crates/dygma-split-link/src/wired.rs) now recognises the exact `DFY1ms` payload on the CONNECTED reply to its probe. Only that session gets a 50 ms inactivity timeout. A duplicate CONNECTED cannot change it. The prototype polls every millisecond, so this allows about 50 missed polls. The half starts a fresh handshake after a local gap of 25 ms and resends its stable matrix. The Neuron stops using speculative SPI replies at half the session timeout. Empty or unknown payloads retain the stock 1,000 ms timeout and 500 ms SPI limit. A changed socket or session must identify itself again. Both ends need the new firmware for the shorter timeout. Compatibility with a stock Neuron has not been tested.

In the same simulation the controller released the missing half at 129 ms. A switch still held through a restart was reported again after reconnection. A restart on the opposite side preserved the layer. The surviving side showed the correct key colours and underglow at 140 ms. All 32 cases checked both hands, either half restarting, gaps of 220 or 2,220 ms, a held or released switch and immediate or delayed service (120 µs rearm and 900 µs USB load per millisecond). A second press and release checked for stuck keys. The last key PWM completion and strip submission needed to restore the expected colours occurred within 34.7 ms of scanning resuming with the extra energy saving command, sampled every 50 µs. This excludes boot time, strip transmission and LED response. The simulated interruption begins between scans. The [SPI interruption tests](../firmware/dygma/defy/rp2040/tests/wired/interrupt.rs) separately cut each exchange before the first byte, between bytes or after the last byte on layer press and release. The controller processes the received prefix. Its last armed response is replayed once after the half restarts 220 ms later. All 516 cases recovered across timer wrap, including a further press and release. Electrical behaviour during a partial byte and actual scheduling pauses remain unverified.

### Underglow

The earlier working SPI strip package was `72102095e0500cb40223c1740f7f15ed5b0157f16f745565e14d497405f90d71`. This package and the [current strip build](#wired-lab-build) cap the strip request at 4 and set the key driver current register to 12. With [stock scaling](#stock-brightness) the new dim build produces strip values 0, 1 or 2 on a full channel. The earlier build produced 0 through 4.

The [ARM replay](../firmware/dygma/defy/rp2040/layout/replay.py) executes the stock GPIO setup from `BE9C` with an emulated allocator. `BEC0..BEC8` configures GPIO 14 as an output initially high. The gate at `E01C` drives it low on the disabled path and high immediately before frame generation. The Rust replay checks the PIO is configured before enabling power, a delay of at least 1 ms before the first DMA, 53 words per frame, all four channel limits and layer changes with either hand. Each half also passes all 40 injected switch positions with the strip enabled.

The [strip driver](../firmware/dygma/defy/rp2040/src/board/strip.rs) is opt-in through `Board::initialise_with_underglow(current, limit)`. This also requires exclusive PIO0, a 60 MHz system clock and verification of the board wiring and power limits. GPIO 17 remains untouched. The limit caps the configured strip brightness before RGBW scaling. It cannot guarantee a safe total current.

The [release trace](stock-half.md#reproduce-the-trace) gives these file offsets.

* At `1424..142E` the configuration selects pin 13, index 0 and 53 pixels. The table copied from file offset `35574` to RAM `200014EC` selects PIO0. Setup at `5420..555A` uses state machine 0, a joined transmit FIFO, left shifting and 32 bit automatic pulls. The descriptor at `20F18` points to four instructions at `20F20`. The divisor at `54B0..54FE` targets an 8 MHz instruction clock.
* The 53 iterations at `E060..E0CE` pass four scaled channels through `5394` to `53CC`. The latter packs green, red, blue and white in descending byte significance. The callback at `E0D4` goes through `53BC` and `53F8` to the DMA setup. The [RP2040 datasheet](https://datasheets.raspberrypi.com/rp2040/rp2040-datasheet.pdf) describes the PIO side set and shift registers. Unlike the [Pico example](https://github.com/raspberrypi/pico-examples/blob/master/pio/ws2812/ws2812.pio), the stock program drives the pin high during the stalled output instruction. Verify polarity at the strip itself.

Rust uses DMA channel 2 to send 53 words independently of SPI0. At 10 PIO cycles per bit the predicted wire time is 2,120 µs. After the FIFO empties the driver allows 350 µs for the final 40 µs word and latching. The initial 1 ms power wait and latch interval still require physical measurement. Intermediate changes coalesce while a frame is in progress. Rendering waits for the current SPI transfer to release chip select. A Neuron or radio transfer timeout resets SPI0 alone. A strip DMA fault, a strip transfer still pending at 4 ms or a reset of the DMA block disables the strip until reinitialisation. A strip fault leaves SPI0 available.

The release test compares all four PIO instructions. The model checks every pixel, the unused nibble, channel order, brightness, FIFO drain, latch delay, timer wrap, fault isolation and two strip updates on each half during all 240 timing trials. The 900 µs maximum gap above measures key PWM completion. The model does not measure visible strip latency or real bus contention.

### Stock brightness

The 16,384 byte `target/half/defy-bright-levels.bin` has SHA256 `0c63d2c3bee1f09671db3c9d3f1cc6f8a4ccd4058b2492fc0e403a5f68ae3f1c`. Both the key driver current register and the strip request limit are 255. The [hardware trial](neuron-flash.md#stock-brightness-on-hardware) used this exact package.

In the wireless 2.6.0 scanner, file offset `10418` dispatches command 20 with `[keys, strip, 0, 1]` to `D728`. The owner zero path through `212D4` reaches `D842..D8A2`. It uses `E830` to scale each request by 0.8 for the keys and 0.5 for the strip. The output paths at `E0EA..E14A` and `E060..E0CE` multiply each colour channel and truncate.

The [scanner](../firmware/dygma/defy/rp2040/src/lights.rs) applies the gain once, at output. It computes `channel × level × gain / 2550` using integer division with gain 8 for keys and 5 for the strip. Both accept all 256 levels. A channel at 255 reaches 204 on a key and 127 on the strip. Adjacent settings can give the same output. Palette values and previews keep the original colour.

The [ARM replay](../firmware/dygma/defy/rp2040/layout/replay.py) ran the stock command at all 256 levels with emulated ROM arithmetic. Rust tests cover all 65,536 channel and level pairs for each output. These checks establish the software range. Board current and light output remain unmeasured.

### Brief wired interruptions

Later builds [removed](connection.md#removed-diagnostics) this. Use `cargo flash-neuron --watch-half-links --device /dev/hidrawN` on the Defy configuration interface with SPI diagnostics. Stop with Ctrl+C. It samples once a second and reports changes in handshakes, expiries, overflows, rejections and unusual transfer lengths. It reports once when a socket has no regular transfers for a whole sample interval and once when transfers resume. It uses the 32 bit counts for two byte headers and 34, 66, 98 and 130 byte transfers because the 16 bit total saturates. A shorter interruption can go unnoticed. A quiet socket alone does not establish a reset. It does not record key positions. Use `--half-links` for a single snapshot. Rebooting resets the counters.

On 23 December 2026 the Defy returned from an update check at 00:45:32 AWST with four handshakes per side. After a reported left blackout, the 00:48:55 snapshot showed nine left and four right. USB stayed on the same connection throughout. A 130 sample watch caught another left handshake at 00:49:09. Both sides kept transferring, with no expiry, overflow or rejection recorded. These counters cannot identify whether the scanner restarted or the link retried. No update or reset ran during the watch.

At 17:57 AWST on 22 December the Neuron reported 29 left handshakes and five right. After a reported left blackout and repeated input, the count was 62 left at 21:47. It then rose to 63, 64 and 65 by 21:49. The right stayed at five. A fresh read at 22:27 showed the same counts and identical settings. No expiry, rejection or overflow was recorded. The samples establish repeated left handshakes. They cannot distinguish a cable fault, power interruption, scanner restart or a retry and do not timestamp the original blackout.

At 22:34 AWST on 22 December the Neuron `12efab1d` saved the restored settings with both scanners on `17bccf53…8605`. The left handshake count rose from two to three and the right from two to five across the save. Neither socket expired. The [save routine](../firmware/dygma/defy/neuron-wireless/src/nvmc/store.rs) erases three pages in 30 intervals of 10 ms. It waits for flash within each interval and yields between intervals. This can delay cable service. A handshake alone does not establish that the LEDs went dark.

With `014502d1…1a66` on both halves the owner reported that every save on `12efab1d` made all LEDs flicker. A simulation with 10 ms stalls separated by 100 µs of service produced a black strip frame 303,774 µs after the first stall. The 100 µs gap was a test input. The actual gaps were not measured.

The [save timing replay](../firmware/dygma/defy/rp2040/src/board/tests.rs) exercises both scanners over 45 start offsets. It allows 1,250 µs for each erase interval and 50 µs per written word with a 1 ms service window. Both halves stayed online, key and strip frames stayed lit and every simulated press and release reached the controller within 4 ms of debounce. On hardware the [revised Neuron](neuron-flash.md#neuron-radio-trial) saved 2,260 bytes in 840 ms. Handshakes rose from two to four on the left and five to six on the right without expiry, overflow or rejection. The replay does not account for all live reconnects.

The owner saw blue underglow turn off and back on while idle and while typing. A separate settings read over USB added no 34 byte transfers on either cable. USB runtime suspend time was zero. These observations do not identify the cause of the original flash.

On 22 December, 13 read only snapshots over 61 seconds on Neuron `a4e9362c` counted 121,518 short transfers on the left and 121,516 on the right. The 34 byte counts stayed at 4,257 and 3,371 respectively. No expiry, rejection or overflow appeared. This build cannot count fast reconnects. There was no visual confirmation of a flash during this sample.

The [reconnect test](../firmware/dygma/defy/neuron-wireless/tests/rejoin.rs) interrupts each simulated scanner separately and then both together with the sockets reversed. On the revised builds, each affected socket counts one more handshake and no expiry. A key and a strip LED on each side stay blue throughout. On hardware, compare the counters either side of a visible flash before drawing conclusions.

The [board test](../firmware/dygma/defy/rp2040/src/board/tests.rs) delayed the Neuron reply twice during a layer press. On the old scanner the strip driver queued an entirely black frame at 54,202 µs in the replay. An SPI error had reset the lighting as well as the connection. The revised scanner restarts the cable handshake and keeps its last valid lighting settings. A failed retry cannot extend the 300 ms deadline. Sleep, brightness and battery controls still apply. A separate [test](../firmware/dygma/defy/rp2040/tests/wired.rs) checks continuous faults across clock wrap.

The first reconnect build of `target/half/defy-bright-lab.bin` was 16,384 bytes with SHA256 `242967af68204598e5b26adb23208f25fb6feb6727e2ddde596764afc21852a3`. Keeping lighting packet decoding separate reduced the code to 11,744 bytes within the original four sectors. The [recovery test](../firmware/dygma/defy/neuron-wireless/tests/capture/recovery.rs) exercises the direct transition from the previous stock brightness build, including all 136 simulated interruptions on each side. The previous build is accepted only as an installed source.

On 22 December the owner confirmed the right update followed by the left on Neuron `6f4a4731`. Both readbacks matched all 221,184 bytes per half. Typing and layer colours worked after each update. The right connection count rose from five to seven within 12 seconds after the right update without an expiry, rejection or overflow. After the second Bluetooth timeout the wired counts stayed at six left and eleven right for over seven minutes. The counters restart on reboot and cannot establish what happened while Bluetooth was active. A recurrence of the idle blackout has yet to be correlated with a counter change.

On Neuron `fe2ba030` each cable recorded at least 255 handshakes in one 30 second Bluetooth typing session. The scanner now retries the same transfer when every received byte is `0xff`, the Neuron SPI peripheral's default reply. A whole exchange gets up to 16 extra transfers using the existing timer. Bad commands still restart negotiation. The test inserts 1,800 µs of blank replies every 7,500 µs, at 30 different offsets. The first offset used to trigger 228 errors. All offsets now preserve the lights and deliver 16 edges each within 4 ms of debounce. Longer interruptions still exercise the reconnect path. This is a simulated cause, not a measurement of time spent in S140.

On 22 December 2026 in USB mode with the same firmware and the original reconnect build, the left counter went from 11 to 12 between 11:00:00 and 11:01:30 AWST. The right counter remained at eight. Neither side reported expiry, rejection or overflow. Both links were active on the final read. A wired reconnect is therefore possible too. The logs cannot establish whether it was visible to the owner.

The revised `target/half/defy-bright-lab.bin` is 16,384 bytes with SHA256 `17bccf53613801eee055f692791c4d1a4886e7fa535f95a24fa63c9431e48605`. Its 11,756 bytes of code fit the same four sectors. The recovery simulation covers 136 interruptions per half from the previously installed `242967af…52a3` build. That image is now accepted only as a source.

Both halves were updated on 22 December with the owner confirming the right scanner via the left key and the left scanner via the right key. Both verified all 221,184 bytes. Wired typing and layer lighting worked. Between 15:32 and 15:35 AWST the connection counts stayed at five per socket following automatic USB return. The three [Bluetooth trials](neuron-flash.md#neuron-radio-trial) ended before typing. The timing replay does not establish that dropouts are fixed on a live Bluetooth connection.

### Loader handoff and offline layout

The [stock startup trace](stock-half.md#startup-and-clock) reaches runtime setup at `7C38` and clock setup at `5C0C`. The latter passes 12 to `76EC` for the watchdog tick. The paths through `5C6E` and `7890` use the USB PLL at 48 MHz and a 12 MHz crystal reference. Setup at `146C..1470` calls `340C`, `3C1C` and `4828` to request a 2,000 ms watchdog with debug pause. The main loop feeds it via `14E6`, `3414`, `3C24`, `4844` and `76FC`. The stock load calculation at `774C` uses 2,000 counts per millisecond. See the [Pico SDK watchdog implementation](https://github.com/raspberrypi/pico-sdk/blob/2.1.1/src/rp2_common/hardware_watchdog/watchdog.c) and the [RP2040 clock registers](https://datasheets.raspberrypi.com/rp2040/rp2040-datasheet.pdf).

Dygma’s [published loader 1.0.0](https://github.com/Dygmalab/Firmware-release/blob/acab66fdeed2367979a9b135a3bbebcca73bcc74/Defy/ks_bootloader_1.0.0.uf2) contains 74 blocks covering `0x10000000..0x10004a00`. In the [Unicorn replay](../firmware/dygma/defy/rp2040/layout/replay.py), offsets `6D8..716` prepare the information reply before I2C. The loader advertises program space starting at `0x5100`. The 2.6.0 seal places the program at `0x6000`. The [survey](../crates/defy-half-loader/src/lib.rs) checks ten invariant fields for this exception. At `6E6..6F0` the loader reads the fourth word, program version, from `0x10005018`. It varies with installed firmware and can be erased during recovery. Replaying stock, custom and erased seals confirmed this. Each tested single bit change to an invariant field stopped recovery before erase. The installed loader identity is unknown.

The read handler at `590` takes an eight byte region request. With offset `0x5000` and length 28 it returned the stock seal. Validation at `610` accepted the release and rejected separate changes to the seal and program. The replay supplies the I2C arguments, models the ROM copy and DMA CRC with Python and skips diagnostic printing. The loader selects the checksum ranges and compares the results.

The jump command at `68A` uses the supplied offset. With `0x5100` its vector reads at `0x10005200` and `0x10005204` both returned zero from package padding. Replay stopped before loading that invalid stack. With `0x6000` it reached stock reset. The [recovery model](../crates/defy-half-loader/src/lib.rs) takes the jump bytes directly from the validated seal, which must still specify `0x6000`. Both simulated sides restored the release with both profiles.

The normal boot fragment starts at `9CC` after validation. It disables SysTick, disables and clears interrupts in the NVIC, sets reset bits `0x01fbeda3` and reads the program offset from `0x1000500c`. With the stock seal the helper at `4E0` sets VTOR to `0x10006100`, loads MSP with `0x20042000` and branches to `0x100061f6` with PRIMASK clear. Replay stops there. The stock application never executes. The reset write sets bits and does not establish the previous register value.

The [Rust startup code](../firmware/dygma/defy/rp2040/src/board/boot.rs) assumes core 0, a parked second core, initialised RAM, idle peripherals and exclusive clock ownership. The inspection entry masks interrupts. Startup checks the reference selection, stable oscillator, inactive watchdog and reset reason. The loader sets reset bits without clearing existing ones. Startup accepts the mask above with any combination of DMA, I2C0 and I2C1 already in reset. It restarts PLL_USB and releases GPIO, pads and timer. The scanner resets DMA itself and leaves I2C untouched. All seven extra combinations passed ARM replay. The prepared path requires released peripherals and a locked USB PLL with the expected factors.

Startup switches the system clock to the reference before configuring the PLLs. Assuming 12 MHz input, feedback divider 100 and post dividers 5 and 4 give 60 MHz for PLL_SYS. PLL_USB uses 5 and 5 for the 48 MHz peripheral clock. Each wait is bounded and startup checks that the microsecond counter advances before enabling the watchdog or driving pins. Failure after a clock change can leave a partial configuration. No rollback to the loader is implemented.

The [wired scheduler](#idle-and-wake) skips missed ticks without drifting. It feeds the two second watchdog at intervals of at least 100 ms. The watchdog monitors loop progress, so communication errors alone do not trigger reset. The watchdog is armed after clock checks and before board initialisation. A failure before arming cannot rely on a watchdog reset.

#### Watchdog recovery

The published loader loop at `988..9AA` checks a command flag and the hardware timer. With the flag clear the replay reached command handling at 199,999 µs and application validation at 200,000 µs. These times are counter readings. Loader startup consumes some of that window. A simulated `B` at 50 ms left the command flag at `0x20000933` set and the loader still serving commands at 3 seconds. The replay models the divider, command dispatch table and I2C input and skips peripheral setup and status lighting. With no command the valid release reached the jump path. Damaging the seal or program separately reached the command loop at `9E4`.

The [RP2040 datasheet](https://datasheets.raspberrypi.com/rp2040/rp2040-datasheet.pdf) describes scratch persistence in section 4.7.4 and the special boot marker in section 2.8.1.1. On hardware or forced reset, arming writes `DFY1` into scratch 4. A timer reset with that marker permits one retry. Arming on that retry writes `DFY0`, which stays spent for the first ten seconds. The combined RF and dock scanner writes `DFY1` again on each feed once it has run for ten seconds, so a later crash gets its own retry. A crash within ten seconds of a retry still stops. A crash that repeats after ten seconds keeps restarting. The other scanner packages keep a single retry. Neither marker requests a ROM jump. A second timer reset, an unknown timer marker or both reason bits set stops startup before register writes. The inspection entry stops with the handoff error in register R0.

On both sides replay injected an SPI startup failure after arming, checked the watchdog load and reset selection, then modelled expiry by carrying scratch 4 into a fresh instance with the timer reason set. It exercised both successful and failed retries, a second expiry and a clean restart. The reset model validates the custom package on restart. Actual watchdog expiry, scratch retention through the installed loader, reset wiring and the available command window need hardware verification.

#### Startup and exception stops

The [inspection entry](../firmware/dygma/defy/rp2040/layout/main.rs) never returns. Startup errors put codes 1 through 8 in R0. Exception handlers read IPSR and add 64. The panic stop uses 255. The common stop masks interrupts and branches in place without feeding the watchdog. R0 is a debugger aid and is lost on reset. Before watchdog arming, a stop requires an external reset. After arming, recovery depends on the watchdog continuing to tick. A stop does not cancel hardware transfers or switch off LED power.

The linker keeps 48 vector words and three code pointers in the nonloadable `.inspection` section. The packager puts the vector words at `0x10006100`. The three diagnostic pointers remain outside the package. On each side under both reset states, both handoff paths and both strip settings, replay entered 37 exception handlers and the panic stop before startup and again after a watchdog feed. All 1,216 entries preserved their expected stop code over 128 instructions with no peripheral writes or stack use by the handler. The harness sets IPSR and starts each handler directly. It does not simulate processor exception stacking, interrupt delivery, a failing stack during exception entry or the Rust panic machinery. The layout check rejected all 54 mutations of the vector words, code pointers and section header.

#### Inspection build

The [inspection ELF](../firmware/dygma/defy/rp2040/layout/layout.x) links both LED paths and the wired loop. **It has no boot stage, loadable vector table or package seal. Do not install it.** The entry reads current and brightness from the packaged settings after clearing BSS. The code window starts at `0x10006200` after reserving 256 bytes each for boot stage and vectors. Its exclusive upper bound `0x1003aee4` is the end of the published program. The first 192 bytes of SRAM and both scratch banks are excluded. The stack has a separate 16 KiB region ending at `0x20040000`. These are provisional budgets.

Run from the repository root in the project Nix shell.

```sh
RUSTC_BOOTSTRAP=1 RUSTFLAGS="-Zemit-stack-sizes" cargo build -Zbuild-std=core \
  --locked --release -p defy-half --features layout --bin half-layout --target thumbv6m-none-eabi
python3 firmware/dygma/defy/rp2040/layout/check.py target/thumbv6m-none-eabi/release/half-layout
```

The [layout check](../firmware/dygma/defy/rp2040/layout/check.py) accepts only three loadable segments with the intended addresses and permissions. On 21 December 2026 the ELF contained 11,736 bytes of code and constants, 416 bytes of zero initialised static RAM and no initialised data. The 33 compiler stack records totalled 10,284 bytes with a largest frame of 4,832 bytes. The sum is a screening check. It does not establish actual peak stack use or account for unreported frames, recursion or interrupts. Seven modified layouts failed inspection, including attempts to place a segment at the start of flash.

Run the replay with `uv` and a local mirror of the release history. Both input files are pinned by SHA256.

```sh
mkdir -p target/half
git --git-dir=official/boot-audit/firmware-history.git show \
  acab66fdeed2367979a9b135a3bbebcca73bcc74:Defy/ks_bootloader_1.0.0.uf2 >target/half/ks.uf2
uv run firmware/dygma/defy/rp2040/layout/replay.py \
  target/thumbv6m-none-eabi/release/half-layout target/half/ks.uf2 \
  'official/Firmware-release/Defy/Wireless Neuron/2.6.0/keyscanner.bin'
```

A Cortex M0 instance validates the sealed program and executes either the normal loader jump or the command jump. The CPU loads the initial stack and entry from the packaged vectors. RAM begins filled with `A5`. The entry masks interrupts and clears exactly the linked BSS. Replay checks the stack pointer, all 416 cleared bytes, the reserved prefix and the next 32 bytes. A guard page sits below the stack. The peripheral model supplies either the loader reset mask or prepared hardware and advances the timer on reads. Both reset states passed on each side with a key press spanning timer wrap, a release, key LED output and a watchdog feed. The right side also submitted strip DMA. Stack patterns changed across at most 8,716 bytes. Eleven injected startup failures stopped with the expected error codes. These checks cannot measure physical latency or establish electrical behaviour.

## Wired prototype

The [RP2040 library](../firmware/dygma/defy/rp2040/src/lib.rs) takes five sampled switch bytes and debounces each bit independently. The [switch timing](defy-power.md#switch-timing-across-both-halves) depends on the connection and any recent bounce. It exchanges SPI frames with the existing Neuron controller, sends changed rows and reads one pending packet per service. It stores ten layers of 35 key and 53 underglow indices, a 16 entry RGBW palette and independent brightness levels. The [shared renderer](../crates/keyboard-lighting/src/lib.rs) with the [Defy packet and LED mapping](../firmware/dygma/defy/rp2040/src/lights.rs) handles layers, Rainbow, Rainbow Wave, local Stalker trails and solid RGBW colours. The three animated effects share a speed setting from 25% to 200%. Rainbow offsets wrap at 255 colour steps. Animations use the half’s local clock with a 16 ms refresh interval. The halves can differ in phase following a restart. The sleep command blanks illumination and keeps switch wake enabled. A brightness update can restore it.

### Energy saving and wake

The Neuron forwards the saved `power.battery_saving_mode` byte as command 42 on each wired connection and forwards changes to connected halves. Pending changes coalesce. The socket sends configuration, host status and any pending scan interval first. Only boards compiled with battery support produce the setting event. The RF replay shares the command number.

The [idle timers](lighting-stock.md#automatic-idle-lighting-and-side-sleep) default to ten minutes when fully wired and five minutes otherwise. True sleep defaults to off. When enabled, its default delay is one more minute after the wireless lights go out. A fully cabled keyboard never requests side sleep. In the [wired test](../firmware/dygma/defy/rp2040/tests/wired.rs) with one second for each timer, the controller requests sleep at 2,002 ms. A layer press at 2,040 ms cancels sleep at 2,045 ms and activates that layer on either hand. The simulated scan continues while dark.

The lab half skips animation updates at zero brightness. When saving is enabled, a supplied battery level of 20 percent or less turns off the underglow and leaves the key LEDs available. This is our policy. Bazecor describes the threshold but the stock reduction has not been verified. A link reset retains the local reading. A fresh boot starts with no reading. The lab application has no physical battery input or charging control. It uses processor wait between events. Actual current, sleep and wake remain unmeasured.

### Firmware status displays

On KeyHoarder halves command 21 uses payload bytes 4 and 5 for animation speed in little endian order. For Rainbow, Rainbow Wave and Stalker zero selects 100% speed. Layer mode ignores these bytes and applies the new colours immediately. The controller sends zero for the reserved flag and timing bytes in layer mode.

The Defy and Voyager both offer layer colours, Rainbow Wave, Rainbow, Stalker, red, green, blue, white and off. The [Defy status displays](../firmware/dygma/defy/rp2040/src/status.rs) stay out of the Configurator picker and ordinary effect cycle. Existing low level mode numbers 9 and 10 remain available for compatibility. A local `Half::set_status` takes priority over the controller. Clearing it with `None` reveals the latest controller selection. Sleep and brightness limits apply throughout.

The battery packet carries a spare byte. Each half needs a local reading via `Half::set_battery`. Missing or invalid readings leave the display dark. The thresholds of 20, 40 and 70 percent and the 160 ms charging interval follow Dygma’s split BatteryStatus source. The inner column positions 6, 13 and 20 are our choice. Pairing shows five channels, saved and connected indicators, advertising and erase feedback following Dygma’s BluetoothPairing source. Pulse shapes and timing are approximate. The erase indication only changes lights.

These displays have host tests with simulated readings. The lab build lacks battery sensing, charging control and a live Bluetooth connection. The controller sends inactive pairing data. Actual colours and positions still need checking on hardware.

### Idle and wake

The [stock and Rust scanner comparison](defy-power.md#comparing-the-scanners) covers clean presses, bounce, rapid taps and idle activity.

The [ARM loop](../firmware/dygma/defy/rp2040/src/board/idle.rs) samples the matrix once at startup. When raw and debounced rows are clear, all rows drive low and the eight column inputs enable low level interrupts. A press wakes the core, restores the row outputs and starts a scan. While any switch is held or settling, a 1 ms timer drives scans. The wired loop allows 4 ms for clean changes and 5 ms for bounce. This also detects additional keys on a held column. The timer runs across counter wrap.

Core 0 uses `DSB` and `WFI` with interrupts masked. Pending enabled interrupts wake the core without entering the exception stops. Timer alarm 0 covers deadlines including the 131 µs Neuron rearm delay. [DMA IRQ 0](https://github.com/raspberrypi/pico-sdk/blob/master/src/rp2040/hardware_regs/include/hardware/regs/intctrl.h) wakes it for key LED receive completion on channel 1. The timer also bounds the wait if an interrupt is lost. Short SPI transfers still require FIFO service. A sleep command permits 8 ms between idle link checks. A switch can wake the half earlier.

In 100 ms of ARM replay each idle half sampled once and sent one matrix snapshot. With one 15 ms press each half scanned 22 times and sent initial, pressed and released rows. The replay checks both edges arrive within 6 ms of the simulated switch transition, including wake from sleep. A separate run on each hand rejected a 500 µs pulse, then reported two overlapping presses and releases on the same column in order. It models the interrupts and timer. It cannot measure real latency, current draw or electrical behaviour.

Each half initiates SPI transfers. The lit build services the wired link once per millisecond. The new keys build allows 8 ms only on a quiet link with all switches released. It requires an online session and a fresh READY. A column interrupt wakes it immediately. In the idle replay on each hand there were 20 two byte headers over the last 80 ms. No such extra wait applies to the lit build. Idle scans read a second status because the first reply was already armed. This uses the existing wiring without assuming a spare interrupt pin. The [integration test](../firmware/dygma/defy/rp2040/tests/wired.rs) gives the idle half the first turn on every tick. After the engine switches layer, the idle half selects the new colours on its next tick for press and release, either initiating hand and both socket assignments. The test also covers a corrupted slot and a Neuron reset across timer wrap.

The [paired ARM tests](../firmware/dygma/defy/rp2040/layout/replay.py) boot two copies of the same package and relay their SPI transactions to a [native Rust controller](../firmware/dygma/defy/rp2040/examples/half-peer.rs) using the normal split link and keyboard engine. The tests run with either hand holding a momentary layer, with and without strip output. They verify matrix state, layer, key PWM and strip frames before, during and after the press. Timers advance on register reads and simulated waits. The CPUs alternate at 100 tick intervals. Key LED DMA takes 800 simulated microseconds and strip DMA completes immediately. Use the separate timed register model for latency estimates.

The simpler wired test rearms immediately. The register tests above also simulate delayed replies. Actual transfer spacing, scan load, LED refresh, power and visible latency remain unmeasured. The [two strip trial](neuron-flash.md#both-strips-on-hardware) confirmed cabled typing and layer colours with both scanners running this package. Charging and radio require separate board work.

## Repeat the checks

Use the [stock download and checksum](stock-half.md#reproduce-the-trace) first. Each ignored test loads the local release directly.

```sh
cargo test --locked --release -p defy-half -p defy-half-loader -- --include-ignored
cargo clippy --locked -p defy-half -p defy-half-loader --all-targets -- -D warnings
cargo build --locked --release -p defy-half-loader --target thumbv7em-none-eabihf
RUSTC_BOOTSTRAP=1 cargo build --locked -Zbuild-std=core --release -p defy-half --target thumbv6m-none-eabi
```

The project Nix shell supplies Rust sources for building the RP2040 core. Run the lab script above to exercise the real candidate in the rollback test. Without `DEFY_HALF_CANDIDATE` that test uses a small synthetic image.
