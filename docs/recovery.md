# Wireless Neuron recovery and first trial

**[USB entry and return](physical-recovery.md#observed-usb-cycle) passed with stock firmware intact. Recovery after an interrupted upload remains untested on hardware.** The [fourth wired trial](physical-recovery.md#fourth-wired-rust-trial) left the Neuron running Rust with a volatile configuration. This [stage 3](../PLAN.md#3-establish-safe-startup-and-recovery) assessment uses passive USB observations and offline simulation. Do not use the everyday keyboard to discover the erase boundary.

The [historical N2 binary](n2-bootloader.md) can program erased MBR words on startup and rewrite the final page when entering update mode. Its unsized erase reaches `0x77000`. [Historical command replay](neuron-flash.md#historical-command-replay) accepted both Rust flasher streams with sized application erases. A terminated empty length selected unsized erase and returned success. [CRC32 identification in QEMU](n2-bootloader.md#identifying-historical-code-by-crc32) distinguished the historical code and synthetic MBR values independently. The [live CRC comparisons](physical-recovery.md#live-crc-identification) support historical N2 at `0x77000`. The [interruption rehearsal](neuron-flash.md#persistence-upgrade-in-qemu) assumes successful loader re-entry.

For an offline [backup rehearsal](history/focus-storage.md#interrupted-export-repair), run `CARGO_NET_OFFLINE=true cargo check-recovery --replay <export.json> --repeat-cuts`. This tests interrupted saves and repairs in RAM without opening USB.

## Passive USB checks

Keep the Neuron in application mode. Set `export_json` and `private_copy` to the paths of the original Bazecor export and a separate owner only copy. Run on Linux from the repository root.

```sh
release='official/Firmware-release/Defy/Wireless Neuron/2.6.0/Wireless_neuron.hex'
radio=official/NeuronWireless_defy/libraries/rf_host_device/rf_host_device/bin/rf_host_device.hex
cargo check-recovery "$release" "$radio" "$export_json" "$private_copy"
```

The [checker](../tools/neuron-inspect/src/recovery.rs) reads Linux sysfs and local files. It has no serial dependency in this configuration. It never sends Focus or bootloader commands. On 17 December 2026 it verified the following.

* Both stock file hashes and the reconstructed 178,008 byte package matched.
* One application at `35ef:0012` matched both descriptor fixtures and had a CDC ACM driver binding.
* The two JSON files were distinct, byte identical and matched the connected serial. The checker found 36 distinct command entries and checked the expected lengths of custom keys, macros, palette, color map and default layer plus presence of superkeys. It does not certify all settings or compare them against live settings.
* Available Linux kernel logs from 7 September to 17 December included 38 application enumerations and no `35ef:0013` bootloader enumeration. Log retention limits this observation.

On 18 December 2026 the passive recheck confirmed the same stock fixtures, CDC ACM interface, backup copies and package hashes. The following commands can run without a mode change. The first reads cached Linux sysfs descriptors and bindings. The second reads only the backup identity and kernel journal input. Keep raw journal lines private. Include all vendors so another device on the same port breaks the sequence.

```sh
cargo check-recovery --identify
journalctl --quiet --no-pager _TRANSPORT=kernel \
  --grep='^usb [^ :]+: (New USB device found,|SerialNumber: )' \
  -o json --output-fields=_BOOT_ID,MESSAGE | cargo check-recovery --history "$export_json"
```

* The current device was `35ef:0012` with USB revision `0100`. A descriptor hash or USB revision can identify a captured interface. Neither establishes the bootloader build.
* All 38 retained application sightings matched the private backup identity. There were zero bootloader sightings and zero candidate cycles. History requires matching application serials around a bootloader observation on the same port within one boot. A conflicting bootloader serial disqualifies the cycle except for the historical twelve zero placeholder on PID `0013`. Journal entries lack full descriptors, so this is port correlation only. Missing records, reused ports or a missing bootloader serial limit the inference.
* If `0013` is already present, `--identify` can report its descriptor fingerprint without a running application. It checks the descriptor VID, PID and lengths and requires a CDC ACM binding for success. The watcher now applies these checks and rejects conflicting serials. A missing bootloader serial leaves only path correlation. The watcher also permits the twelve zero placeholder for port correlation only when all 93 bytes match the [captured N2 descriptors](n2-bootloader.md#captured-usb-descriptors-in-qemu). A changed notification interval fails this check. The first physical fingerprint was captured on 19 December 2026. See the [observed cycle](physical-recovery.md#observed-usb-cycle).

An optional `--watch 30` suffix passively samples every 100 ms for up to 30 seconds. It expects the same USB path to show `35ef:0013` and then `35ef:0012` with the original serial, descriptors and CDC binding. It can miss short transitions. It rejects ordinary application reconnects and times out with a nonzero exit status when no cycle occurs. A two second passive run timed out as expected. Only synthetic tests have observed the full sequence. A successful observation would demonstrate enumeration and return only. It would say nothing about memory changes or the ability to restore a broken application.

**Do not trigger a mode change to satisfy the watcher.** [Dygma's reset guide](https://support.dygma.com/hc/en-us/articles/22654356564893-How-can-I-reset-my-Dygma-Keyboard) warns of factory reset. It does not establish when settings are lost or document a safe exit without an upload. The standalone uploader sends its [application start request](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/nRF-flasher.js#L333-L342) after programming. Its use in isolation is unverified. [Bazecor recovery](bazecor-recovery.md) can advance automatically and skip backup creation. Leave both uploaders closed during any future approved observation.

## Bootloader identity in application mode

**The installed build and address remain unknown.** On 18 December 2026 the connected application matched the USB and HID fixtures and private backup. The kernel history still contained 38 matching application sightings and zero bootloader sightings. This investigation used cached sysfs data, previous Bazecor logs, source and the public release. No serial port was opened. Neither candidate base can be ruled out.

The full passive check above compares the pinned HEX against the [cached Focus help list](../fixtures/defy-usb/focus-help.txt). It matched all 89 distinct names in 21 groups from the 17 December Bazecor incoming data log. Blank lines separate groups. The fixture excludes the final protocol marker, timestamps, settings and identifiers. The check looks for each group followed by a zero byte. This establishes that those strings occur in the release. It cannot prove that every command is advertised or that the installed code is byte identical.

| Observation | What it identifies |
| --- | --- |
| USB revision `0100` | The 2.6.0 template at `0x50048` already contains this value. [TinyUSB initialisation](https://github.com/Dygmalab/Adafruit_TinyUSB_Arduino/blob/492de6fd902d850b9440ccbd56836c9c8b78c276/src/arduino/Adafruit_USBD_Device.cpp#L286-L299) sets the class bytes to `EF 02 01`, completing the match with the cached descriptor. The [historical loader](n2-bootloader.md#usb-and-acknowledgements) independently uses `0100`. |
| Application USB serial | The routine at `0x3E0B2` reads the two [FICR DEVICEID words](https://github.com/Dygmalab/Adafruit_TinyUSB_Arduino/blob/492de6fd902d850b9440ccbd56836c9c8b78c276/src/arduino/ports/nrf/Adafruit_TinyUSB_nrf.cpp#L84-L91). It identifies the chip and could support a private vendor lookup. |
| `version`, `hardware.firmware`, `hardware.version` | Package, Neuron build and product respectively. The [hardware handler](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/universalModules/Focus.cpp#L31-L92) also has two unadvertised side queries. [Chip information](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.cpp#L318-L341) contains factory information only. |
| `upgrade.keyscanner.isBootloader` and `upgrade.keyscanner.getInfo` | The [upgrade handler](https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L130-L232) targets the halves. The separate `upgrade.isReady` checks update state. Avoid all upgrade commands. |
| Raw HID and CDC | [Defy HID setup](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/KeyboardioHID/src/hidDefy.cpp#L154-L171) installs no GET_REPORT handler for querying the loader. The [CDC control handler](https://github.com/Dygmalab/Adafruit_TinyUSB_Arduino/blob/492de6fd902d850b9440ccbd56836c9c8b78c276/src/class/cdc/cdc_device.c#L358-L416) handles line coding, control lines and break. |

### Why settings cannot distinguish the layouts

The released application resolves the base internally at `0x3F446..0x3F46E`. It reads `0xFF8`, falls back to `0x10001014` if erased and finally uses chip size if both are erased. The [EEPROM calculation](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/EEPROM/EEPROM.cpp#L147-L168) subtracts `0x2000`. Moving the base changes the backing address while retaining the same capacity.

The [Focus storage handler](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/plugin/EEPROM-Settings.cpp#L218-L255) uses the storage driver's logical length. The tagged Defy inherits a zero length. In the release, `eeprom.contents` branches at `0x48514` to the end of line check at `0x48542` and returns without a data loop. This explains the empty response. At `0x48522..0x48532`, `eeprom.free` negates the allocated count from `0x20009BC4`. It cannot measure free physical flash. `settings.crc` covers storage allocation sizes. None returns the resolved base.

Do not try commands merely because they take no arguments. For example, [wireless.rf.syncPairing](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/RF_manager/Radio_manager.cpp#L122-L133) sends a proposed RF address when called without data.

## Evidence still needed from Dygma

For the standard Defy Wireless Neuron running package 2.6.0 and Neuron 2.2.1, ask Dygma to confirm the following before considering any hardware test.

1. Can the physical button expose USB `35ef:0013` without erasing EEPROM, pairings or bonds, and exactly when does the factory reset take effect?
2. Is there a supported way to leave that mode and resume an intact application without an upload or any flash write? Does it still enumerate if application USB is broken?
3. Can the installed bootloader build, base address and accepted erase ranges be identified from normal USB mode or manufacturing records? Does the sized erase honour the requested page span and preserve the RF host, FDS and EEPROM?
4. Does this unit use the [published N2 code](n2-bootloader.md#provenance) or a later revision? Confirm the USB reply framing, watchdog state at handoff and any writes to the MBR or `0x7F000`.

Without a documented safe entry and exit, stop at the passive checks. Verifying a real rollback requires a separate authorised write trial.

### Vendor enquiry draft

> I use a standard Dygma Defy Wireless Neuron on firmware 2.6.0, Neuron 2.2.1, nRF52833. I want to verify recovery over USB without uploading anything, resetting settings or losing pairing. Can you match the application USB serial derived from FICR DEVICEID to a factory bootloader build, base and image hash? Can any subsequent update have replaced it? Is there a documented read only query in normal application mode?
>
> Does pressing the physical boot button, connecting USB while holding it, waiting in bootloader mode, or exiting without an upload write or erase any flash? If there is a safe sequence, what are the entry, timeout and exit steps, and does recovery work if the application cannot enumerate?
>
> Does this unit match the published Defy n2_bootloader_1.0.0.hex at 0x77000 or a different build, possibly at 0x75000? Can you share its source or binary, reply framing, watchdog behaviour and conditions for writes to the MBR and final flash page?
>
> Which image starts and erase ranges does this revision accept? In particular, does it support application only updates at `0x2E000` while preserving the RF host at `0x27000`? Please confirm the bootloader base, page rounding, protected regions, and how FDS, EEPROM and bonds are preserved.

## Preserve the stock setup

1. With a working stock application, use Bazecor **Preferences > Backups > Export Backup**. Keep a dated copy outside the repository. Check that the JSON is readable and contains the expected keymaps, layers, macros and lighting data. Keep the original unchanged. Bazecor also creates automatic backups when saving changes. See [Dygma's export instructions](https://support.dygma.com/hc/en-us/articles/28094167317405-One-half-of-my-keyboard-doesn-t-turn-on) and [backup selection guide](https://support.dygma.com/hc/en-us/articles/15335217041949-My-layers-have-disappeared-how-can-I-restore-them).
2. Keep the exact [Wireless Neuron 2.6.0 release](https://github.com/Dygmalab/Firmware-release/tree/5c1481774b8b17c68daf6d7106c6aa80e4e7adca/Defy/Wireless%20Neuron/2.6.0) available offline. Verify the recorded SHA256 and run the offline comparison. Select only `Wireless_neuron.hex`. Leave `keyscanner.bin` unused.
3. The HEX covers the radio host, padding and application. It omits S140, the MBR, bootloader, UICR and saved state. A Bazecor export has no demonstrated coverage of Bluetooth bonds, radio pairing or raw flash. Confirm preservation separately before risking any of these. No device flash dump exists.

## Recovery if the application cannot enumerate

[Dygma's recovery guide](https://support.dygma.com/hc/en-us/articles/15268333842333-I-can-t-flash-the-firmware-of-my-Dygma-Defy-or-Dygma-Raise-2) describes the standard Neuron and warns of a factory reset. For an approved rehearsal, have another keyboard available, disconnect other Dygma devices, switch the wireless halves off and leave them detached. Verify the enclosure and board revision first.

The documented physical method uses the button aligned with the small side hole. Dygma describes opening the disconnected enclosure, removing the PCB and holding that button while connecting the computer cable directly. Treat this as disruptive even before an upload. The [official flasher](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/main.js#L62-L105) expects USB `35ef:0013` in bootloader mode and `35ef:0012` in application mode. The [physical USB check](physical-recovery.md#observed-usb-cycle) recorded both IDs. See [Return to stock](../README.md#return-to-stock) for the two Bazecor flashes. Stop if the expected device cannot be identified. The guide's UF2 drive instructions apply to the separate wired model.

## Software entry can erase settings

**Treat bootloader entry itself as destructive.** The following sequence comes from the pinned stock sources. It occurs before the host requests an image erase. The [stock binary replay](n2-reboot.md#software-entry-in-qemu) confirms the erase request on both tested activation paths. The opt-in Rust command writes a separate request page.

1. In the [Focus upgrade plugin](https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L74-L137), `upgrade.start` resets the halves and checks their status. Only when `flashing` is set does `upgrade.neuron` call `Runtime.rebootBootloader()`. Avoid these commands during inspection.
2. The [wireless board](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.h#L166-L177) selects [nrfBoot](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/driver/bootloader/nrf/NRF.h#L19-L29). It calls `EEPROM.erase()` before USB detach. This [requests an erase](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/EEPROM/EEPROM.cpp#L438-L466) of both configuration pages and waits for completion if accepted.
3. Before reset, the driver requests an update through [bootloader_util.cpp](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/universalModules/bootloader_util.cpp#L38-L79). If the record differs, the [save routine](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/universalModules/bootloader_util.cpp#L172-L239) erases the entire [SDK settings page](memory.md#settings-and-mbr-parameter-pages) at `0x7F000` and writes a 16 byte record containing a version, size, CRC and update flag.

The [tagged CDC callback](https://github.com/Dygmalab/Adafruit_TinyUSB_Arduino/blob/492de6fd902d850b9440ccbd56836c9c8b78c276/src/arduino/Adafruit_USBD_CDC.cpp#L249-L265) calls a DFU hook on a 1200 baud disconnect. The [nRF implementation](https://github.com/Dygmalab/Adafruit_TinyUSB_Arduino/blob/492de6fd902d850b9440ccbd56836c9c8b78c276/src/arduino/ports/nrf/Adafruit_TinyUSB_nrf.cpp#L79-L82) leaves the reset call commented out. Do not rely on this for recovery.

A [later nRF change](https://github.com/Dygmalab/Kaleidoscope-Dygma/commit/943e61c473cef32e7bb1ee2b7e1c9457a0f25720) removed an application erase call because the bootloader handles erasure. It is outside the pinned 2.6.0 revision and does not identify the trigger, affected pages or installed build. Do not assume that avoiding host writes makes entry safe.

## Why the updater is still blocked

The [Bazecor update action](https://github.com/Dygmalab/Bazecor/blob/d1760feba50b827e5d3eb7c988b3a5ad037f7f66/src/renderer/controller/FlashingProcedure/actions.ts#L270-L290) passes an erase pairing option to the [nRF52833 uploader](https://github.com/Dygmalab/Bazecor/blob/d1760feba50b827e5d3eb7c988b3a5ad037f7f66/src/api/flash/defyFlasher/NRf52833-flasher.ts#L42-L177). The following ranges exclude the end address. These are host requests. The bootloader behaviour is unconfirmed.

| Operation on the 2.6.0 package | Range or effect |
| --- | --- |
| Firmware data | `0x27000..0x52758`, 178,008 bytes |
| Erase with `erasePairings = false` | `0x27000..0x72000`, 75 pages of 4096 bytes |
| Erase with `erasePairings = true` | Starts at `0x27000` and supplies no length. The installed endpoint is unknown. |

The [two tagged GitHub flasher releases](installed-uploader.md#dygmalab-github-flasher) both select unsized erase even with `false`. Both [factory packages](installed-uploader.md#factory-tools) inspected also request unsized erase. The following applies only to main. The [standalone CLI](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/main.js#L31-L56) requires a second argument of `true` or `false` and [passes it explicitly](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/main.js#L96-L105) as `fullErase`. The library's default of `true` applies only to callers that omit the flag. The same two host requests apply. Neither option prevents the earlier software entry erase.

The uploader concatenates records from the first address and advances by bytes sent in blocks up to [4096 bytes](https://github.com/Dygmalab/Bazecor/blob/d1760feba50b827e5d3eb7c988b3a5ad037f7f66/src/api/flash/flasherConstants.ts). Gaps must be explicit. A shorter image or a higher start address still leaves the sized erase ending at `0x72000`. The [standalone flasher](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/nRF-flasher.js#L182-L336) describes a CRC command. The inspected upload loops do not establish a successful final CRC comparison or provide flash readback.

The tagged [SDK configuration](https://github.com/Dygmalab/NeuronWireless_defy/blob/Defy_v2.6.0/src/sdk_config.h) allocates three FDS pages with two pages reserved above them. [EEPROM.cpp](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/EEPROM/EEPROM.cpp#L115-L168) places two EEPROM pages below the bootloader. Two candidate layouts require resolution.

| Bootloader start | FDS | EEPROM | Impact of sized erase |
| --- | --- | --- | --- |
| `0x75000` from the [N-2 overwrite fix](https://github.com/Dygmalab/NeuronWirelessLibs/commit/93fc02a81200489063f5d7311ac461f6e6e148bd) | `0x70000..0x73000` | `0x73000..0x75000` | First two FDS pages overlap |
| `0x77000` confirmed in the historical N2 binary | `0x72000..0x75000` | `0x75000..0x77000` | No overlap if the bootloader honours that range |

## Approval and rollback checklist

* [ ] Verify installed bootloader address, page rounding, accepted image start and protected regions. Account separately for entry, erase and upload effects on RF, FDS, EEPROM and the final two pages. Obtain evidence from the exact bootloader or a matching spare. Never unlock or erase to obtain a dump.
* [ ] Record the exact updater version, target identity, package hashes, erase and write ranges, validation method and physical recovery path. Review the backup and obtain explicit approval before any disruptive rehearsal.
* [ ] On a matching spare, demonstrate bootloader entry independently of Focus and restore the pinned stock Neuron package with a verified Neuron only operation. Dygma's guide also describes older images, side flashing and pairing steps. Exclude those from this port. Stop if the updater requires rewriting the halves or erasing pairings.
* [ ] Verify application enumeration and Focus versions against the baseline. If settings need restoration, select the saved export in **Preferences > Backups > Load Backup**. Check both stock halves, layers, macros, lighting, RF, Bluetooth bonds and a cold start. Record what survived and what required restoration.
* [ ] Review the candidate and recovery evidence and obtain approval for the specific trial. Roll back on failed enumeration, unexpected resets, missed releases or unreliable input. If the bootloader also fails to enumerate, stop and seek Dygma support.

## Backup evidence on 17 December 2026

Use the user supplied Bazecor JSON in the workspace as the settings restore source after an approved rollback. It parsed successfully. Its Neuron ID matched the connected USB serial. The export contained 36 command entries including 800 custom keymap values, macros, superkeys, lighting and wireless preferences. A separate copy was verified outside Git with owner access only. The read only Focus query `eeprom.contents` returned an empty payload and supplied no usable raw backup. Keep arguments out of this query. The [compiled handler](#why-settings-cannot-distinguish-the-layouts) omits both loops, but the source includes a write path for builds with nonzero storage length.

No pairing database, Bluetooth bonds or complete device image have been verified. Keep settings files and device identifiers out of commits.

## Live settings restore on 19 December 2026

After [stock software entry](physical-recovery.md#stock-software-entry-over-usb) and a power cycle, the owner reported QWERTY and no lights. Direct Focus reads found 26 of 35 numeric settings differed from the private export. Nine already matched. This comparison is against the saved export. No live snapshot was taken before entry.

With separate approval, a temporary Rust client verified the USB identity, stock versions and matching backup copies, then restored the 26 changed settings over CDC. It sent Superkeys before the keymap, skipped the pairing action and finished with `led.mode 0` as Bazecor does. A fresh serial connection read all 35 settings directly and matched every numeric value. Lighting mode read back as zero. The owner confirmed the custom layout and lights returned and declined a further power cycle. Cold persistence, RF pairing and Bluetooth bonds remain unverified. No firmware upload was performed.

The [Rust flasher settings modes](neuron-flash.md#settings-backup-and-restore) now implement this workflow and check the eight omitted settings too. The [subsequent Rust flasher test](#rust-flasher-restore-and-power-cycle) used a controlled lighting change.

## Live USB backup and verification

On 19 December 2026 the owner authorised backup and readback only on the stock wireless Defy. The Rust flasher checked the application identity and versions, captured 43 numeric settings and read all 43 again before saving. It verified the saved bytes. The new private file is outside Git with permissions `0600`.

Separate `--verify-backup` processes reopened the application serial port and checked identity each time. All 43 settings in the new file matched direct Focus reads. All 35 numeric settings in the original Bazecor export also matched. The new file includes the eight additional combo, Caps Word and Auto Shift settings. Keep the original for desktop labels.

The cable stayed connected. No setters, pairing commands, bootloader requests or firmware uploads were sent. This verifies current settings only. It does not establish persistence after power loss or test restore with the new client.

## Rust flasher restore and power cycle

On 19 December 2026 all 43 settings on stock already matched the private USB backup. With approval, the flasher applied a temporary copy with wired key brightness changed by one step and then restored the original. For a visible check it applied another temporary copy with wired key brightness and underglow at zero. The owner confirmed the lights went out and typing still worked. After 15 seconds at the verified zero settings the flasher restored the original again. Each of the four restores reopened the serial port, verified all 43 settings and checked lighting mode zero.

The owner confirmed a power cycle and the return of the custom layout and lights. Linux observed a disconnect and the same stock application returning on the same port with a new USB device number about three seconds later. Separate readbacks matched all 43 settings in the USB backup and all 35 in the original Bazecor export. No setters were sent after reconnection. Lighting mode is outside the 43 settings and was checked directly only before the cycle.

This confirms the original configuration was present after one power cycle on stock. The flasher skipped unchanged settings. The test did not exercise rewriting every table, prove when stock committed the temporary values or test Rust firmware persistence. No pairing, bootloader entry or firmware upload occurred.
