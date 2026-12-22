# Defy Wireless Neuron physical recovery

**The [fourth wired Rust trial](#fourth-wired-rust-trial) passed on 19 December 2026. The last verified build reported both settings pages blank. All 43 settings were restored to RAM.** The [second trial](#second-wired-rust-trial) captured SPI activity and the [second rollback](#second-stock-rollback) restored both side IDs and all settings after a power cycle. The [first Rust trial](#first-wired-rust-trial) reached USB but failed to register either half. [Physical recovery and rollback](#first-physical-stock-rollback) succeeded. Recovery from an interrupted upload remains untested.

## Return to stock with desktop Bazecor

On 23 December 2026 the owner reported a successful [return to stock](../README.md#return-to-stock) on a Dygma Defy with the Wireless Neuron. They described two ways to reach the same recovery button while connecting USB. A pin can reach it through the side opening on this enclosure, or the cover can be removed while the Neuron is unplugged to press the button directly.

The owner ran the recovery flash in desktop Bazecor, restarted Bazecor and ran **Firmware Update** a second time. This confirms the recovery sequence on that keyboard. No individual scanner readbacks or pairing checks were recorded for this run.

## Observed USB cycle

Bazecor 1.14.0 was closed before disconnection. Both private backup copies matched the original USB identity. The Linux watcher sampled cached sysfs data every 100 ms. No port was opened by the observer and no Focus, reset or upload command was sent.

| Elapsed from watcher start | Observation |
| ---: | --- |
| 0 | Stock `35ef:0012`, USB and HID fixtures and CDC ACM matched |
| 342.744 s | Disconnected |
| 515.006 s | Bootloader `35ef:0013`, CDC ACM bound |
| 554.440 s | Disconnected |
| 605.348 s | Stock `35ef:0012` on the original port with the original application serial, USB and HID descriptors and CDC ACM |

The owner confirmed the keyboard worked as before after reconnecting. No live configuration comparison, bond check or firmware restoration was performed.

The intervals include manual handling. The kernel history independently recorded one same port cycle and 39 matching application sightings. The [93 byte bootloader descriptor fixture](../fixtures/defy-usb/bootloader-descriptors.bin) contains no USB string values. Its SHA256 is `b3f862a25e5033d17f2eb87f33e6c3fcadeb36c131296064d2cba41794828b7d`. [All 93 bytes match the historical N2 output in QEMU](n2-bootloader.md#captured-usb-descriptors-in-qemu) at both tested erase limits. The loader presented a placeholder serial. Neither this match nor revision `0100` identifies the installed build or erase range. Internal flash writes during entry cannot be ruled out.

## Live CRC identification

On 19 December 2026 the owner authorised a separate [CRC identification](neuron-flash.md#crc-identification) session. The observer verified the stock USB and HID descriptors, CDC binding, export identity and matching private copy. A brief normal reconnection preceded loader entry. At 152.502 s the same port presented `35ef:0013`, the placeholder serial and all 93 expected descriptor bytes. The Rust client completed one session on that port. Its four fixed comparisons returned the following results.

| Comparison | Reply |
| --- | --- |
| 28,500 bytes from `0x77000` against CRC32 `080F9450` | ACK |
| MBR word at `0xFF8` against `0x75000` | ERR |
| Same word against `0x77000` | ACK |
| Same word against `0xFFFFFFFF` | ERR |

The joint match strongly supports historical N2 at `0x77000`. The [two vendor images](n2-bootloader.md#provenance) contain identical loader code. CRC comparisons do not establish package provenance or supply a raw MBR dump. No UICR read, erase, upload, start or retry was requested. Loader entry can independently change flash. Sized erase and recovery after a failed application remain untested on hardware.

The observer saw the loader disconnect at 181.781 s. At 226.287 s the same port returned to `35ef:0012` with the original application serial, stock USB and HID descriptors and CDC binding. The owner confirmed normal keyboard operation after reconnecting both halves. Settings and pairing were not queried.

## Live RF and application CRC checks

On 19 December 2026 the owner authorised one software entry, accepting the settings erase and requesting restoration afterwards. The client verified all 43 settings against the private backup immediately before entry. Stock prompted for the top left key and N2 appeared on the original USB port.

The [comparison only command](neuron-flash.md#stock-crc-check) repeated all four identification comparisons with the same replies as above. The same connection confirmed both pinned stock ranges.

| Region | Address range with exclusive end | Bytes | CRC32 | Reply |
| --- | --- | ---: | --- | --- |
| RF host and padding | `0x27000..0x2E000` | 28,672 | `CE26AE48` | ACK |
| Stock 2.6.0 application | `0x2E000..0x52758` | 149,336 | `EA0A24E6` | ACK |

The host sent only six CRC requests to N2. No loader erase, upload or start command was sent. Stock software entry independently requests settings erasure. After the manual USB cycle, stock returned on the same physical port. The flasher restored the backup and verified all 43 settings and lighting mode zero on a fresh connection. A separate verification matched all 43 again. No further power cycle or pairing check followed.

These results cover the preserved RF bytes and the initial stock application required by the trial guard. They establish neither the actual erase bounds nor recovery after a failed firmware upload. A future trial needs new approval and fresh comparisons.

## Stock software entry over USB

On 19 December 2026 the owner authorised one [stock software entry](neuron-flash.md#software-bootloader-entry) using flasher revision `0680ddf`, accepting possible settings loss. Both halves were wired. The watcher verified the stock USB identity, HID and CDC, both backup copies and 35 numeric settings in the export. These checks did not compare live settings.

The flasher checked Defy Wireless, package 2.6.0 and Neuron 2.2.1. It sent `upgrade.start`, received a false readiness reply and prompted for the top left key. It subsequently received true and sent `upgrade.neuron` once. The flasher confirmed fresh N2 enumeration on the original port and exited successfully. It sent no loader commands or firmware. The stock application itself requests a settings erase and writes a reboot request.

| Watcher elapsed time | USB observation |
| ---: | --- |
| 30.086 s | Application disconnected |
| 30.589 s | N2 `35ef:0013` with CDC, placeholder serial and all 93 descriptor bytes matching |
| 52.525 s | N2 disconnected for the manual power cycle |
| 56.307 s | Stock `35ef:0012` returned with the original serial, USB and HID descriptors and CDC binding |

No Neuron button was needed. The 503 ms gap is between watcher observations at 100 ms polling intervals. This confirms entry from working stock firmware and return after a power cycle. It does not demonstrate recovery from a broken application or the Rust firmware’s guarded entry path.

## What the evidence supports

* [Dygma's reset guide](https://support.dygma.com/hc/en-us/articles/22654356564893-How-can-I-reset-my-Dygma-Keyboard) and [firmware recovery guide](https://support.dygma.com/hc/en-us/articles/15268333842333-I-can-t-flash-the-firmware-of-my-Dygma-Defy-or-Dygma-Raise-2) describe the standard Neuron's side button and warn of a factory reset. Both proceed to a firmware update. They give no point at which settings are guaranteed safe and no documented exit without an upload. The Y shaped wired model uses a different procedure. The [unplug instruction for the original Raise](https://support.dygma.com/hc/en-us/articles/360007165617-How-do-I-force-an-OG-Dygma-Raise-into-bootloader-mode) applies to that model only.
* A [Defy Wireless owner](https://github.com/butchokoy25/dygma-defy-ps5/blob/337bf69abbfe49d8014c8eb405236e157855082a/research/00-local-evidence.md#L172-L180) reported two button rehearsals on 13 September 2026. On each attempt macOS saw USB product `0013`, then `0012` after disconnecting and reconnecting with the button released. The LED did not turn blue. Seven groups of settings matched afterwards. The [reported baseline](https://github.com/butchokoy25/dygma-defy-ps5/blob/337bf69abbfe49d8014c8eb405236e157855082a/research/00-local-evidence.md#L6-L17) was version 2.2.1. Our package is 2.6.0 with Neuron 2.2.1. Neither the bootloader revision nor the PCB has been matched. Selected settings cannot prove flash or bond preservation.
* In the [published N2 binary](n2-bootloader.md#startup-and-recovery), button selection happens before the S140 handoff. At `0x7C190` the debounced button can select update mode even with a zero request. At `0x7C19E` the loader clears the request in RAM and compares 16 bytes against flash. A valid record with a clear request takes the equal branch at `0x7C1AC` and skips the final page erase. A difference can trigger a rewrite of `0x7F000`. Startup can also program erased MBR words. With the button released and the request clear, a fresh startup can take the timer path at `0x7C1D2` to the handoff at `0x7C1EA`. No automatic timeout out of the update loop has been established.

The [historical QEMU test](n2-bootloader.md#recovery-selection-in-qemu) selected the update loop with erased reset pointers. It also reached a final page rewrite decision with an erased record or pending request. These results cannot identify the installed loader or establish safe entry and exit.

## Rehearsal without a host upload

**Treat this as a disruptive hardware trial.** Establish the [entry and exit conditions](recovery.md#evidence-still-needed-from-dygma) for the unit before starting. The owner must be present to operate the button and aware that factory settings may be restored or the keyboard may remain unusable. A requirement for no flash changes at all rules out attempting this while entry writes remain unknown.

1. Confirm the standard wireless enclosure against the vendor photos. Have another input method available. Close Bazecor, serial clients and all flashers. [Bazecor recovery](bazecor-recovery.md) can bypass backups and advance automatically. Switch off and detach both halves, remove other Dygma devices and use the direct computer cable. Check that the backup is current. A JSON export does not cover all radio state.
2. With the stock application still connected, set the four private or local paths as in [passive USB checks](recovery.md#passive-usb-checks). Start the following Linux observer. It reads sysfs and local files. Its 120 second window is a host observation limit only.

   ```sh
   cargo check-recovery "$release" "$radio" "$export_json" "$private_copy" --watch 120
   ```

3. Wait for the stock descriptor, CDC binding and backup confirmations. Stop on any error. Disconnect power before opening the enclosure. The vendor's standard Neuron photos show the PCB button aligned with the small side opening. If the hardware differs or the button is unclear, stop. For an approved trial, follow the vendor's physical entry steps only, holding that button while attaching the same computer cable. Leave all update software closed.
4. Look for `35ef:0013` and a confirmed CDC ACM binding at the original port. A color change, disconnect alone or ordinary `0012` reconnect cannot establish entry. A missing serial or the historical placeholder of twelve zeroes only correlates the port. Never use a serial command to test the loader.
5. Use only the agreed exit procedure. The community example removes power and reconnects with the button released. Avoid interrupting a possible flash operation. If there is no established safe exit, do not begin this rehearsal. If the device remains in the loader, disappears or changes identity, stop and seek Dygma support. Do not start an upload or repeat resets on a guess.
6. Require the same `35ef:0012` application serial, stock descriptors and CDC binding on return. Recheck the stock versions, connected halves and user settings separately. A match between two saved backups says nothing about current settings. Do not replay backup commands as probes. Some [Focus commands](recovery.md#why-settings-cannot-distinguish-the-layouts) have side effects even without arguments.

## Evidence to record

Record entry and return separately, with elapsed times, USB product IDs, CDC binding, descriptor comparison and any changes to settings or pairing. Keep serials and personal settings private. If the observer times out, [USB history](recovery.md#passive-usb-checks) may show a missed enumeration. A timeout cannot prove that the button failed. A software reboot command cannot establish recovery independently of the application. Keep the [rollback checklist](recovery.md#approval-and-rollback-checklist) open until a separate authorised restore has been verified.

## Identifying the wireless enclosure

Dygma [lists a black Neuron](https://dygma.com/products/dygma-defy) with the Defy. The [white case photo](https://support.dygma.com/hc/article_attachments/31140481480477) shows a small round opening below the seam along the long edge. The [board photo](https://support.dygma.com/hc/article_attachments/31140481483037) shows two adjacent buttons, with the one aligned to the opening circled. Dygma’s [standard Neuron procedure](https://support.dygma.com/hc/en-us/articles/22654356564893-How-can-I-reset-my-Dygma-Keyboard) shows the board removed. The owner also reported [access through the side opening](#return-to-stock-with-desktop-bazecor) on this Wireless Neuron. The wired Y model has a different enclosure. Use the opening to identify the button.

## Escape during a Bazecor update

The installed Bazecor 1.14.0 renderer (`.webpack/renderer/main_window/index.js`, SHA256 `6a95914e83d990f26d9be382d3bfd6a90cd7df4cd4e0f89fc13cb81bba4409ca`) checks host keyboard event code 27 and sends `escpressed-event` to `flashPathSelector`. The selector can start a side update or reset the Neuron. The wireless reset code sends `upgrade.neuron`. The local 1.13.0 source shows the same event in `FirmwareUpdateProcess.tsx` and `FlashingProcedure/machine.ts`.

Escape during the countdown authorises the updater to proceed. It cannot demonstrate recovery with an unresponsive application. The [stock software entry](recovery.md#software-entry-can-erase-settings) can erase settings. Keep Bazecor closed during a physical rehearsal. If the owner cannot identify the physical control, stop and verify the housing and revision before suggesting a button sequence.

## First wired Rust trial

On 19 December 2026 the owner approved one application upload with stock software entry and a volatile settings restore. They reserved stock rollback for a separate decision. The flasher at `6b288f2` matched all 43 settings before entry. Stock prompted for the top left key. Linux observed stock, N2 and the Embassy application on the same USB port with fresh device numbers and CDC bindings.

The [guarded trial](neuron-flash.md#guarded-trial-and-stock-rollback) repeated all six comparisons on the upload connection. It requested a sized erase of 24 pages at `0x2E000..0x46000` and uploaded 96,096 application bytes through `0x45760` exclusive. The loader acknowledged erase, preparation, writes, CRC32 `6E0FB349` and start. The trial did not upload the RF host or update either half.

| Artifact | SHA256 |
| --- | --- |
| Application payload | `42e8a2241d1202610dfccbc1b85d185cb017fb065fb74efc89a8fe9a0a74d8f5` |
| ELF with guarded N2 reboot | `5ddf9a56204c1d42a597941af8915e8ed675a98471ebc53e8e89c6ed71966769` |
| Host flasher | `fe7e0846d184e75507607a5e451616cbf35e52ab0f3dd561e85f46ba35e69a52` |

The settings client matched the original USB identity, Embassy descriptors, HID, CDC and Focus version `v0.1.0-rust-prototype`. It restored the private backup into RAM and verified 43 settings and lighting mode zero on a fresh connection. An independent verification matched all 43 again. The firmware is wired only. Losing power discards the restored settings.

The owner reported red lights and no typing. Focus reported zero for both `hardware.sideLeft` and `hardware.sideRight`, meaning neither half was identified. Layer zero was active. USB enumeration and configuration readback did not establish a working keyboard.

The owner then authorised stock rollback. Rust reported reboot readiness and acknowledged the confirmation. The application stayed on the same USB device number through the ten second observation window and a later version query timed out. A manual power cycle returned the Rust application with the same Focus version, both side IDs still zero and reboot status ready. No second software request was made. The request page contents and reason for the stall remain unknown.

## First physical stock rollback

The owner approved physical recovery after the failed software reboot. USB disconnected, then the same port enumerated N2 with CDC and the captured descriptors. The guarded stock rollback at `6b288f2` verified the historical loader, unique upper MBR pointer and unchanged RF prefix on the upload handle before requesting 37 pages at `0x2E000..0x53000`. It uploaded the 149,336 byte stock application with SHA256 `03472e7b43d94cf45d22b051f8678261b9ec0525885fd058463bf4b8c532e746`. N2 acknowledged CRC32 `EA0A24E6` and start. No RF or half firmware upload was requested.

Stock USB descriptors, CDC, HID, serial and the expected stock versions returned. The client restored 43 settings and verified them and lighting mode zero after reopening. A separate readback also matched all 43. Physical recovery now has evidence after an application with failed typing and software reboot. Recovery from an interrupted erase, damaged bootloader or missing RF host remains untested. Neither upload measured physical erase bounds or bond preservation.

After a further USB disconnect and reconnect, stock reported version `v2.6.0`, left side ID 1 and right side ID 2. All 43 settings still matched direct readback. The owner confirmed typing on both halves, custom layout and lighting. The Neuron was left on stock.

## Second wired Rust trial

On 19 December 2026 the owner approved the diagnostic application and stock rollback with settings restore if typing failed. A fresh stock backup matched the earlier file byte for byte and all 43 commands passed direct readback. Stock activation timed out before the key press. A read only query returned false and then true after the owner pressed the top left key. A temporary build of the entry client skipped the already completed `upgrade.start` step and retained its version, readiness and same port checks. N2 appeared on the same port. No second activation was necessary.

The guarded client at `08b9a16` passed its live checks and requested 24 application pages at `0x2E000..0x46000`. The 97,032 byte diagnostic payload had SHA256 `ed0956c860e1a564ff51bc30d43bf4f76d0cac96be768a1d41a58d1558a9e99c`. N2 acknowledged CRC32 `8963DEB6` and start. Rust USB and Focus responded. No settings were restored to Rust.

The [SPI diagnostics](neuron-flash.md#reading-the-snapshot) captured LFCLKSRC 1, LFCLKSRCCOPY 1, LFCLKRUN 1 and LFCLKSTAT running with source 0 after HAL setup. This means crystal requested and RC active at the sample. The clock fields are latched once. Both reset inputs were high. Both sockets armed with the CPU already holding the semaphore. Neither ever recorded a valid side ID or connected state. Both current IDs were zero. No invalid DMA transfers, slot rejections or idle timeouts were reported.

| Socket | Completed transfers across successive reads | First and latest RX lengths | Last observed completion time in firmware ms |
| --- | --- | --- | --- |
| 1 | 5, 8, 16, 20, 29, 33 | 2 and 2 | 946 |
| 2 | 5, 8, 16, 20, 29, 32 | 0 and 0 | 931 |

Both counts then stayed unchanged for at least 48 host seconds while USB queries still worked. At 16 and 20 completions both timestamps were 586 and 672 ms respectively across about 3.4 host seconds. The timestamps measure the last END handled, not the time of the query. Clock rate, current oscillator, pad ownership and the contents of the polls remain unmeasured. A running IRQ path with zero received bytes on socket 2 is consistent with CS activity without usable SCK. Socket 1 receives short transactions but the return signal is unobserved. Check the shared XL pins, RTC1 prescaler and elapsed time before changing handshake retries. The [subsequent replay](spis-timing.md#replaying-the-second-trial) covers zero length END on socket 2 and the missing idle timeouts.

## Second stock rollback

The owner reported red lights and no typing on either half. Physical entry on the original USB port returned N2. Rust software entry was deliberately skipped after its earlier failure. The guarded rollback verified N2, the MBR pointer and RF prefix before requesting the stock 37 page application range. Stock CRC32 `EA0A24E6` and start were acknowledged. The restore verified all 43 settings and lighting mode zero on a fresh connection. A second direct settings comparison also passed.

After the owner disconnected and reconnected USB, all 43 settings still matched. Focus returned `v2.6.0`, left ID 1 and right ID 2. The owner confirmed typing on both halves, custom layout and lighting.

## Third wired Rust trial

On 19 December 2026 the owner authorised the [internal RC trial](neuron-flash.md#third-wired-trial-with-internal-rc), restore after successful typing and rollback if typing failed. A fresh private backup matched all 43 stock settings by direct readback and was identical to the rehearsed export. Pairing and desktop names were excluded.

Stock software entry requested the settings erase and reached N2 on the same port. The guarded upload passed the live loader, pointer, RF prefix and stock application CRC checks. It requested 24 application pages from `0x2E000` to `0x46000` exclusive. N2 acknowledged the 98,104 byte application CRC32 `0986121D` and start. The payload SHA256 was `90aece281d7a576d709973e804066bf604333a6b9c7b98e6b4e4e8f2e4d25ac5`. The application enumerated and responded to Focus.

Before restore, format 2 reported LFCLKSRC, LFCLKSRCCOPY and active source all zero, with request and running bits set. RTC1 PRESCALER was zero. The first sample pair showed 65,784 counter ticks and 1,935 completed housekeeping passes in 2,000 to 2,002 host milliseconds. Both reset inputs were high. Both sockets armed with the semaphore already owned. Left ID 1 and right ID 2 connected. Both received two byte polls and longer packets. The owner confirmed typing on both halves with the default layout.

The Rust flasher restored the fresh backup into RAM. All 43 settings and lighting mode zero matched after reopening the port. A separate comparison verified all 43 again. The last socket snapshots showed 1,102 and 1,025 transfers respectively, with no invalid DMA, rejected slots or idle timeouts. Both IDs remained connected. The owner confirmed typing on both halves, custom layout, layers and lights. The owner clarified that [layer lighting](../IMPROVEMENTS.md#immediate-layer-lighting) feels instant on the half holding the layer key but is delayed on the opposite half. No rollback or power cycle followed.

This is the first successful wired typing trial. Explicit internal RC selection and RTC1 cleanup changed together. The result supports the shared XL pin hypothesis without isolating the cause. It does not establish cold boot, persistent settings, reconnect, wireless operation or Rust software recovery. Power loss requires restoring the private backup again. No further device operation is authorised by this trial.

## Fourth wired Rust trial

On 19 December 2026 the owner authorised the settings diagnostic upgrade, backup, restore and contingency stock rollback if typing failed. The fresh Rust export passed direct verification of all 43 settings and matched the earlier stock export values. One normal restart brought both halves back on volatile defaults. The next physical entry reached N2 on the same port.

The [guarded upgrade](neuron-flash.md#settings-page-diagnostic) confirmed historical N2, the upper MBR pointer, RF prefix and the installed wired RC application CRC32 `0986121D`. It requested 25 application pages at `0x2E000..0x47000`. N2 acknowledged the 99,248 byte diagnostic payload CRC32 `0C985FF7` and start. Rust returned on the same port.

The first live boot snapshot reported loader `0x77000` and both pages `0x75000` and `0x76000` blank. Both reset inputs were low with zero transfers. RTC1 advanced 65,760 ticks and housekeeping completed 1,934 passes over approximately two seconds. The snapshot establishes the post-upgrade state only. It cannot identify when the pages became blank or prove that future writes are safe.

After reassembly and a power cycle the second boot snapshot again reported both pages blank. The reset inputs rose, both halves registered as IDs 1 and 2 and RTC1 advanced 65,778 ticks over approximately two seconds. The fresh backup restored to RAM. All 43 settings and lighting mode zero passed after reopening the port and all 43 matched a separate verification. Both sockets remained connected with 667 and 763 completed transfers and zero invalid DMA counts, rejected slots or idle timeouts. The owner confirmed typing on both halves, custom layout, layers and lighting. No rollback was needed. The pages were only read. A future save must recheck them.

## Fifth wired Rust trial

On 19 December 2026 the owner authorised the [guarded persistence install](neuron-flash.md#guarded-persistence-installer), restore, first save and power cycle checks. A fresh Rust export of all 43 settings matched the backup used for the private profile byte for byte and was kept outside Git. The boot snapshot on the fourth trial build reported loader `0x77000` and both pages blank.

The owner entered N2 with the internal button. The loader enumerated with the placeholder serial and product `0013` on the same port. The guarded installer confirmed historical N2, the upper MBR pointer, the RF prefix and the fourth trial payload CRC32 `0C985FF7`, requested 27 pages at `0x2E000..0x49000`, and N2 acknowledged the 108,984 byte payload CRC32 `483F2822` and start. The application re-enumerated with the Dygma serial eleven seconds after the loader appeared. The first boot snapshot showed both pages blank with the case open and both halves absent. The restore into RAM matched all 43 settings.

After reassembly and a power cycle the halves were connected while a restore was in progress. The Neuron left the bus for one second at that moment and returned with a new device number. The owner confirmed handling the half connectors at that time. Settings up to `idleleds.true_sleep_time` matched and the rest did not. A second restore on the stable connection matched all 43. Both halves registered as IDs 1 and 2 with 1,309 and 1,031 completed transfers, zero invalid DMA counts, rejected slots or idle timeouts, both reset inputs high and RTC1 advancing 65,784 ticks over two seconds. The owner confirmed typing, custom layout, layers and lighting on both halves.

The first save wrote the 43 settings to `0x75000..0x77000`. The firmware verified both pages and live readback still matched. After an unplugged power cycle with no restore, the boot snapshot reported both pages occupied, all 43 settings matched the backup from flash and both halves registered. The owner confirmed persistence independently. Settings on this unit are no longer volatile.

The owner reported two gaps. The Neuron green status LED stays off on the Rust build but lights under stock in normal operation. Flashing still required the internal button, because the installed fourth trial only supported host confirmation. The new build carries [top left key entry](n2-reboot.md#key-confirmation-in-qemu), which has not run on hardware. Physical interruption during NVMC programming, loader re-entry without a write and the stock update path remain unverified.

## Top left key entry and verified start

On 19 December 2026 the owner approved software loader entry and a verified start on the persistence build, with no new firmware. Before entry the boot snapshot reported loader `0x77000` and both settings pages occupied, both halves registered and a fresh export of all 43 settings matched the saved profile byte for byte.

`cargo flash-neuron --enter-bootloader rust-key` armed the request and the owner tapped the top left key on the left half within the 30 second window. The application reset and N2 enumerated as `35ef:0013` with the placeholder serial on the same physical port. The internal button was not used. `--guarded-start` then confirmed historical N2, the upper MBR pointer, the RF prefix and the installed persistence payload CRC32 `483F2822`, sent start and received a full acknowledgement. No erase, upload or write command was sent.

The application returned on its usual port with a new device number. Both settings pages were still occupied, all 43 settings matched the pre-entry export by direct readback and both halves registered as IDs 1 and 2 with zero invalid DMA, rejected slots or idle timeouts. Software entry and return without opening the Neuron now work on this unit. Recovery after an interrupted erase or programming step remains untested on hardware.

