# Wireless Neuron recovery and first trial

**No trial is authorised or verified.** The connected Defy still runs stock firmware. This is an offline assessment for [stage 3](../PLAN.md#3-establish-safe-startup-and-recovery). The [2.6.0 evidence](defy-2.6.0.md) identifies the release and local comparison tool. Do not use the everyday keyboard to discover the erase boundary.

## Preserve the stock setup

1. With a working stock application, use Bazecor **Preferences > Backups > Export Backup**. Keep a dated copy outside the repository. Check that the JSON is readable and contains the expected keymaps, layers, macros and lighting data. Keep the original unchanged. Bazecor also creates automatic backups when saving changes. See [Dygma's export instructions](https://support.dygma.com/hc/en-us/articles/28094167317405-One-half-of-my-keyboard-doesn-t-turn-on) and [backup selection guide](https://support.dygma.com/hc/en-us/articles/15335217041949-My-layers-have-disappeared-how-can-I-restore-them).
2. Keep the exact [Wireless Neuron 2.6.0 release](https://github.com/Dygmalab/Firmware-release/tree/5c1481774b8b17c68daf6d7106c6aa80e4e7adca/Defy/Wireless%20Neuron/2.6.0) available offline. Verify the recorded SHA256 and run the offline comparison. Select only `Wireless_neuron.hex`. Leave `keyscanner.bin` unused.
3. The HEX covers the radio host, padding and application. It omits S140, the MBR, bootloader, UICR and saved state. A Bazecor export has no demonstrated coverage of Bluetooth bonds, radio pairing or raw flash. Confirm preservation separately before risking any of these. No device flash dump exists.

## Recovery if the application cannot enumerate

[Dygma's recovery guide](https://support.dygma.com/hc/en-us/articles/15268333842333-I-can-t-flash-the-firmware-of-my-Dygma-Defy-or-Dygma-Raise-2) describes the standard Neuron and warns of a factory reset. For an approved rehearsal, have another keyboard available, disconnect other Dygma devices, switch the wireless halves off and leave them detached. Verify the enclosure and board revision first.

The documented physical method uses the button aligned with the small side hole. Dygma describes opening the disconnected enclosure, removing the PCB and holding that button while connecting the computer cable directly. Treat this as disruptive even before an upload. The [official flasher](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/main.js#L62-L105) expects USB `35ef:0013` in bootloader mode and `35ef:0012` in application mode. Only the application ID has been observed here. Stop if the expected device cannot be identified. The guide's UF2 drive instructions apply to the separate wired model.

## Software entry can erase settings

**Treat bootloader entry itself as destructive.** The following sequence comes from the pinned stock sources. It occurs before the host requests an image erase. The Rust Focus implementation supports identification only.

1. In the [Focus upgrade plugin](https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L74-L137), `upgrade.start` resets the halves and checks their status. Only when `flashing` is set does `upgrade.neuron` call `Runtime.rebootBootloader()`. Avoid these commands during inspection.
2. The [wireless board](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.h#L166-L177) selects [nrfBoot](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/driver/bootloader/nrf/NRF.h#L19-L29). It calls `EEPROM.erase()` before USB detach. This [requests an erase](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/EEPROM/EEPROM.cpp#L438-L466) of both configuration pages and waits for completion if accepted.
3. Before reset, the driver requests an update through [bootloader_util.cpp](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/universalModules/bootloader_util.cpp#L38-L79). If the record differs, the [save routine](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/universalModules/bootloader_util.cpp#L172-L239) erases the entire [SDK settings page](memory.md#settings-and-mbr-parameter-pages) at `0x7F000` and writes a 16 byte record containing a version, size, CRC and update flag.

The [tagged CDC callback](https://github.com/Dygmalab/Adafruit_TinyUSB_Arduino/blob/492de6fd902d850b9440ccbd56836c9c8b78c276/src/arduino/Adafruit_USBD_CDC.cpp#L249-L265) calls a DFU hook on a 1200 baud disconnect. The [nRF implementation](https://github.com/Dygmalab/Adafruit_TinyUSB_Arduino/blob/492de6fd902d850b9440ccbd56836c9c8b78c276/src/arduino/ports/nrf/Adafruit_TinyUSB_nrf.cpp#L79-L82) leaves the reset call commented out. Do not rely on this for recovery.

## Why the updater is still blocked

The [Bazecor update action](https://github.com/Dygmalab/Bazecor/blob/d1760feba50b827e5d3eb7c988b3a5ad037f7f66/src/renderer/controller/FlashingProcedure/actions.ts#L270-L290) passes an erase pairing option to the [nRF52833 uploader](https://github.com/Dygmalab/Bazecor/blob/d1760feba50b827e5d3eb7c988b3a5ad037f7f66/src/api/flash/defyFlasher/NRf52833-flasher.ts#L42-L177). The following ranges exclude the end address. These are host requests. The bootloader behaviour is unconfirmed.

| Operation on the 2.6.0 package | Range or effect |
| --- | --- |
| Firmware data | `0x27000..0x52758`, 178,008 bytes |
| Erase with `erasePairings = false` | `0x27000..0x72000`, 75 pages of 4096 bytes |
| Erase with `erasePairings = true` | Starts at `0x27000` and supplies no length. The endpoint is unknown. |

The [standalone CLI](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/main.js#L31-L56) requires a second argument of `true` or `false` and [passes it explicitly](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/main.js#L96-L105) as `fullErase`. The library's default of `true` applies only to callers that omit the flag. The same two host requests apply. Neither option prevents the earlier software entry erase.

The uploader concatenates records from the first address and advances by bytes sent in blocks up to [4096 bytes](https://github.com/Dygmalab/Bazecor/blob/d1760feba50b827e5d3eb7c988b3a5ad037f7f66/src/api/flash/flasherConstants.ts). Gaps must be explicit. A shorter image or a higher start address still leaves the sized erase ending at `0x72000`. The [standalone flasher](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/nRF-flasher.js#L182-L336) describes a CRC command. The inspected upload loops do not establish a successful final CRC comparison or provide flash readback.

The tagged [SDK configuration](https://github.com/Dygmalab/NeuronWireless_defy/blob/Defy_v2.6.0/src/sdk_config.h) allocates three FDS pages with two pages reserved above them. [EEPROM.cpp](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/EEPROM/EEPROM.cpp#L115-L168) places two EEPROM pages below the bootloader. Two candidate layouts require resolution.

| Bootloader start | FDS | EEPROM | Impact of sized erase |
| --- | --- | --- | --- |
| `0x75000` from the [N-2 overwrite fix](https://github.com/Dygmalab/NeuronWirelessLibs/commit/93fc02a81200489063f5d7311ac461f6e6e148bd) | `0x70000..0x73000` | `0x73000..0x75000` | First two FDS pages overlap |
| `0x77000` implied by the tagged linker | `0x72000..0x75000` | `0x75000..0x77000` | No overlap if the bootloader honours that range |

## Approval and rollback checklist

* [ ] Verify installed bootloader address, page rounding, accepted image start and protected regions. Account separately for entry, erase and upload effects on RF, FDS, EEPROM and the final two pages. Obtain evidence from the exact bootloader or a matching spare. Never unlock or erase to obtain a dump.
* [ ] Record the exact updater version, target identity, package hashes, erase and write ranges, validation method and physical recovery path. Review the backup and obtain explicit approval before any disruptive rehearsal.
* [ ] On a matching spare, demonstrate bootloader entry independently of Focus and restore the pinned stock Neuron package with a verified Neuron only operation. Dygma's guide also describes older images, side flashing and pairing steps. Exclude those from this port. Stop if the updater requires rewriting the halves or erasing pairings.
* [ ] Verify application enumeration and Focus versions against the baseline. If settings need restoration, select the saved export in **Preferences > Backups > Load Backup**. Check both stock halves, layers, macros, lighting, RF, Bluetooth bonds and a cold start. Record what survived and what required restoration.
* [ ] Review the candidate and recovery evidence and obtain approval for the specific trial. Roll back on failed enumeration, unexpected resets, missed releases or unreliable input. If the bootloader also fails to enumerate, stop and seek Dygma support.

## Backup evidence on 17 December 2026

Use the user supplied Bazecor JSON in the workspace as the settings restore source after an approved rollback. It parsed successfully. Its Neuron ID matched the connected USB serial. The export contained 36 command entries including 800 custom keymap values, macros, superkeys, lighting and wireless preferences. A separate copy was verified outside Git with owner access only. The read only Focus query `eeprom.contents` returned an empty payload and supplied no usable raw backup. Do not send arguments to this command as the tagged implementation writes settings when given data.

The export has not been restored. No pairing database, Bluetooth bonds or complete device image have been verified. Keep settings files and device identifiers out of commits.
