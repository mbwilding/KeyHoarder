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

### S140 comparison

`cargo flash-neuron --identify-s140` previews a separate comparison. With `--port <bootloader-port>` it asks an already running Defy loader to compare CRC32 `f49eac19` over `0x1000..0x26634`. The 153,140 bytes match both the historical N2 bundle and Nordic SDK 17.1.0 S140 7.2.0. The request excludes the MBR, padding and RF host. This command does not enter the loader, retry, erase, upload or start the application.

The [identity guest](../qemu/trial-guest/src/bin/startup/pages/wire/identity.rs) used the Rust command stream against the historical loader. It confirmed the original, rejected separate changes to the first and last words, then confirmed the restored bytes. The memory snapshots matched across each comparison. Entry and exit can separately update loader state.

On 21 December 2026 the owner confirmed entry with the top left key. The attached Neuron acknowledged the comparison. `--guarded-start` verified the loader, MBR pointer, RF prefix and installed `319d4fa5` application and started it. Both sockets returned, the attached Configurator test passed and all 7,852 settings bytes matched. No erase or upload was sent. The checksum supports using the 7.2.0 interface for [offline Bluetooth work](connection.md#s140-events). It cannot authenticate the stack or establish that Bluetooth works.

## Compact RF and Bluetooth runtime

For a controller with scanner updates, use the [combined rehearsal](#continuous-rf-controller-check). The optional `rf-runtime` Neuron build keeps continuous RF with USB configuration, cable operation, Bluetooth on a separate boot, scanner restarts and physical confirmation for Neuron loader entry. It omits the scanner service. Requests for left recovery, right recovery or a coordinated update return Unsupported before they can arm a key. Scanner servicing would require loading the [separate recovery application](#temporary-scanner-recovery) first. The existing live installer does not accept this new source. Neither the hosted firmware nor its update flow uses this build.

Run the size check alone or the offline rehearsal with a private Bazecor export and the archived Bluetooth image.

```sh
cargo xtask trial --rf-runtime-check
DYGMA_BACKUP=/private/path/export.json XTASK_JOB=runtime cargo xtask trial --rf-runtime-trial
```

On 24 December 2026 the application `30429b93` had CRC32 `6db15867` and used 148,288 bytes. It saved 14,728 bytes compared with the combined build below. Its page ceiling matches stock at `0x53000`. The check rejects a larger extent. Main plus the larger of settings and device selection used 26,568 of 39,400 stack bytes. These measurements exclude interrupt depth.

The Bluetooth guest now shares the S140 call helpers and presses the current factory P position. The 34 simulated Bluetooth cases passed, including saved host reconnection and returning to USB. The RF startup tests passed 672 cases. The RAM rollback model restored stock after 148 simulated interruptions with the application alone and 176 with the RF prefix. The historical loader model checked 7,206 recovery states per erase limit with blank and saved settings. Its return destination was the archived Bluetooth application. These are offline checks. They do not establish RF operation on battery or Bluetooth with the Neuron docked.

## Continuous RF controller check

Run `cargo xtask trial --rf-controller-check` to build the combined Bluetooth and RF Neuron application offline with the bounded clock patches. It checks the retained mailbox and stack frames, validates the ELF through the normal loader inspector and compares the padded application bytes. It creates no installer. The temporary RF typing trial below still has its own smaller erase limit.

The combined image `06eaa03c` keeps scanner updates and recovery. It uses 163,016 application bytes, 14,728 more than the compact variant. The application ends at `0x55cc8` with a page ceiling of `0x56000`, below the [application limit](memory.md#bluetooth-and-settings-pages) of `0x6b000`. The measured frames used 26,568 of 39,396 stack bytes. Interrupt depth and physical erase behaviour remain unmeasured.

Run the full offline rehearsal with the private test fixture.

```sh
DYGMA_BACKUP=/private/path/export.json XTASK_JOB=integrated cargo xtask trial --rf-controller-trial
```

The earlier size restriction came from our restore model. The stock 2.6.0 application occupies pages through `0x53000` exclusive. Erasing just those pages would leave three pages of the combined image. The new rehearsal pins the source image and clears the larger of the old and new page ranges. Both the Bluetooth return and stock restore erase 40 pages from `0x2e000` to `0x56000` exclusive. Writes and CRC checks cover only the target bytes. The simulation checks the erased tail and the memory outside that range, including the settings and pairing pages. The live installer and its existing limits are unchanged.

[Bazecor 1.13.0](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/flash/defyFlasher/NRf52833-flasher.ts#L92-L101) uses a much wider erase ending at `0x72000` when retaining stock pairings. That covers the combined application but can erase KeyHoarder pairing data. The offline rehearsal does not establish physical recovery or data preservation with Bazecor.

The [continuous session](connection.md#continuous-rf-over-usb) requires compatible wireless scanners. The hosted firmware is unchanged in feature selection. Neither this check nor the test gateway provisions scanner addresses or authorises a scanner write.

### Continuous RF without Bluetooth

This trial was [removed](connection.md#removed-diagnostics).

The smaller controller serves RF and the full USB interface without Bluetooth. Run this offline with the private Bazecor export and archived slot cancellation build.

```sh
DYGMA_BACKUP=/private/path/export.json XTASK_JOB=rf-only cargo xtask trial --rf-only-trial
```

The application `6207eb50` uses 125,624 bytes, CRC32 `91f04180`, with a page ceiling of `0x4d000`. The measured frames use 24,272 of 37,980 stack bytes. The installer and return fingerprints exist only under `cfg(test)`. This rehearsal cannot install either application. The RAM model restored stock after 136 interruptions with the application alone and 164 with the RF prefix included. The historical model passed 288 RC startup cases and 6,840 recovery states at each erase limit. These covered 1,013 installs, 1,203 returns to the archived Bluetooth application and 1,204 stock rollbacks with both blank and saved settings. The physical erase extent and radio operation remain unverified.

## Offline RF typing trial

This trial was [removed](connection.md#removed-diagnostics). The session tests remain.

Run this in the project shell with a private Bazecor export. The command builds a temporary Neuron application and rehearses the loader exchange with the archived Bluetooth application. Only the test binary knows the two RF typing transfer plans. This command has no device argument.

```sh
DYGMA_BACKUP=/private/path/export.json XTASK_JOB=rf-typing cargo xtask trial --rf-typing-trial
```

The trial boots wired. A separate RF request starts a ten second keyboard session. The fifteen second reset returns to the wired trial build. Returning to Bluetooth requires restoring the previous application separately. The temporary keyboard omits configuration HID so that the host waits for the full wired interface. The tester compares saved settings before and after restart.

The shared session code brings the timed application to 123,584 bytes with CRC32 `eafb133b`. The previous [RF startup battery retry](defy-power.md#starting-directly-on-rf) build used 123,528 bytes with CRC32 `2ce36224`. Both use 31 pages ending at `0x4d000`. The archived Bluetooth image has CRC32 `cd99466d` and its erase range ends at `0x53000`. The trial shares one event buffer between wired and RF sessions and uses 32 packets per direction per half. Its measured main and settings frames total 24,680 of 39,560 available stack bytes. This static check cannot establish peak interrupt usage.

The [session tests](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/timed.rs) use the firmware loop with a simulated clock, gateway and USB driver. A right key held at 9,999 ms released at 10,000 ms, or 10,024 ms when the USB endpoint was blocked for 24 ms. A right link loss at 180 ms released P at 181 ms while left Ctrl remained held. A simulated restart passed the result through the retained mailbox, returned it on the configuration interface and typed Ctrl+P over both cable links. The reset and hardware timing remain untested. The paired scanner replay uses the real scanner instructions with a host model of the Neuron. Keep the [physical checks](defy-power.md#pins-and-remaining-checks) separate. The existing wired scanners cannot supply RF input for this test.

## Neuron radio trial

**The test requests in steps 3 to 6 and `--radio-status` were [removed](connection.md#removed-diagnostics) on 26 December 2026.** Open the slot menu with the Bluetooth key instead.

**Revised on 23 December 2026.** The [test modes](connection.md#neuron-radio-tests) only run on request. Keep both scanners cabled, battery switches off, USB connected and the Neuron recovery button accessible. Save or discard live edits and close the Configurator and Bazecor. A failed install may need the internal button. These tests leave both scanner loaders untouched.

Rehearse in the project shell with the private export in `DYGMA_BACKUP`. The current wired application must be archived. The guard accepts precisely the following pair of applications.

```sh
cargo xtask trial --historical --candidate --rc-trial --n2-reboot --spi-diagnostics \
  --settings-diagnostics --first-save --upgrade --radio-trial
prior=2693e27a65553f986b89df8c8bd631224c0652d34b26ddaa541f58a49e258e18
trial=0498c0b2ad0281bb36361556b1f8e4a8ae320fe8626d7b7db09e4a9528e8ff78
release='official/Firmware-release/Defy/Wireless Neuron/2.6.0/Wireless_neuron.hex'
radio=official/NeuronWireless_defy/libraries/rf_host_device/rf_host_device/bin/rf_host_device.hex
cargo flash-neuron --guarded-radio-trial "$release" "$radio" "target/trial-candidate/$trial/neuron-wireless.elf"
cargo flash-neuron --guarded-radio-return "$release" "$radio" "target/trial-candidate/$prior/neuron-wireless.elf"
```

Both commands preview only. The guard checks the archived Bluetooth menu trial CRC32 `6b605211` and installs 149,136 bytes with CRC32 `cd99466d`. Return restores the Bluetooth menu trial. Both directions erase up to the stock limit of `0x53000` exclusive. Both verify historical N2, the loader pointer and RF prefix. The trial checks [S140](#s140-comparison) again before making any stack call. Neither command changes the pairing pages.

**Settings compatibility.** Both builds read [sections 12 and 13](settings-store.md#record). Back up the live record before entering the loader and compare it after the restart. Both omit the retired layer fade setting. Compare all remaining fields. Save a backup before any update. The Neuron sends immediate layer changes to the installed scanners.

**First trial requires the Neuron button.** CRC32 `5f469079` bypasses confirmation sampling in the mixed input path. The physical switches work but loader requests return `Unavailable`. This affects the Neuron and both scanner recovery requests. This historical image is outside the current pair. The revision samples the wired matrix before merging RF input. Only a cabled press can confirm a request.

1. Back up and compare the live settings before the [guarded upgrade](#guarded-hid-upgrade). From the first pairing trial, use the normal wired top left key confirmation. Verify the loader on the same port and append `--write <verified-loader-port> "$trial"` to the trial preview. Use the matching return preview with `"$prior"` only if a return is needed and the trial image verifies.
2. Check both wired links, typing, lighting and a fresh backup before testing a radio. Check that the live record matches. With all keys released, run `cargo flash-neuron --check-loader-keys --device <hidraw>`. This arms then cancels each request and verifies that confirmation is still required. It never sends Confirm. Each radio test restarts twice and temporarily stops typing. Use the current configuration HID path each time.
3. Run `cargo flash-neuron --test-rf --device <hidraw> --confirm-restart`. Require the RF completion report, matching settings, transfers on both ports and normal typing. Stop on any failure.
4. Start a Bluetooth LE observer that can show nonconnectable advertisements. Run `cargo flash-neuron --test-ble --device <hidraw> --confirm-restart`. Look for a fresh `Defy Test` advertisement, then its end. Verify the reported RAM base, settings, both hands, lighting and a layer hold. No pairing prompt is expected.
5. Builds since 26 December 2026 refuse this test. Pair from the slot menu in step 6. For a temporary [pairing test](connection.md#bluetooth-passkey-entry), open Bluetooth settings on a host with a display. This can be the USB computer. Run `cargo flash-neuron --test-pair --device <hidraw> --confirm-restart`. Choose `Dygma Defy` within a minute. Enter the six digits from that host on the physical top row or lit right number pad within 28 seconds of connecting. The sixth release submits the code. Keep it private. Try both hands and a layer hold in a blank editor. Type for at least a minute. Hold both outer top corners together for one second, then release both to return to USB. If left alone, the trial ends 180 seconds after authentication. Verify which event ended the session. Remove the temporary device on the host afterwards if it was remembered.
6. For the separate [saved device trial](connection.md#bluetooth-peer-storage), use `cargo flash-neuron --test-devices --device <hidraw> --confirm-bond-storage`. This can write pairing credentials to the Neuron and the host. Keep the cables attached and switches off. Wait for the menu, then tap and release one of the first five top row keys after the outer left corner within 30 seconds. To forget a saved device, hold the red key below its slot for one second. Release it before choosing a slot in the refreshed menu. Empty slots pair as in step 5. Occupied slots only accept the saved host. Keep the host pairing, use the corners to return and check the report. Repeat with the same slot after a USB power cycle. Require typing without another code and the same lighting and USB checks.
7. Test another host in a different slot. To forget just one device, reopen the menu and hold the key directly below its slot for one second. Check that the report identifies the intended slot and the other host can still reconnect. Remove the obsolete pairing from that host before reusing the slot. Tap the outer left corner to exit the menu without changes.
8. The tool waits for a fresh USB instance with the same serial and port. The limit is 485 seconds for saved devices, 305 seconds for temporary pairing and 30 seconds for the other tests. It checks the entire settings record, prints both link counters and verifies the reported test mode. To read the report again before another reset, use `cargo flash-neuron --radio-status --device <hidraw>`. If USB fails to return, power cycle once and check the wired mode. The internal recovery button remains the fallback.

**Hardware result, 22 December 2026.** Physical entry on the original USB port reached N2. S140 matched, the guarded update verified CRC32 `6c9ce380` and the Neuron returned to wired operation. The owner confirmed typing and layer lighting. The Configurator loaded the board. Both [radio tests](connection.md#neuron-radio-tests) passed. The original 7,852 settings bytes matched after the install and both radio tests. Neuron, left and right requests armed and cancelled successfully both before and after the tests. Pass `--press` to `--check-loader-keys --device <hidraw>` to also verify a real top left press without entering N2. The scanners were unchanged.

The owner also confirmed the physical top left key with `--press`. The first checker tried to arm the right scanner request while the key was still held and got `Unavailable`. After release all three requests passed. The checker now runs the physical press last. The USB instance stayed unchanged. The mixed input test verifies that wireless rows cannot confirm a request even with both cables present.

**First pairing attempt, 22 December 2026.** The top left key reached N2 from `6c9ce380`. The guarded installer verified `ce715a62`. Both links and all three confirmation paths passed, and the owner verified typing and lighting. The second host saw `Defy Trial`. Selecting it reached the passkey request but the Neuron cancelled entry with result 1. Wired mode returned with all 7,852 settings bytes unchanged. This result did not distinguish Escape from a missing link. The revised test computes its public key before advertising, waits for both links before the first digit and distinguishes Escape (3), a lost link during entry (4) and an invalid entry state (5 or 6). The guest now reproduces a link interruption before entry.

**Pairing startup and scanner interruption, 22 December 2026.** Installed `7a2c681e` and verified wired typing, lighting and all three confirmation paths. Both attempts timed out after 135 seconds without a USB return. A USB power cycle restored each. In the archived ELF, the main task, settings load and nested model constructor reserve 10,272, 26,304 and 7,920 bytes. Their sum exceeds the 40,612 bytes above static RAM. This establishes an overflow but does not establish the exact instruction that stalled the controller.

The guarded update to `969eb983` verified 138,208 bytes by CRC. In place settings decoding removed the nested constructor. The [trial check](../tools/xtask/src/trial/stack.rs) measures the main and load prologues in the target ELF, now 19,904 bytes combined, and requires 12 KiB of reserve. This is a regression check on two frames. Other call paths and interrupt depth still need independent review. Both hands, layer lighting and the three confirmation requests passed. BlueZ observed the advertisement, connected and displayed a passkey. A lost scanner link during entry returned result 4. USB returned automatically with all 7,852 settings bytes intact.

**Scanner reconnect trial, 22 December 2026.** Installed `6c42a6a8` (138,520 bytes). All three confirmation paths, hands, lights and settings passed. Both local Bluetooth attempts reached passkey display. One hit the authentication timeout and another cancelled on a scanner interruption. Both automatically returned to USB. The 250 ms reconnect limit was shorter than the [scanner's 300 ms retry](../firmware/dygma/defy/rp2040/src/lib.rs). We did not capture which scanner dropped or why.

**Scanner timing trial, 22 December 2026.** Installed `a4e9362c` (138,440 bytes). The [keypad](connection.md#bluetooth-passkey-entry) tracks each scanner separately. During pairing the SPI interrupts run at priority 5, ahead of the RTC1 and Bluetooth event handlers at priority 6. Both hands and layer lighting worked. All three confirmation requests armed and cancelled. The computer displayed a private code. The owner entered it and saw both strips flash blue. S140 reported confirmation failure `0x84` in authentication event `0x19`. The cause remains unknown. Wired mode returned automatically and all 7,852 settings bytes matched.

**Pairing lights, 22 December 2026.** Installed `6f4a4731` (135,840 bytes) and verified the [revised scanners](defy-halves.md#brief-wired-interruptions) on both halves. Two local BlueZ attempts displayed the code and timed out after 28 seconds. The owner entered six digits and saw the left strip moving with the left top keys lit. The right strip did not animate. This build did not report which stage timed out. Both attempts returned to USB with matching settings and all three confirmation paths working.

**First authenticated session, 22 December 2026.** Installed `90aa3b15` and verified both wired links and the three confirmation requests. The owner confirmed typing, layer changes and both moving strips. The local BlueZ host paired, resolved HID services and registered input devices. S140 accepted 461 reports in the temporary session. The owner reported repeated letters from single taps. The automatic USB return preserved all 7,852 settings bytes. The host had no saved trial peer.

**Repeated scanner handshakes, 22 December 2026.** Installed 136,904 bytes with CRC32 `fe2ba030` after simulating 6,814 states per erase limit. The first attempt ended during digit entry. The second paired and S140 accepted 150 HID reports in 30 seconds. Both scanner handshake counters saturated at 255. The owner reported interruptions to typing and lighting during Bluetooth and normal typing after USB resumed. All 7,852 settings bytes still matched. The private archive is `~/Documents/Dygma/defy-2026-12-22-typing-ZkjgwC`.

**Scanner retry trial, 22 December 2026.** In wired mode on `fe2ba030` the handshake counters rose from 12 and 8 at 11:01 AWST to 66 and 61 at 15:23 with no recorded expiry. Rechecked the saved settings and installed `33f47051` after the owner's physical confirmation. The application CRC matched, the Neuron restarted and all three loader requests armed and cancelled. Both cabled scanners were online. All 7,852 settings bytes matched. Private archive `~/Documents/Dygma/defy-2026-12-22-busy-igQiZa`.

With separate physical confirmations we installed the [scanner retry build](defy-halves.md#brief-wired-interruptions) on the right then the left. Each matched all 221,184 bytes. The owner verified wired typing and lighting after each restart. Three Bluetooth attempts found the keyboard and displayed a private passkey. Each stopped at `TIMEOUT` result 2 detail `0x17` before the sixth digit registered. All three returned to USB with identical settings and both links active. The owner reported entering the digits in order. These results give no per socket counters during authentication.

**Entry diagnostics, 22 December 2026.** After 6,828 simulated recovery states per erase limit, installed `fbdc1f64` with the owner's confirmation. The first timeout recorded three accepted digits, no ignored or early press and at least 255 handshakes on each cable. Another session ended at authentication with status `0x84`. In wired mode the physical switch checker confirmed press and release on all four right digit positions using `--remaining 1e00`. It took multiple attempts.

For a separate right hand test the host displayed instructions to tap just those four switches. This should time out and return the accepted count. The first run stopped when the left scanner failed to report for one second before the owner typed. The second returned three accepted digits, an early press and both counters saturated. In a third run the owner pressed additional keys and authentication failed. That run cannot establish a repeat. USB returned with matching settings and working loader requests after every run. The private archive is `~/Documents/Dygma/defy-2026-12-22-counts-KTq9z0`.

**Cable clock trial, 22 December 2026.** The owner confirmed the installation of 137,344 bytes with CRC32 `c3b60360` on the Neuron after 6,832 recovery states per erase limit and 17 S140 guest cases. Both scanners stayed on `17bccf53…8605`. The Neuron booted, the settings matched and the loader requests armed and cancelled. The first controlled four key test during Bluetooth authentication accepted four digits and recorded one handshake per side in 28 seconds. USB returned automatically with all 7,852 settings bytes identical. This compares to three accepted digits, an early press and at least 255 handshakes per side before the changes. These results do not isolate the effect of the clock request from constant latency mode or the entry change. Private archive `~/Documents/Dygma/defy-2026-12-22-clock-KZpS57`.

The owner confirmed moving or unplugging USB before the four key test. Settings matched on reconnection. Two subsequent live BlueZ sessions paired, resolved HID services and ran the full 30 seconds of typing. S140 accepted 156 and 356 reports respectively. Each socket recorded zero additional handshakes during each typing window. The owner reported that the second test worked perfectly. Both trials automatically returned to USB with identical settings and three working recovery requests. The attached Configurator loaded the Defy. BlueZ listed no saved trial device. No bond was written on the Neuron.

**Extended trial installed, 22 December 2026.** After 18 simulated S140 cases and 6,844 recovery states per erase limit the owner confirmed the upgrade from `c3b60360` to `0e7ec221`. The Neuron verified 137,736 bytes. Both scanners stayed on `17bccf53…8605`. Wired typing and layer lighting passed. BlueZ paired temporarily and the owner confirmed typing, lighting and [deliberate USB return](connection.md#returning-from-the-bluetooth-trial). S140 accepted 728 HID reports in about 90 seconds with zero additional scanner connections on either side. The firmware reported the corner gesture. Both links, the attached Configurator load, three recovery request cancellations and all 7,852 settings bytes checked out on USB return. No pairing was retained. Private archive `~/Documents/Dygma/defy-2026-12-22-extended-ZrVL13`.

**Device slot candidate, 22 December 2026.** The initial build exceeded the stock application erase boundary and the rehearsal refused it. Only the radio trial and its Cortex M4 radio guest now build the Neuron package with size optimisation `z`. CRC32 `79340d3a` covers 144,392 application bytes. The guard checks the exact candidate erase end at `0x52000` and the installed application's erase end at `0x50000`. Both fit inside stock's `0x53000` boundary. The return to the shorter application leaves two unused pages above its erase end. Neither return path clears the separate pairing pages. The [stack check](../tools/xtask/src/trial/stack.rs) counts the 10,176 byte main frame plus the larger of settings load (9,648) and the device trial (14,688), leaving 15,688 bytes for other calls and interrupts. This is a partial static check.

**First slot attempt, 22 December 2026.** The owner confirmed installation of `79340d3a`. Both wired halves typed and changed layers. The first device trial returned stage settings, result 3 and detail 0 before opening the menu. No peer pages were read or written. USB returned with both links and all 7,852 settings bytes intact. The old error grouped power and loader checks. The [revised checks](connection.md#bluetooth-peer-storage) identify the cause on the next failure.

**Cabled Bluetooth power check, 22 December 2026.** The guard verified `79340d3a` and installed `6b9d70c6` after 7,070 recovery states per erase limit. N2 acknowledged CRC and start but the Neuron did not enumerate until the owner reconnected USB. Both scanners then worked and the three loader requests armed and cancelled. Both attempts to select device 1 reached the menu and timed out with result 7. The owner saw blue animations on both sides. A separate wired switch check confirmed the intended press and release at row 0, column 1. Neither attempt reached pairing. All 7,852 settings bytes including the newly assigned Bluetooth key matched after each restart.

**Slot selection trial prepared, 22 December 2026.** A [scanner replay](connection.md#bluetooth-peer-storage) reproduced a missed press on either socket. This is a possible explanation for the two timeouts. The earlier build did not collect menu diagnostics. In wired mode after the second timeout the left handshake count rose from 5 to 29 in roughly five minutes while the right stayed at 5. Neither side reported an expiry. The revised application `7c8c31ad` passed 31 S140 simulations, 288 startup cases and 7,078 recovery states per erase limit. The measured stack frames use 24,880 of 40,552 bytes. Neither scanner needs an update for this test.

**Compact settings installed, 22 December 2026.** With the owner's physical confirmation N2 installed `12efab1d` over `6b9d70c6` and acknowledged the application CRC and start. USB returned normally. The first boot used the factory LED map and earlier saved key and macro data. Restored the verified live backup from immediately before the update, then saved it with the owner's approval. All 2,260 bytes matched a fresh read.

The owner confirmed the right and left scanner updates separately. Each passed the full check before installation and verified all 221,184 bytes afterwards with the [lighting timing build](defy-halves.md#wired-lab-build) `014502d1…1a66`. The settings matched after each restart. Both hands reported active links and all three loader requests armed and cancelled. The attached Configurator loaded ten layers and 33 fields. See [save timing and cable observations](defy-halves.md#brief-wired-interruptions). Bluetooth slot input still needs a physical test.

**Save timing installed, 22 December 2026.** With the owner's confirmation, N2 installed `09d7294b` over `12efab1d` after the loader, pointer, RF and S140 checks. Both scanners stayed on `014502d1…1a66`. USB returned with both links active, all three loader requests armed and cancelled, and the attached Configurator passed. All 2,260 bytes matched after restart and after an unchanged save. The owner confirmed that saving no longer made the LEDs flicker. [Short reconnects](defy-halves.md#brief-wired-interruptions) still occurred.

**Layer fades installed, 22 December 2026.** The owner confirmed Neuron `5332c0bb` over `09d7294b` and then the right and left [scanner updates](defy-halves.md#wired-lab-build) separately. N2 accepted the CRC and start. Both scanners matched all 221,184 bytes each with the new `19844701…2763` package. Both wired links were active with no expiries. The Configurator loaded all ten layers. All 2,260 settings bytes matched after each restart and all three loader requests armed and cancelled. The next build removes the setting.

**Saved host trial, 23 December 2026.** Slot 1 on `4d3b093e` advertised and connected. BlueZ reported authentication failure before displaying a code. The controller rejected event `0x13`. The exact parameter was not logged. [Linux](https://github.com/torvalds/linux/blob/master/net/bluetooth/smp.c) can omit its identity key when privacy is off. The [saved host revision](connection.md#bluetooth-peer-storage) `95b31226` handles that case and retains the passkey and authenticated encryption checks. Measured pairing frames use 25,680 of 44,072 bytes. No scanner change is required.

**Slot lighting trial, 23 December 2026.** The refactored controller `4d3b093e` already includes the menu retry logic. The [lighting revision](connection.md#bluetooth-peer-storage) `01843dc8` distinguishes an open menu from an active pairing attempt. The measured stack frames use 25,208 of 44,072 bytes. Both scanner applications stay unchanged. The standard USB build does not start this trial.

Both Bluetooth trials require cabled halves. RF typing still needs scanner coprocessor and power checks.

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
2. Once Rust enumerates, read diagnostics **before restoring anything**. With explicit live approval, add `--port <Rust-application-port>` to the diagnostic preview above. The [reader](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/neuron-inspect/src/spi.rs) checks Embassy USB identity twice and queries only hardware version, firmware version, `hardware.spi` and both current side IDs. For format 2 the reader automatically repeats the snapshot after two seconds. Keep the results local. No keys or key payloads are logged.
3. Check for IDs 1 and 2 and typing from each half. If either fails, keep the evidence and prioritise the approved stock rollback. Restoring settings cannot correct missing SPI traffic. If both work, restore the verified backup to RAM, verify again and retest typing, lighting and layout. Rust remains wired only and loses the settings on power loss.
4. Plan for [physical recovery](physical-recovery.md#first-physical-stock-rollback). Rust software entry stalled in the first trial. Do not depend on it. Recovery from an interrupted erase is unproven. No live authorisation carries over from a previous trial.

### Reading the snapshot

Later builds [removed](connection.md#removed-diagnostics) this. For recent HID builds with SPI diagnostics use `cargo flash-neuron --half-links --device <hidraw>`. The command checks the Defy identity and decodes a format 2 snapshot without reading key data or resetting a half. The first side and connection flags reflect history since startup. Compare two snapshots for current activity. Look for rising transfer counts, rejected packets, overflows and expiries. A socket with no traffic does not identify which stage of scanner startup failed.

The optional `spi-diagnostics` feature adds a read only Focus extension outside stock help and backup lists. The reply starts with the format number (1 or 2), LFCLKSRC, LFCLKSRCCOPY, LFCLKSTAT source plus 256 when running, LFCLKRUN and a reset high mask for pins 28 and 29. Clock and initial pin samples come after HAL and socket setup. Source 0 is RC and 1 is crystal. They cannot prove actual pin ownership.

Each socket then reports eleven unsigned words in [snapshot order](../crates/dygma-split-link/src/diagnostics.rs). These original counters saturate at 65535. Reads are individually atomic and may span transfers. The interrupt timestamp wraps every 65,536 ms. Socket order need not match hand order.

Format 1 ends here. [Format 2](../crates/dygma-device/src/diagnostic_wire.rs) appends 26 unsigned 32 bit values as pairs of decimal words, low word first, for 80 words overall.

1. The [live sample](../firmware/dygma/defy/neuron-wireless/src/diagnostics.rs) contains RTC1 COUNTER, PRESCALER, LFCLKSRC, LFCLKSRCCOPY, raw LFCLKSTAT (running is bit 16), LFCLKRUN request, completed housekeeping passes and RTC1 COUNTER at the last completion. Focus samples the registers on request even if the housekeeping timer has stopped.
2. Each socket contributes nine counts of RX DMA lengths in bytes, in order of 0, 1, 2, 34, 66, 98, 130, other valid lengths and invalid DMA. These are END events, regardless of subsequent packet acceptance. The histogram and pass counts wrap at 32 bits. The RTC1 counter wraps at 24 bits.
3. The reader reports changes between samples and bounds the sample interval using the host monotonic clock. The minimum spans the gap between transactions and the maximum includes both transactions. With a stable prescaler and running clock, expect roughly 32768 / (PRESCALER + 1) ticks per second. Avoid comparing across resets or multiple wraps. See the [QEMU checks](spis-timing.md#live-clock-and-transfer-diagnostics).

| Observation | Interpretation |
| --- | --- |
| Arm 0, 1 or 2 | No first RELEASE yet, already owned the semaphore, or armed after an ACQUIRED interrupt |
| Completed transfers, first and latest RX length, invalid DMA count | Zero completions can mean no clocks or a missing interrupt. A length of 65535 marks an invalid or overflowed transfer |
| Rejected slots, first side ID, connections | Slot parsing or dispatch failures include CRC errors. First ID survives a later disconnect. From `6f4a4731`, each successful handshake increments the count even if a half rejoined before its timeout. Earlier images record only whether a connection ever succeeded. |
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

Follow the [step by step recovery guide](../README.md#return-to-stock) for the **Defy Wireless Neuron**. The owner [confirmed the return to stock](physical-recovery.md#return-to-stock-with-desktop-bazecor) on 23 December 2026. Keep another input device available and back up your layout before recovery.

The KeyHoarder Neuron uses HID. Desktop Bazecor can reach the original [N2 bootloader](https://github.com/Dygmalab/Bazecor/blob/v1.13.0/src/api/hardware-dygma-defy-wireless/index.ts#L81-L97) (`35ef:0013`) through physical recovery. The first flash restores the Neuron alone. **Restart Bazecor** and run **Firmware Update** again with both halves cabled. The restored stock application can now use Focus to address the scanner loaders over I2C.

The original bootloaders and working cables are essential. The Neuron button only recovers the controller. See the [interrupted restore limitation](defy-halves.md#restoring-stock-with-bazecor) before considering any change to the halves.

## Installing from the Configurator

On the Configurator’s Firmware Update page, select **Get latest firmware** or **Choose a file**. Select **Install now** and wait for the prompt before pressing the confirmation key. Keep only this keyboard connected. Desktop and web look for the Neuron automatically after restart. If Chrome or Edge needs permission, select **Connect Neuron** and choose that same Neuron. If the keyboard does not reconnect after installation, use **Connect USB** and check your settings.

The `neuron-loader` crate describes the exchange without performing I/O. A host test compares it byte for byte with the guarded installer.

```sh
cargo xtask image bin <application.elf> <output.bin>
```

| Step | Check |
| --- | --- |
| Choose image | whole words, a stack pointer in RAM, a Thumb reset address inside the image, a padded image within the [application ceiling](memory.md#bluetooth-and-settings-pages) of `0x6B000` |
| Install | the keyboard identifies as `dygma defy` on `neuron-wireless` over HID; any version of this firmware is accepted |
| Loader entry | `Loader(Arm)`, the top left key, `Loader(Confirm)`, as the command line does |
| Before erase | historical N2 at `0x77000`, the MBR pointer and the radio host's CRC32 all match |
| Erase | the image's own pages only, never the settings slots or stock pages |
| Before start | the loader's CRC32 of the written image matches |
| Afterwards | the keyboard reconnects and its settings record is compared with the one taken before |

The app does not check which build is installed and cannot tell whether an image includes loader entry by key; an image without it leaves the internal button as the only way back into the loader. Setting `CONFIGURATOR_FIRMWARE` to a path preloads the image on the desktop.

**First install on 20 December 2026.** The desktop app reinstalled the image already on the keyboard (CRC32 `a14167c5`) with the owner's approval. Key entry, the checks, erase, write, CRC32 and start all passed, the app reconnected and reported the settings unchanged, and an independent backup matched the one from before byte for byte. The owner then ran the same install from the Pages build in Chrome over WebHID and Web Serial; it passed and an independent backup again matched. The loader is a separate USB device, so the browser asks for its serial port on the first install; later installs reuse the allowed port, and the keyboard is reopened without the chooser.

## Combined Neuron trial

The [combined image](connection.md#docked-configuration-check) keeps Bluetooth configuration and starts the RF gateway on USB power. The following commands preview the Neuron application paths without touching hardware. Use the stock 2.6.0 HEX files, the candidate ELF from the rehearsal and the archived `0181bdfc` ELF. If the temporary power diagnostic is installed, first use its matching archived installer and return image.

```sh
cargo flash-neuron --guarded-dock-config release.hex radio.hex candidate.elf
cargo flash-neuron --guarded-dock-return release.hex radio.hex return.elf
cargo flash-neuron --guarded-dock-stock release.hex radio.hex
```

Each write requires the loader port and the full reviewed target SHA256. The installer checks the historical N2 layout, S140 and RF prefix before erasing. Installation requires application CRC32 `2abcff4c`. The return requires `a1f14c33`. The trimmed build is 175,016 bytes, SHA256 `955df5d883598c1b6b6de91cec31b5bb23a9d56b611e97c1b6a5570f482f2b34`, one page shorter, so installs still erase to `0x5a000`. The status color build is 179,064 bytes, SHA256 `a1a624af4bd11d03df057749d555dbff8d4cab3f804533738a811748facca873`. The live save build is 178,856 bytes, SHA256 `ff1d0ead16f417a7524195ec10775569a626d602541cf764a379a0f52d69b867`. The slot dock build is 177,864 bytes, SHA256 `7c9fa177777aa08f11082a4d19d716423f0e720836138d01a7ede5ebdb5301d5`. The menu dock build is 179,688 bytes, SHA256 `a4e7a0d5378027fd8b641f42c4e77bed68ab8891b89e7159b1b602d10620e194`. The lit dock build is 179,384 bytes, SHA256 `1aa4363b67ab22146fe89a1b1b5de6949972614a61a7bb23e84f654636710ab7`. The hot dock trial is 179,288 bytes, SHA256 `4b590b52c426616a6a9af9377e5ca56faeadee14bcf9b4b9ddf3a307798b9251`. The blue selector trial is 179,280 bytes, SHA256 `89c0433eafd0395a125ad405137ce9c82ae547c17c1577ad1f0808bd70949484`. The dock counters trial is 179,368 bytes, SHA256 `90cc5ae2e335b6013143852199ec53a471edfe2a12baa7c580166eef3b2df125`. The late peer trial is 178,856 bytes, SHA256 `9922708afcfede2e2169b9a82fc80b2933e67ecb7fea2d210c569dfdfb69223f`. The quiet menu trial is 178,544 bytes, SHA256 `3ab74b9ff010b93422b1cdb6ecdcc637525cd632c63b7f8cfa3e1cccac6beea9`. The menu retry trial is 178,512 bytes, SHA256 `1b5c3665c7fd47bb9724711801d0166faab2f2310c35baade44c64f24b8faa8e`. The connected menu trial is 178,056 bytes, SHA256 `9c8e7ba57442dbf96b799ff9e0d846321ac14dbfd01af9a011c89db592a39224`. The peer timeout trial is 180,088 bytes, SHA256 `79ea3391b051d91295d7c5a6cf0edf6e8a04570ac764c7d1bb40055732921cb1`. The dock hold trial is 180,072 bytes, SHA256 `0d6690924284d31023e6290e91cdb158428c4489cb8727a146ee27326c11d5c9`. The key expiry trial is 180,056 bytes, SHA256 `670d749264e7bde77814379d3c045185a367f4b004c3964615fd91b97292ab1b`. The idle poll trial is 180,008 bytes, SHA256 `f9813de976a54f75bb5682705cc49547f9388e64006e801434a1808500d7805e`. The slot press trial is 180,192 bytes, SHA256 `c087aef8b127c124a277948c55d1de166b56d6042bd3d026d069f9d80a7db93b`. The slot hold trial is 180,136 bytes, SHA256 `ec99da3373ca6c2bbcf7d560ca0294b4a3fd29ad1bdfe74ec73c1026438be30a`. The menu diagnostic is 180,112 bytes, SHA256 `d3f0200e4f64a3e8f7067897d4d08ce47d536be77dc61d82eb79f32e823cf0cf`. The saved slot trial is 180,000 bytes, SHA256 `786336c135129ab60709341deef108436f5f697b6aba3430f9d4941737462989`. The early dock trial is 179,880 bytes, SHA256 `7b57c6855fe9c53065e6be4dfcf9f38ae7ab5643e250d4d7d991614471169371`. The previous trial is 180,128 bytes, SHA256 `1f1f43484c423daa57b2886f220f37955cf828f551a75df74bd55238983602f2`. The powered dock trial is 179,696 bytes, SHA256 `3a51ae271707a30c6f9ebe0d0c842c0970f09d3a4609a7753834e81a70ceaddb`. The temporary dock power build is 180,080 bytes, SHA256 `4c3bf5f4bf9020240219e38edc4e3ef903155bc40ae9a05ff01fa03d9f1eb4ad`. The dock trace build is 180,096 bytes, SHA256 `58afae3151d8f8b9374762f66d59af07658dfa37f4ca0e1f375fefaacdeab246`. The dock status build is 180,040 bytes, SHA256 `17c6b149e3fb1d2668a3ca80e8b883e920333dd86976896fd19b7dc8729c7f1c`. The retry build is 179,944 bytes, SHA256 `c1e7d128b483384fa85b2a9f0fbd707efe45c379ae6893fff4ecee123c998f62`. The RF diagnostics build is 180,016 bytes, SHA256 `55d3c20537627147ee2d3864768ad5462679879f28ba517356d5f48e5de18e83`. The USB timing build is 180,016 bytes, SHA256 `b2786371ba6b0f9c34c46bffc4c1fc9b2387d9571eaecfda322a57054999fee9`. The RF recovery build is 179,976 bytes, SHA256 `29f072103a0b40affb55856e058c2ff59b2a8d2dfe1b7f9464a4a68a768cbc74`. The temporary scanner recovery commands still require `79e8f0ad`. Use the matching archived installers to return from `2abcff4c` through `3a2a8b39`, `99d656ef`, `ba1899e0`, `0181bdfc`, `f947bfad`, `954980d0`, `79c25121`, `b0e1d497`, `02162705`, `e1b970f7`, `c9e52d76`, `dcb4b6e1`, `2aac3aba`, `7243c5b9`, `89d4966b`, `5f0b5a8e`, `1aa25006`, `8592dbe5`, `d81eaaa5`, `15b28551`, `ea8fd976`, `3ab1fbb8`, `0867b770`, `c578c862`, `08b4573e`, `09c117f5`, `b78a842f` and `e50dcf1d` to `79e8f0ad`. Stock recovery accepts an interrupted application. All three use the same 44 pages from `0x2e000` to `0x5a000` exclusive and leave the pairing and settings pages outside that range. Stock firmware can change those pages after startup.

On 24 December the Neuron acknowledged the 179,552 byte application CRC and start. USB returned with both cabled scanners online and all 2,324 settings bytes unchanged. The owner confirmed typing and layer lighting, including after a cold start. Both links returned and a second read matched the original settings. Neither half was flashed. A busy response to `--radio-status` means no completed trial report is available. It does not verify RF traffic.

## Temporary scanner recovery

### Dock scanner recovery

Use the [current catalogue](connection.md#docked-configuration-check) for local previews. Set the scanner directory to the output of the recovery job if using a named job.

```sh
packages=target/scratch/dock-catalogue/clock-build
cargo run -p neuron-inspect --features half-recovery --bin half-recovery -- --paged-right "$packages" dock
cargo run -p neuron-inspect --features half-recovery --bin half-recovery -- --paged-left "$packages" battery
```

These commands use local files only. The six page battery and 13 page dock plans have separate wired and stock returns. All 81 digest entries must match. The current dock package starts with SHA256 `bca9ff39` and the full target starts with `98077147`. The battery package starts with `fbb77fd7` and the full target starts with `5aede215`. The battery and mixed packages now fill all six and ten allocated pages respectively. The tool rejects old package digests and folders containing both radio scanners. The desktop tool accepts a dock write on either half, with `--write-left` or `--write-right` and the full target SHA256. Mixed and battery targets remain preview only. The temporary recovery Neuron previously used on hardware has a different catalogue. Do not use it for these images.

The temporary controller uses volatile settings. Archive the installed combined Neuron ELF as `target/trial-candidate/a4e7a0d5378027fd8b641f42c4e77bed68ab8891b89e7159b1b602d10620e194/neuron-wireless.elf`. The rehearsal verifies its application digest. Supply an existing Bazecor JSON export in `DYGMA_BACKUP` for the historical emulator fixture. Configurator TOML backups are separate.

```sh
XTASK_JOB=gateway cargo xtask trial --paged-trial "$packages"
gateway=target/xtask/jobs/gateway/scratch/trial/candidate.elf
cargo flash-neuron --guarded-paged-dock "$release" "$radio" "$gateway"
cargo flash-neuron --guarded-paged-dock-return "$release" "$radio" "$archived"
cargo flash-neuron --guarded-dock-stock "$release" "$radio"
```

These previews use the release and radio HEX files and the archived combined application ELF. Installation requires the combined application CRC32 `a1f14c33`. Return requires the 113,184 byte temporary application CRC32 `c052fd7a`, SHA256 `3244689d1097733d5aa4aa4b9d0b89a042f8fb0232054dd7aacd26646115823b`. All three plans cover exactly 44 pages from `0x2e000` to `0x5a000` exclusive and require the S140 comparison for live writes. The simulations assume the loader remains accessible. They cannot verify radio supply or charger behaviour.

The emulator passed 288 startup cases. Under each erase limit it recovered all 7,194 interruption states across installation, return and stock rollback with blank and populated settings. The new catalogue uses stock 2.6.0 as the source for the dock plan and the wired scanner for the battery plan. With this temporary recovery controller installed and the selected half in recovery, `--paged-right "$packages" stock --check` compares the entire stock image. Use `--paged-left` for the other side. This briefly resets the selected scanner. The client declines erase confirmation. A catalogue without a matching source fails before opening the port. Neither a match nor a successful simulation authorises a wireless write.

On 24 December the previous temporary application verified all 221,184 bytes of each installed wired scanner before separate stock installs. Each stock install used six pages and verified all 221,184 bytes. The combined Neuron returned after each install with all 2,324 settings bytes unchanged. This exercised the stock and wired comparison paths. Neither custom wireless scanner was installed.

#### Earlier physical comparison

On 24 December 2026 the first approval expired before loader entry. The next request installed the temporary recovery application from the archived slot cancellation build. The right and left ports opened in 818 and 817 ms. Both read checks matched all 221,184 bytes of `d1a809f0` in 21.929 seconds each, then cancelled without an erase. The wired check requests the battery plan to identify the source, so these checks do not demonstrate a physical 13 page transfer.

Two return confirmations expired. A desktop Start prompt allowed the owner to choose when to start the key window. The Neuron verified the Bluetooth application CRC and accepted start. USB only returned after a power cycle. Both scanner links returned, all three loader requests armed and cancelled, and all 2,324 settings bytes matched the backup. The owner confirmed the normal layout. The restart delay remains unexplained.

The ARM replay covered 24 cases. Each hand recovered from 430 interrupted dock installs and 442 interruptions for each of the two return images. The Neuron rehearsal checked 6,614 states per erase limit including blank and saved settings. These results assume working loaders.

### Earlier mixed scanner recovery

The temporary wired Neuron application is for [six and ten page scanner recovery](defy-power.md#scanner-size-and-recovery-rehearsal). Its settings are volatile. It requires physical confirmation for recovery and loader entry. It disables the coordinated installer and uses separate USB product names for the left and right paged interfaces. The ordinary firmware keeps its four page limit.

Rehearse offline with the published stock package, the saved wired scanner and the archived Bluetooth ELF described below. Keep the two job directories separate.

```sh
XTASK_JOB=scanners cargo xtask scanner-budget --monitor
packages=target/xtask/jobs/scanners/scratch/scanner-budget/clock-build
DYGMA_BACKUP=/private/path/export.json XTASK_JOB=gateway cargo xtask trial --paged-trial "$packages"
files=target/xtask/jobs/gateway/scratch/trial/clock-build
cargo run -p neuron-inspect --features half-recovery --bin half-recovery -- --paged-right "$files" wired
```

The rehearsal checks the 72 catalogue hashes against the linked image and the desktop plans. The candidate is 111,000 bytes with SHA256 `4273b33394b1075523f7f395ca66123a0d40a8a077a375eea286c3c9a60c3b27`. The [guarded installer](../tools/neuron-inspect/src/guarded.rs) accepts `--guarded-paged` only from the archived Bluetooth build with CRC32 `cd99466d`. The reverse mode `--guarded-paged-return` requires recovery CRC32 `83afe49c` and the archived Bluetooth ELF. Both take the release HEX, radio HEX and destination ELF. Without a write argument both run offline.

The [desktop tool](../tools/neuron-inspect/src/paged_recovery.rs) accepts `--paged-left` or `--paged-right` followed by the directory and one of `wired`, `stock`, `battery` or `mixed`. All default to local checks. The last two are preview only. Wired and stock returns require an explicit matching side and full destination SHA256. The first hardware check should use only `wired --check`. This temporarily resets the requested half, compares all 221,184 bytes against the saved wired image and declines the erase confirmation. Verify both links after restart. Compare fresh settings backups before the trial and after restoring Bluetooth.

That earlier catalogue included [RF queue recovery](defy-power.md#recovering-when-the-reply-queue-fills). Compared with `1cc4bdc5`, only the scanner digests and battery image length changed in the recovery controller. The battery package grew from 24,064 to 24,320 bytes. The mixed package remains 40,704 bytes. The earlier `1cc4bdc5` build included the [third synchronisation query](defy-power.md#recovery-after-a-missing-status-reply) in its scanner catalogue. Compared with `74263566`, only the catalogue hashes and mixed scanner length changed, from 40,192 to 40,704 bytes. The earlier build handles [delayed voltage replies](defy-power.md#delayed-voltage-replies). Only catalogue hashes changed from `cfbf563c`, which included the [voltage provider fix](defy-power.md#voltage-provider-selection-and-retries). Compared with `504aa205`, only the scanner hashes and mixed image length changed, from 39,936 to 40,192 bytes. This candidate has only been rehearsed offline. Build `504aa205` included the [contact bounce fix](defy-power.md#contact-bounce-during-cable-recognition). Only catalogue hashes differ from the [first cable report trial](defy-power.md#releases-during-cable-recognition) `43d3d934`. Both have only been rehearsed offline. Compared with temporary build `31821428`, the earlier `36203aba` build changed only the embedded scanner hashes and the mixed scanner length from 40,960 to 39,936 bytes. The temporary application booted on the physical Neuron. Keep the archived tool and images together for each build.

**Right comparison retry, 23 December 2026.** Temporary Neuron `5cdac31f` booted with both links online. The rebuilt client opened the right diagnostic port after 816.538 ms and matched all 221,184 bytes of the wired reference in 21.929 seconds. Linux recorded 22.083 seconds from product enumeration to disconnect. No erase was requested. Both links returned before and after the guarded restore of `cd99466d`. Two fresh settings reads matched the three preflight backups of 2,324 bytes each. The previous interruption did not recur and its cause remains unknown.

**Interrupted comparison, 23 December 2026.** The first confirmation expired. The next one succeeded and Linux enumerated the right diagnostic interface for 10.262 seconds on temporary Neuron `5cdac31f`. The earlier successful comparisons lasted 22.107 and 22.115 seconds. The [session](../firmware/dygma/defy/neuron-wireless/src/recovery/paged.rs) allows ten seconds for USB connection, the 48 byte opening request and its acknowledgement. The source read has a separate 90 second limit. The original BrokenPipe log cannot distinguish a handshake timeout, an interrupted read or an external disconnect. HID returned and disconnected twice before N2 returned. Restored `cd99466d` and verified all 2,324 settings bytes. No scanner erase or write was requested.

The rebuilt host tool was used for the repeat comparison. It reports time to open the port, elapsed comparison time and the failed read stage with exact byte counts. A failed cancellation after the source read is reported separately. The [USB replay](../firmware/dygma/defy/neuron-wireless/tests/capture/recovery/paged.rs) checks every truncated opening request on both halves and seven read cuts per side. No partial opening reset a scanner and no interrupted comparison sent an erase confirmation.

**Physical comparison, 23 December 2026.** The guarded update from `cd99466d` verified `94ade36d`. The temporary controller reported disabled settings and active links. The first right request expired with `KeyRequired` before loader entry. With a desktop Start prompt before arming, the right and then left checks each matched all 221,184 bytes of the wired reference, SHA256 `d1a809f05793115d05f4e3dc096f63564ddd6b65dac72efa1452bf2c3de3f1da`. Neither check requested an erase. Both links returned after each comparison. The reverse update verified `cd99466d`. Settings reported Loaded. Two independent reads after return matched both original 2,324 byte records. The owner confirmed typing with both hands and normal colours after a layer hold and release.

This verifies physical selection, readback and cancellation on both sides. Larger scanner writes and interrupted restores remain simulations. Check the installed firmware before attempting either direction. The Neuron recovery button cannot restore a damaged scanner loader or radio coprocessor.

## KeyHoarder pairing survey

The Defy found on USB on 23 December reported KeyHoarder 0.1.0. Both private settings reads matched the archived slot cancellation build. Version and settings alone cannot identify the running application. The [guard](../tools/neuron-inspect/src/guarded.rs) checks the installed CRC before erasing in each direction.

| Offline preview | Required source CRC32 | Target CRC32 | Bytes | Exclusive erase end |
| --- | --- | --- | ---: | --- |
| `--guarded-kh-survey` | `cd99466d` | `55225360` | 92,992 | `0x45000` |
| `--guarded-kh-return` | `55225360` | `cd99466d` | 149,136 | `0x53000` |

Rehearse offline with `DYGMA_BACKUP=/private/path/export.json cargo xtask trial --keyhoarder-survey`. The return ELF must reproduce application SHA256 `0498c0b2ad0281bb36361556b1f8e4a8ae320fe8626d7b7db09e4a9528e8ff78`. The survey SHA256 is `3ff5d016ca3d984a8f547f201efcf4c65e29cc2d451726d9f9a0e4a20ffeb9b2`. Both require the historical N2, MBR pointer and RF prefix checks. Both use the top left key to confirm loader entry. Keep the recovery button accessible.

The [survey](defy-power.md#read-only-pairing-survey) runs only on request. This variant requires the scanner seal for version `00010000`, program length 11,776 and program CRC32 `57c84c85`. It never issues a scanner erase or program request. The temporary Neuron runs with volatile defaults. Verify the original settings after returning to the archived application.

**Physical return, 23 December 2026.** The owner confirmed both Neuron transitions with the top left key. The earlier version 1 installer verified `ee94635d` and then `cd99466d`. The [read only survey](defy-power.md#read-only-pairing-survey) succeeded. The restored application reported Loaded. Two fresh settings reads matched all 2,324 bytes from before the trial. Link counts held at seven left and four right between samples, with no expiry, overflow or rejection. The owner confirmed typing with both hands and the return of normal colours after a layer hold.

**Version 2 return, 23 December 2026.** Both halves matched the Neuron on `55225360`. The first return prompt expired before loader entry. The next confirmation restored `cd99466d`. Both links were active with no expiry, overflow or rejection. Two reads matched all 2,324 bytes of the original settings.

## Stock pairing survey rehearsal

The [pairing survey](defy-power.md#read-only-pairing-survey) reads both stock scanners through a temporary Wireless Neuron application. The older capture installer below requires a specific KeyHoarder installation. This rehearsal starts from the published stock 2.6.0 application and uses the historical N2 loader. No installed firmware version is inferred from these simulations.

**Avoid Focus software entry for this experiment.** Its stock handler requested two EEPROM page erases in the replay. The survey assumes entry through the [physical recovery button](n2-bootloader.md#recovery-selection-in-qemu) in both directions. The diagnostic has no software loader entry, settings writer or scanner writer. The button route can still update loader records. A failed return could interrupt typing until recovery succeeds. Keep a fresh verified Bazecor export and a separate keyboard available.

Offline checks from the project Nix shell use a local export for the separate simulated USB typing check. The commands below never supply a port or authorise a write.

```sh
DYGMA_BACKUP=/private/path/export.json cargo xtask trial --pairing-survey
release='official/Firmware-release/Defy/Wireless Neuron/2.6.0/Wireless_neuron.hex'
radio=official/NeuronWireless_defy/libraries/rf_host_device/rf_host_device/bin/rf_host_device.hex
survey=a267e4010ab49f46299e06b64f2299811b20ecb37afffd9f8317a7506902aa11
cargo flash-neuron --guarded-pairing-survey "$release" "$radio" "target/trial-candidate/$survey/neuron-wireless.elf"
cargo flash-neuron --guarded-rollback "$release" "$radio"
```

The [installer](../tools/neuron-inspect/src/guarded.rs) pins the survey application to 87,584 bytes, CRC32 `a0f5e60a` and an erase ceiling of `0x44000`. It requires the stock application CRC, historical N2, MBR pointer and RF prefix. The existing stock rollback restores 149,336 bytes with CRC32 `ea0a24e6` and an erase ceiling of `0x53000`. Rollback permits an incomplete application. Neither path changes the RF prefix. The diagnostic waits ten seconds for a capture host. The desktop option `half-capture --survey-pairing` needs the matching diagnostic and must be started in time for its handshake.

On 23 December the [loader simulation](../qemu/trial-guest/src/bin/startup/pages/rollback.rs) exercised 707 installation and 1,204 return interruptions per storage pattern at each of the `0x75000` and `0x77000` limits. The model filled `0x6b000..0x77000` with erased words or a synthetic pattern, including stock FDS and EEPROM even at the lower limit. All 7,644 stock restores matched the preinstall snapshot from address 4. The simulated button selection, startup and USB checks are separate. They do not prove physical loader access or preservation of a specific device's settings.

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

### Physical capture on 21 December 2026

With the owner's approval the cabled Defy ran the round trip above. The original HID build reported Saved. All three settings reads before loader entry were identical. Both entries used the top left key and matched the historical N2 CRC and MBR pointer at `0x77000`. The guarded installer checked the RF prefix and source application before each erase. N2 acknowledged CRC32 `48ce1e26` and start for the diagnostic, then `d54abd9a` and start for the original application.

The first diagnostic window expired without a capture. HID returned, the Configurator loaded all ten layers and the owner confirmed both sides typed. After a USB reconnect the [receiver verified both stock applications](defy-halves.md#usb-stock-capture). HID returned after the read and again after restoring the original Neuron application. All seven settings records matched the original 7,852 bytes. The last Configurator check reported Loaded and the owner reported normal typing on both sides after reconnecting. The final USB device number was unchanged between reads, so the host log does not independently establish a cold start after the return.

Neither scanner was written. The backups cover the scanner application erase spans. They exclude the loaders, pairing sectors and radio processors.

## Coordinated Defy update

The Wireless Neuron needs the coordinated update service first. Older KeyHoarder builds, including `f5c2d72f`, need a [controller update](#neuron-radio-trial) before the first combined session. A stock controller speaks a different protocol. Keep the Neuron and both halves cabled, battery switches off and USB powered. Close other configurators and save or discard edits first.

The Linux [updater](../tools/neuron-inspect/src/hid/update.rs) accepts the verified original 221,184 byte scanner capture and the pinned wired brightness build. Both scanner captures must be kept for recovery. The current left and right stock images are identical. Use the release, radio and trial variables from the [Neuron build](#neuron-radio-trial). Preview without a device first.

```sh
scanner=target/half/defy-bright-lab.bin
elf="target/trial-candidate/$trial/neuron-wireless.elf"
cargo flash-neuron --update-defy "$stock_capture" "$scanner" --controller "$release" "$radio" "$elf"
```

For the full update, append `--device "$hid" --backup "$new_record" --write "$scanner_sha256" "$trial"` with a new private backup path and the reviewed digests. To update only the scanners, omit `--controller` with its three paths and omit the final controller digest. The updater checks the live settings and writes and verifies a fresh backup before asking for a single tap of the top left key on the left half.

1. The `UpdateDefy` request has its own confirmation. A normal loader or recovery confirmation cannot start it. USB returns on the same physical port as `Defy update`.
2. The host and Neuron check the right scanner, then the left. A `WINDOW` response enables a 16,384 byte check, including the seal, application and padding. The Neuron checks the pinned digest and the host compares every byte. Only a match on both ends permits a side specific `SKIP` reply. This skips the unused tail. An older Neuron such as `18ffed63` sends the full capture instead. A changed scanner must pass the full 221,184 byte check before any erase and the full readback after programming. Individual recovery always reads the full capture. Only one address is active at a time. Both reset lines pulse together.
3. After verifying the left half the host sends either stop or the controller loader request. The Neuron probes N2 and checks power while USB is still active. Failure or expiry before this point ends the session without entering N2. The host checks the loader, pointer, RF prefix and S140 before comparing the target application CRC. A matching application starts without a write. Otherwise the normal guarded update requires the pinned source and checks the upload before start.
4. The host waits for the original HID identity and compares all live settings with the backup. It times the scanner transfers, Neuron checks, application CRC and USB return separately. It never restores automatically. An interrupted update can leave different versions installed. Check both halves before retrying and retain the [individual recovery paths](#guarded-scanner-recovery).

**Hardware result, 23 December 2026.** With `f5c2d72f`, one tap updated both scanners to `aa30b203…2e9b` and verified 221,184 bytes on each side. The Neuron returned directly to HID. All 2,256 settings bytes matched. That build disabled the USB peripheral before the loader power check, which requires USB regulator readiness. The revision calls the guarded loader path while USB is still active. The simulator checks this ordering and rejects a controller handoff after a failed scanner check.

Installed the 143,728 byte revision `18ffed63` through the individual Neuron loader. The application CRC and start were acknowledged. On the next single tap, Linux saw `Defy update` at 00:43:19 AWST, N2 at 00:44:04 and the original Defy HID in the same second. Both complete scanner reads matched, as did the Neuron application CRC. All three image writes were skipped. The settings matched the fresh backup, both links returned and the attached Configurator loaded the keyboard. A second single tap repeated the same sequence from 00:44:47 to 00:45:32 with identical settings and a fresh Configurator load. Installing three changed images in one session remains untested on hardware.

**Scanner window timing, 23 December 2026.** One tap on `18ffed63` verified both current scanners in 43.60 seconds, installed `4d3b093e` on the Neuron and returned to HID in 53.08 seconds. A second run on the new build skipped all three matching images. The scanner checks took 3.56 seconds. The Neuron checks took 140.12 ms, including 56.52 ms for the application CRC. Loader entry through start took 1.09 seconds including those checks. The complete interval from confirmation to the original HID returning was 6.56 seconds. Both runs preserved all 2,256 settings bytes. The timings exclude the initial backup, waiting for the key press and comparing settings after reconnection.

### Firmware size checks

The [controller build](../tools/xtask/src/firmware.rs) and [Neuron rehearsal](../tools/xtask/src/trial.rs) compile Rust’s `core` library with the firmware release profile. The Nix lock file pins the toolchain and the shell includes `rust-src`. Cargo’s `-Zbuild-std=core` is experimental. Only the firmware Cargo subprocess receives `RUSTC_BOOTSTRAP=1`. The scanner build already uses this option.

These are application image bytes from Rust 1.100.1, including alignment padding. Static RAM stayed unchanged. In the radio trial, optimising `keyboard-engine` for size already reduced the revised application from 147,264 to 145,424 bytes before rebuilding `core`.

| Controller | Prebuilt core | Rebuilt core | Bytes saved |
| --- | ---: | ---: | ---: |
| Defy radio trial | 145,424 | 143,728 | 1,696 |
| Defy standard | 72,944 | 71,216 | 1,728 |
| Voyager | 81,848 | 80,160 | 1,688 |
| Moonlander | 84,608 | 82,568 | 2,040 |

The `18ffed63` radio trial had 3,728 bytes left before the guarded erase boundary at `0x52000`. The scanner window check uses another 320 bytes, leaving 3,408. The measured pairing frames still need 25,200 of the available 44,072 stack bytes. Both ARM targets already abort on panic. Explicitly setting `panic=abort` saved zero bytes. Immediate abort would bypass the Neuron failure report and scanner shutdown handlers.

## Guarded scanner recovery

The [scanner service](defy-halves.md#forced-scanner-recovery) is built into the Neuron application with `first-save` and `half-recovery`. The new image starts HID directly. It can reset both cabled halves and write four sectors of one selected scanner. Keep the battery switches off during tests. The top left key confirms Neuron entry and right recovery. The top right key confirms left recovery. Keep power connected throughout each transfer. If the half loader cannot respond, restoring the Neuron alone cannot repair it. The [first](#right-half-trial-on-21-december-2026) and [revised](#revised-right-trial) trials used earlier images with a recovery window at boot.

| Direction | Required source CRC32 | Target CRC32 | Target bytes | Erase range |
| --- | --- | --- | ---: | --- |
| `--guarded-recovery-install` | `d54abd9a` | `319d4fa5` | 105,424 | `0x2E000..0x48000` |
| `--guarded-recovery-update` | `4689216f` | `319d4fa5` | 105,424 | `0x2E000..0x48000` |
| `--guarded-recovery-undo` | `319d4fa5` | `4689216f` | 103,760 | `0x2E000..0x48000` |
| `--guarded-recovery-return` | `319d4fa5` | `d54abd9a` | 85,168 | `0x2E000..0x43000` |

### Offline recovery rehearsal

Use the same release, radio and normal ELF as the stock capture rehearsal. Set `left` and `right` to their verified captures. Keep the previous keys build in `target/half/defy-keys-verified.bin` for direct update tests. Retain the [first lab packages](#right-underglow-trial) and the three SPI builds at `target/half/defy-{keys,wired,strip}-spi.bin`. Keep the previous brightness builds at `target/half/defy-{keys,wired,strip,bright}-levels.bin` for the [brief interruption tests](defy-halves.md#brief-wired-interruptions). The working strip image is `72102095…0d71`. Use `--recovery-update` in place of `--half-recovery` for the direct migration from the earlier recovery Neuron. These checks run offline.

```sh
DYGMA_BACKUP=/private/path/export.json cargo xtask trial --historical --candidate --rc-trial \
  --n2-reboot --spi-diagnostics --settings-diagnostics --first-save --upgrade --half-recovery
cargo build --locked --release -p neuron-inspect --features flash,half-recovery --bins
cargo test --locked --release -p dygma-neuron-wireless --features half-recovery --test capture -- --include-ignored
previous=7c94ae7146a694da63a71c6f6f9c1af75bce567e96d930e517de98c258d6ac7d
rescue=606318c9dbb0bc071ca3146e7e1b36c9501cd91bb0267a62e5b3bbb6b24c260e
target/release/neuron-flash --guarded-recovery-update "$release/Wireless_neuron.hex" "$radio" "target/trial-candidate/$rescue/neuron-wireless.elf"
target/release/neuron-flash --guarded-recovery-undo "$release/Wireless_neuron.hex" "$radio" "target/trial-candidate/$previous/neuron-wireless.elf"
target/release/neuron-flash --guarded-recovery-install "$release/Wireless_neuron.hex" "$radio" "target/trial-candidate/$rescue/neuron-wireless.elf"
target/release/neuron-flash --guarded-recovery-return "$release/Wireless_neuron.hex" "$radio" "target/trial-candidate/$normal/neuron-wireless.elf"
target/release/half-recovery --check-left "$left"
target/release/half-recovery --restore-left "$left"
target/release/half-recovery --key-leds-left "$left" target/half/defy-wired-lab.bin
target/release/half-recovery --underglow-left "$left" target/half/defy-strip-lab.bin
target/release/half-recovery --bright-left "$left" target/half/defy-bright-lab.bin
target/release/half-recovery --check-right "$right"
target/release/half-recovery --restore-right "$right"
target/release/half-recovery --keys-right "$right" target/half/defy-keys-lab.bin
target/release/half-recovery --key-leds-right "$right" target/half/defy-wired-lab.bin
target/release/half-recovery --underglow-right "$right" target/half/defy-strip-lab.bin
target/release/half-recovery --bright-right "$right" target/half/defy-bright-lab.bin
target/release/half-recovery --previous-right "$right" target/half/defy-keys-verified.bin
```

The 21 December 2026 direct migration rehearsal covered 850 installs, 837 returns and 1,204 stock rollbacks per erase limit with two settings patterns. It checked stock recovery from all 5,782 states at each limit. Starting from the sixth HID build covered 687 returns and 5,482 states per limit. Both rehearsals produced the same ELF. All four direction previews rejected the swapped ELF.

### Restarting over HID

Identify the intended Defy configuration interface and save any wanted edits first. Use the following commands individually on recovery builds `ad66904f`, `c107bbbc`, `d5bae8ba`, `977d1eb7`, `4689216f` and `319d4fa5`. Each requires explicit confirmation. Neither writes flash.

```sh
cargo flash-neuron --restart-neuron --device "$hid" --confirm-restart
cargo flash-neuron --restart-halves --device "$hid" --confirm-restart
```

Restarting the Neuron detaches USB and resets the processor. Find the configuration interface again. Restarting the halves leaves HID running and pulses both reset lines low together for 10 ms if both read high. It discards old link state and releases held keys. Verify both hands with [link snapshots](#reading-the-snapshot) and typing. A software reset does not remove power.

### Right trial sequence

1. Back up settings and check both captures. If needed, follow the [physical trial sequence](#physical-trial-sequence) with the matching install or update direction and its digest. Verify settings. Keep the return archive, verified capture and settings outside the build tree.
2. Start the check preview with `--connect` added. In another terminal run `target/release/neuron-flash --right-recovery --device "$hid" --confirm-recovery` and tap the top left key. The receiver searches for a single matching recovery port for 15 seconds. The controller gives the receiver ten seconds to start a session after HID detaches. Without a session it restarts normally. The check reads all 221,184 bytes.
3. For a separately authorised keys install, append `--write-right` and the SHA256 of the selected [keys](defy-halves.md#keys-only), [key LED](defy-halves.md#wired-lab-build), [dim strip](defy-halves.md#underglow) or [stock brightness](defy-halves.md#stock-brightness) package to its preview. Open recovery again as above. The host and controller check the source and target before the first erase. Never disconnect during a transfer.
4. Wait for verified readback and HID to return. Compare settings, measure both links and test typing. Leave a working build installed for the next authorised iteration. Switch directly between the two pinned keys images as needed.
5. For a forced stock restore use the restore preview with `--write-right` and the full SHA256 of the right capture. Open recovery as above. Even identical stock is rewritten. Verify stock and settings and test both hands. Returning the Neuron to the sixth HID build is a separate operation.

### Left trial sequence

Use the same backup and verification steps with the left capture and the `--check-left`, `--key-leds-left`, `--underglow-left`, `--bright-left` and `--restore-left` previews. Open each session separately with `--left-recovery --device "$hid" --confirm-recovery`. Tap the top right key on the right half. Verify all 221,184 bytes with `--connect` first. An authorised write requires `--write-left` and the exact SHA256 of the intended file. A mismatched target fails before reset. The right scanner is reset along with the left but its flash is never addressed.

### Right half trial on 21 December 2026

The owner authorised a cabled trial with the left scanner on stock. This trial used the original temporary Neuron image (CRC32 `4aaf8ff1`). N2 confirmed the temporary Neuron image but USB did not appear after the first start. A USB reconnect brought up the recovery interface. After ten seconds without a session it returned to HID with all settings intact. A receiver search expired without seeing a reconnect. The next check read the entire stock right application and tail.

| Right operation | Readback across 221,184 bytes | Owner's typing test |
| --- | --- | --- |
| Forced restore over identical stock | Exact stock | Both hands typed |
| 14,848 byte keys image, SHA256 `c52ccca6…86a1` | Exact trial, erased padding and stock suffix | Right did not type |
| Forced restore after the failed typing test | Exact stock | Both hands typed again |

The [lights during the write](defy-halves.md#loader-lights) do not show whether the scanner started. No SPI counters were collected before restoring stock. The fault could be in startup, the first SPI exchange or later input handling. The next test needs [socket snapshots](#reading-the-snapshot) on stock and immediately after trial startup, plus a way to identify the startup stage if a socket is quiet. Keep deliberate interruption tests in simulation until independent recovery is available.

The normal Neuron returned via the left confirmation key. Both controller writes passed the N2, pointer, RF, source CRC and target checks. The five attached Configurator checks passed and all ten settings records matched the initial 7,852 bytes. The owner reported normal typing after reconnecting. The host saw USB device 78 after returning to the normal image and no further enumeration during the final check, so a separate power cycle was not independently verified. Neither the left scanner flash nor either scanner loader was written.

### Revised right trial

On 21 December 2026 the owner approved a second cabled trial. The Neuron started with CRC32 `049a36b5`. Before writing, both stock sockets reported the correct hands. The new right scanner drove GPIO 18 high before enabling the shared SPI clock. The earlier image failed that check in ARM replay. We did not measure the physical pin during the failed trial, so its cause remains unconfirmed.

The owner reported success on the wired typing test with SHA256 `7a21961d…7865`. Readback matched all 221,184 bytes after installation and again after returning the right scanner to stock. The left scanner flash and both loaders stayed untouched. Both attached Configurator reads passed and all settings snapshots matched the original 7,852 bytes.

The right socket connected and stayed active. Later snapshots counted 2,120 two byte transfers in 1,063 ms, with no increase in the 34 byte count. The left stock socket recorded 15 two byte transfers and one 66 byte transfer over a similar interval. The first right snapshot already included 28 single byte transfers and three other lengths. Neither count rose again. Neither side reported an expiry, overflow or rejected slot. These are controller observations. They do not measure battery life or key latency.

### On demand recovery on hardware

On 21 December 2026 the guarded update replaced Neuron CRC32 `049a36b5` with `ad66904f`. The N2 checks passed and the new application started directly in HID. With both halves cabled and battery switches off, `--restart-halves` brought back both stock links without detaching USB. Then `--restart-neuron` brought the Defy back on the same port as a new USB device. No cable reconnect was needed.

Two separate top left key confirmations opened right recovery. The first session verified the entire stock right span. The second installed the 15,104 byte [keys package](defy-halves.md#keys-only) with SHA256 `5154c01e…50f3` at right address `0x5B`. Only `0x5000..0x9000` was rewritten. Readback matched all 221,184 bytes including the preserved suffix. Both sessions returned to HID. The left scanner and both loaders remained untouched.

The right socket recorded 532 two byte transfers in 2,134 ms at idle, about 249 per second compared with 1,994 in the [previous trial](#revised-right-trial). The stock left socket still had much less traffic. The first right snapshot included 45 single byte transfers and five other lengths. Neither count increased through the second halves restart and typing check. Both hands stayed connected with no recorded expiry, overflow, rejected slot or invalid length. These counts do not establish power draw or latency.

After the second halves restart the owner confirmed typing on both hands, a right thumb layer change affecting a left key, normal output after release and the right lights staying off. The attached Configurator test passed. All 14 settings records matched the initial 7,852 bytes. That trial left the Neuron and right scanner installed until the [key LED trial](#key-led-trial).

### Key LED trial

On 21 December 2026 the unlit right scanner and stock left scanner registered all 70 physical presses and releases over several passes. The owner confirmed a single R after roughly 110 seconds idle. This does not establish deep sleep. `cargo flash-neuron --check-switches --device "$hid"` tracks released positions after a clear baseline for up to three minutes. Pass its missing mask with `--remaining` to check only outstanding positions. Use a blank editor during the check.

The guarded Neuron update from `ad66904f` to `c107bbbc` passed after 5,696 simulated states per erase limit. Right recovery installed the [key LED build](defy-halves.md#wired-lab-build). All 221,184 bytes verified, settings matched the original 7,852 bytes and the attached Configurator read passed. The owner confirmed both hands typed and colours changed with the layer.

The stock left link had already stopped delivering regular frames during the switch sweep. Restarting both halves did not immediately recover it. A Neuron restart brought both links back. After installing the right lighting build the stock left link expired seven times and the owner reported missed presses or red pulsing. No right expiry appeared. The cause is unknown.

### Both halves on our firmware

On 21 December 2026 the owner authorised the first left install. The Neuron upgrade from `c107bbbc` to `d5bae8ba` passed the loader, pointer, RF and application checks. The top right key opened left recovery twice. The first session matched the full left stock capture. The second installed the same 16,384 byte package as the right, SHA256 `611b7fd7…a467`. Readback verified all 221,184 bytes. Both sessions returned to HID and preserved the settings. The attached Configurator read passed.

The owner reported instant layer changes. Across 90 consecutive link snapshots, neither socket reported an expiry, overflow, rejected slot or invalid length. The cause of the earlier left interruptions remains open. Both sockets showed about 1,994 short transfers per second at idle. This is a link traffic count. Power, the exact time to visible light and long term stability remain unmeasured. Leave both halves cabled with battery switches off. Recovery needs a working Neuron, the opposite confirmation key and a reachable loader. A physical forced stock restore has only been tested on the right.

### Right underglow trial

On 21 December 2026 the owner reconnected USB with both key LED scanners installed. Both sockets returned, the attached Configurator read passed and the 7,852 byte settings record matched. The owner then confirmed the Neuron update from `d5bae8ba` to `977d1eb7` and the first right strip install. Readback matched all 221,184 bytes. Both sockets returned without expiry, rejection or overflow. The left scanner was unchanged.

Keep these earlier lab packages for the migration tests. Each filename is relative to `target/half`.

| File | SHA256 |
| --- | --- |
| `defy-keys-first.bin` | `5154c01effcf7dc4fe1c6c2b07b061d2d7e11747a8cdd3e4312d12fd933950f3` |
| `defy-wired-first.bin` | `611b7fd76470248aeda07b9f1d91e90251b98415a953f370418d450f64d8a467` |
| `defy-strip-first.bin` | `6e4c89ef7fbb1d8e6b3c82162f276cfb7ab1f44f196f420c10c40d5a12a3db8c` |

The owner saw layer colours on the right keys and no underglow, even with temporary green and white frames. Stock underglow had worked. The layer requested blue at full wired brightness. Both previews restored the exact original settings without saving. The right socket counted 19 unusual transfer lengths during startup. No more appeared during the previews. This count alone cannot establish a scanner timeout.

Two register tests reproduced rendering 53 pixels with an SPI header in progress and a header timeout shutting down the strip. Both pass with the [revised scanner](defy-halves.md#underglow). The channel limit remains 4. The controller checks the old revision as a migration source and accepts only the new lab package as the underglow target.

The subsequent Neuron update from `977d1eb7` to `4689216f` and direct right scanner update both passed. The revised image read back exactly over the entire 221,184 byte span. Both sockets returned, the attached Configurator test passed and settings matched. The right socket reported zero unusual transfer lengths after this startup. The owner saw blue underglow, normal typing and layer colours, then white, blue, off and green in a repeating preview. This confirms visible output without raising the channel limit. Current, physical timing and individual colour order across all 53 positions remain unmeasured.

### Both strips on hardware

The top right key confirmed the direct left upgrade from `611b7fd7…a467` to `72102095…0d71` on 21 December 2026. The Neuron read back the entire 221,184 byte span and returned to HID. The owner confirmed both edges lit up, both hands typed and holding the right thumb layer key switched both strips together. The test temporarily assigned green to layer 2 on both sides. Both returned to blue on release. All 7,852 settings bytes matched after removing the temporary edit. No save was sent. The attached Configurator read passed. After over 950,000 short transfers per socket, neither side reported unusual lengths, expiry, overflow, rejection or invalid transfers. The owner power cycled the pair and confirmed both hands typed and lit correctly. Both links returned, all 7,852 settings bytes matched and the attached Configurator read passed.

### Stock brightness on hardware

On 21 December 2026 the top left key confirmed the Neuron update from CRC32 `4689216f` to `319d4fa5`. The 105,424 byte application had SHA256 `606318c9dbb0bc071ca3146e7e1b36c9501cd91bb0267a62e5b3bbb6b24c260e`. Both stored brightness levels were already 255.

Both scanners went directly from `72102095…0d71` to the [stock brightness package](defy-halves.md#stock-brightness) `0c63d2c3…3f1c`. The top left key confirmed the right install first. The owner confirmed the brighter right lighting and both hands worked before the top right key confirmed the left install. Each readback matched all 221,184 bytes. Both links returned. A USB power cycle then brought back matching keys and strips, typing and layer changes on both sides. The attached Configurator read passed and all 7,852 settings bytes matched the original backup. After more than 2.38 million short transfers per socket, both links reported zero expiries, invalid lengths, overflows or rejections.

This was a cabled trial with both battery switches off. Keep both halves cabled and switches off. The trial did not measure the combined current or exercise wireless operation.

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
elf=target/thumbv7em-none-eabihf/release/dygma-defy-neuron-wireless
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

The private export check replays the original 35 settings or the full 43 settings captured over USB through emulated CDC, checks the complete command set for each format, omits pairing and sends Superkeys before the keymap. After a simulated USB bus reset the [volatile test](../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/trial.rs) checks readback and plays a two letter chord from the custom map across both simulated halves. Both press orders and both release orders passed with 16 exact keyboard reports. The separate RAM persistence test includes a cold start. The volatile build requires reloading settings after power loss. Live Bazecor remains untested. The first Rust trial failed to identify either physical half.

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

The two candidate layouts allow the same application ranges. Both end below the current application ceiling of `0x6B000`. Selecting a range is independent of identifying the installed binary. Using it on hardware still depends on the loader honouring the sized request, accepting the application start, and allowing recovery after an incomplete write. The hardware guard still requires independent layout evidence.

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

The release plan expects stock. An ELF plan expects the [Embassy descriptor differences](../firmware/dygma/defy/neuron-wireless/tests/usb/main.rs). The flasher reports a matching profile, a different recognised profile, timeout or unavailable port tracking. Even a match leaves the command exit status unsuccessful because the full start acknowledgement is missing. It cannot prove the exact firmware contents or keyboard operation. The flasher never automatically retries, opens the application serial port or sends a Focus query.
