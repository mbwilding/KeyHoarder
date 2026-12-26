# Defy handover, 26 December 2026

## Start here

The owner wants KeyHoarder on the Neuron and both halves, with the event driven scanner, wireless typing, docked Bluetooth, battery reporting, sleep and lighting intact. Read [the plan](../PLAN.md), [the stock evidence](defy-2.6.0.md) and [the power checks](defy-power.md#hardware-verification-before-an-rf-trial).

| Component | Last verified state |
| --- | --- |
| Wireless Neuron | KeyHoarder dock build `a1f14c33`, installed on 26 December over `2abcff4c`. Cable links and settings verified. Wireless and docked use last worked on `2abcff4c`. |
| Next Neuron | `6e2e86e3` adds the [halves update service](hosted-firmware.md#updating-a-keyhoarder-defy). Built and rehearsed, not installed. |
| Left half | KeyHoarder dock scanner `bca9ff39`, verified over all 221,184 bytes. Connects on cable. Battery and dock use last worked on `fedb4aa8`. |
| Right half | KeyHoarder dock scanner `bca9ff39`, verified over all 221,184 bytes. Connects on cable. Battery use last worked on `f7a1d229`. The radio coprocessors in both halves still run Dygma's firmware. |
| Settings | Two fresh 2,324 byte records matched the earlier backup. The owner uses Dvorak. Slot 1 belongs to the original desktop and slot 2 to Android. A different PC does not inherit the desktop pairing. |
| Pending trial | Neuron battery diagnostic `bb441766` passed offline rehearsal. Installed for one capture on 25 December and removed. See the [results](connection.md#battery-readings-by-switch-position). No update is armed. |

At the end of the session both halves were cabled and typing, with the left switch off and the right switch last known on. Earlier wireless typing tests used stock scanners. The earlier full and 1% readings matched the switch off state on both halves. The owner has one Defy, no instruments or spare, and wants to avoid opening it. Do not install the wired scanner as a shortcut. It would remove wireless operation. The [13 page recovery rehearsal](neuron-flash.md#dock-scanner-recovery) does not establish radio supply limits, SPI isolation, independent charger protection or independent processor recovery.

## Wireless fault on the right half

Observed on 25 December with Neuron `f947bfad`, the left half cabled and its switch off:

* With the right switch off and the cable in, the battery level and status read unknown. Switching it on gave 100% within the next few samples and typing continued. The level returned to unknown in most later samples.
* First unplug: the RF pipe had already dropped (two connections, two disconnects). The half went dark within a few seconds. The Neuron saw no new connection.
* After the cable returned the pipe connected a third time and stayed up. Second unplug: the owner saw red for about a second, then dark. The Neuron counted the pipe disconnect about four seconds after the cable expired.
* After the next return the pipe connected again, then dropped about eight seconds later while still cabled. Battery packets stopped at the same time.

The search light in [radio.rs](../firmware/dygma/defy/rp2040/src/radio.rs) starts 500 ms after the half goes offline and pulses until 6,500 ms. One pulse followed by darkness suggests the scanner ran on battery and then stopped. Power loss is not ruled out.

**Reproduced in host tests, not confirmed on hardware.** The [fault tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/faults.rs) run the scanner against a simulated radio and the Neuron. On `71073b93` sources:

* Without a cable, a single late battery reply, unlisted status or mode, unexpected reply or corrupt frame stopped the scanner. Of 24 injected messages across both hands only a repeated pipe notification on the left was harmless.
* On cable, a voltage reply later than the 200 ms limit counted as a radio fault. Each one restarted setup. With replies 500 to 700 ms late, all eight retries were gone within four to eight seconds and the pipe stayed down. Status was still reported each time but the level never was. The last cabled stretch in `wireless.log` has the same shape, with about one extra transfer a second for eight seconds, then a pipe disconnect and no more. The actual reply timing was not measured.
* Without a cable, a few unanswered requests left the radio parked until the gateway dropped the pipe.

Scanner `e73cd28d` changes this:

* Battery replies that are late or unlisted are ignored. The reading expires as unknown and the radio is left alone.
* No radio fault stops the scanner. It closes the pipe, waits 250 ms and repeats setup, up to eight times. Ten seconds of working radio, or a cable change, renews the retries.
* With the retries spent the half keeps scanning and recovers when the cable is connected or removed.
* Timed out and rejected requests without a cable use the same retries.

One reading fits the log without a power loss. The pipe outlived each unplug by about as long as eight retries take, then stayed down until the cable returned, which renews them. No RF data is read while cabled, so a fault on the first RF read would look the same. A power loss also fits. The log cannot tell them apart.

If the radio always answers voltage requests late, the level will stay unknown. The [run record](#run-record) adds a report of the last fault.

### Run record

**Removed on 26 December 2026 from scanner `bca9ff39`.** Scanners from `64b39802` to `fedb4aa8` still send it. Those images keep a record of the last run without a cable in watchdog scratch 0 and 1. The published loader only writes the watchdog tick register, and the stock boot ROM uses scratch 4 to 7. Both words survive a watchdog reset but not a power loss. LED, strip and SPI driver errors no longer stop the running scanner. It releases the bus, restarts the radio session and leaves the underglow off until a restart. Errors during radio startup still stop it.

After the cable link returns, the half sends the record as battery levels, one every 4.1 seconds for 65 seconds, with no status, then the real readings again. Log `--battery` during that time. Every second value has 50 added. Subtract it, then read 16 hex digits in order:

| Digits | Meaning |
| --- | --- |
| 1 to 2 | Always `5d`, shown as 5% then 63%. |
| 3 | Radio setup retries left, from 8. |
| 4 | First radio fault: 0 none, 1 to 6 the [protocol error](../crates/dygma-protocol/src/lib.rs) in order from truncated, 7 timed out, 8 rejected, 9 driver recovery, or any SPI fault on `64b39802`. From `4911a5c7`: 10 SPI stalled, 11 rejected status or request, 12 bad reply body, 13 rejected write or confirmation, 14 rejected read. |
| 5 | Scanner restarts since power on. |
| 6 | Last driver error, numbered as above. 0 for none. |
| 7 | Progress bits: 1 pipe up, 2 read sent, 4 connection reply accepted by the radio, 8 session online. |
| 8 | Pipe state, plus 8 while online: 0 down, 1 up, 2 awaiting release, 3 timed out, 4 rejected, 5 releasing, 6 needs startup, 7 restarted. |
| 9 to 12 | Radio frame at the first fault, or the status if rejected. For 10, bytes expected then received. For 11 to 14, the first two bytes from the radio. |
| 13 to 16 | Time without a cable in units of 256 ms. |

A power loss clears everything, so digits 3 to 16 then describe only the moments between the restart and the cable link. A time close to the length of the test means the scanner kept running. A restart count above zero with a long time means it crashed.

Once a half has been docked, the next cable link sends this record instead. It lives in RAM, so any restart or power loss clears it.

| Digits | Meaning |
| --- | --- |
| 1 to 2 | Always `5e`, shown as 5% then 64%. |
| 3 | Docked sessions since power on. |
| 4 | First fault while docked, numbered as above. 7 covers timed out and rejected. |
| 5 | Faults contained while docked. |
| 6 | Sessions that ended. |
| 8 | Last state: 1 joined, 2 radio open, 4 remote pipe up, 8 remote half online. |
| 9 to 12 | Radio command, refused status or SPI detail at the first fault. |
| 13 to 16 | Length of the last session in units of 256 ms. |

A record starting `5d` after docking means the half never joined the dock.

### Dock fault

On 26 December, the first dock attempt with `4911a5c7` on both halves stayed dark. Restarting the left half on battery with the Neuron docked showed red underglow for a moment, then dark. Undocking cleared the run record, so the cause on hardware is not confirmed. Back on USB both halves linked at once.

The [docked tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/docked.rs) run a scanner against the dock relay with a responsive simulated radio. Each of these ended the session on the installed sources:

* A late battery reply. The same tolerance added for wireless on 25 December was missing in the dock.
* One unexpected or corrupt radio message.
* A Neuron that is busy for a few milliseconds. Three missed replies in a row ended the session. Stock polls again for up to 400 ms.

The half then answered as a normal cabled half, which the docked Neuron rejects. A message for a remote half that had left could also hold up everything for the local half. That one comes from reading the code and has no test of its own.

Scanner `f7a1d229` keeps the local half docked through all of these. It reopens the remote radio after 250 ms and leaves the dock after 400 ms without a reply, so returning to RF takes that much longer.

With `f7a1d229` on both halves the owner docked, chose slot 2 and typed on the phone. The lights went out after connecting. See below.

### Dark lights after connecting

A Neuron that is briefly busy could arm a message after the half stopped waiting. The next poll discarded it. Solid blue and green carry their own colors, but layer colors need every earlier palette and key map message, so one loss left them black or incomplete for the whole session. The same loss of the first handshake kept a half from docking. [A test](../firmware/dygma/defy/rp2040/src/board/tests/usb/docked.rs) lost a key map this way. Which message was lost on hardware is not known.

Neuron `0181bdfc` sends an unread message again. It drops one meant for a half that has left. With it installed the owner saw blue, green and then the correct colors on the left half.

### Dead right half while docked

In the same session the right half stayed dark and typed nothing. The left record was `5e27f101`, then `0079` after a gap in the log: two docked sessions, the last 31 seconds long and still joined, with the radio not open and at least 15 faults. The first was a refused or expired setup request. The right record was `5d8000f9`, then `0137`, a healthy RF session after the dock.

While docked the remote half reaches the Neuron through the local radio. The scanner stopped the old radio role with command `0012`. The stock radio [only accepts that while the role runs](defy-power.md#returning-to-an-enabled-radio) and answers `0102` otherwise. Every retry sent it again, so one failed setup could never recover. A simulated radio stuck in its old role reproduced this. What stopped the first setup on hardware is not known.

Stock sends command `0003` on docking, which restarts the radio. Scanner `a6fcbade` now does the same for docking and for recovery while docked. It waits up to 1.5 seconds for the restart notice, then sets the radio up without it. Digits 9 to 12 of the docked record now hold the refused status.

The owner then docked again and both halves worked.

### Slow right half while docked

The right half took a while to connect in that test. The left record read `5e17f00f 01070155`: one docked session, still joined after about 87 seconds with the right half online, and at least 15 faults. The first was a request refused with status `0107`. The meaning of that status is not traced.

Every such fault restarts the local radio, which costs the 250 ms pause plus the restart, about 300 ms in the simulation. Repeated restarts would explain the delay, but the log cannot show when the faults happened. The scanner may be able to retry the refused request without a restart. The right record `5d800071 00000000` covers only the moment after a restart, so it says nothing about the dock.

### Refused writes to the other half

On 26 December the owner docked on Neuron `ba1899e0`, saw the slot menu on the left half and typed on both halves. The right half again connected late and may have shown the wrong lights. The left record again had `0107` as its first fault.

The stock radio application returns `0107` at file offset `22dc2` for writes to the other half when that link is down or its send queue lacks space. It returns before queuing any bytes. The stock scanner handles this code separately at `136ec`. While its retry count is nonzero it arms a timer with 20 and keeps the bytes. Otherwise it drops them. It does not restart the radio there. Ours treated the code as a fault and restarted the radio, which closes the link to the right half.

Scanner `fedb4aa8` keeps the refused bytes and sends them again after 20 ms, up to ten times. Reads from the right half continue meanwhile. After that it releases the right half's keys and joins it again on the open pipe. In a [three second refusal](../firmware/dygma/defy/rp2040/src/board/tests/usb/docked.rs) the previous code got five writes out. The new code sent more than 50 with no restart beyond the one on docking. The link to the late connection and wrong lights on hardware is inferred. It was installed on the left half at 12:35 AWST.

The owner docked it at 19:01 AWST and reported that everything worked and the right half connected fast. The left record read `5e10000f 00000145`: one docked session of about 83 seconds, no faults and the right half online. Both halves then read 100% and charging, so the jumping levels before that were only the record. The previous scanner recorded at least 15 faults. The same code on an undocked half still ends the session.

The sealed package is 52,736 bytes in 13 pages. The dock only measurement build grew to eight pages, so its limit rose from seven. That build is never installed.

### Slot menu while docked

Until `0181bdfc` a docked Neuron showed solid blue for choosing and solid green for connecting. That was added while both halves ran stock. Neuron `ba1899e0` sends the slot display from the cabled menu instead. Saved slots are white and empty slots blue, with red below a saved slot. The chosen slot pulses and the edge chases while it connects. Reopening the menu shows the connected slot in green. The colors and layout follow Dygma's `LedModeSerializable_BluetoothPairing`. The change is on the Neuron only and sends no extra host or brightness commands.

The owner could not delete slot 1 to pair a PC. On `ba1899e0` that is expected in the dock. It ignores removal and new pairings there, yet still shows the red delete keys. On USB with both halves cabled, holding the key below a slot for three seconds clears it.

Neuron `99d656ef` allows both in the dock. Installed on 26 December with settings unchanged. The owner deleted a slot and paired the PC in the dock, but the connection dropped about five seconds later. The keys match the cabled menu.

* Hold the red key below a slot for three seconds to delete it. Deleting from the menu of a connected session ends that session first. The Neuron then reconnects the previous host, or shows the menu again if that host was the one deleted.
* Press a blue slot to pair. Code entry needs both halves connected. The new host types straight away. About two seconds after the Neuron sees it subscribe to input, the Neuron disconnects, stops S140, saves the pairing and reconnects that slot. Expect one short dropout.
* Undocking, or the host leaving, before that save loses the pairing. The host then needs to forget the keyboard and pair again.

The PC log shows a pairing at 19:35:08 AWST, the keyboard ready at 19:35:20 and a fresh pairing at 19:36:04. A PC that still held the key would have reconnected instead, so the planned reconnect probably failed. Why is not known. The saved slot has not been checked since.

Neuron `3a2a8b39` saves the pairing through S140 while the host stays connected, so nothing disconnects. It uses the same flash calls as saving settings over Bluetooth, which worked on hardware on 24 December. A failed write is tried three times. If the host leaves before the save, the bond is written after S140 stops. The delete hold is now one second in both menus, as the owner asked. Stock uses three (`HMI_CHANNEL_ERASE_KEY_HOLD_TIMEOUT_MS`). Installed on 26 December with settings unchanged. On the next build, `2abcff4c`, a slot paired outside the dock reconnected in the dock without a new code. Pairing in the dock is not yet tried. The simulated S140 case types, saves, types again and then reconnects from the saved pages. It does not model how long an erase stalls the processor. The application is 178,856 bytes with 1,368 spare. It also lights the [green status LED](startup.md#clock-power-and-pin-configuration).

The dock supplies USB power, so the existing power checks for bond writes still apply. A simulated S140 case covers docked pairing, the save and the reconnect. The deletion hold and menu return have host tests only. The dock build no longer contains the temporary `--test-pair` trial, which the slot menu replaced. That took the application from 64 bytes over its limit to 177,864 bytes, with 2,360 spare.

The owner had already removed the keyboard from the PC and said slot 1 then looked connected. The PC has no Defy pairing and logged no Bluetooth keyboard during the test. In the code a saved slot only counts as connected after the host encrypts with the stored key. Until then it advertises to that host alone for up to 61 seconds while the slot pulses and the edge chases. A host that forgot the keyboard never answers. The lights the owner saw were probably that wait. This is inferred from the source and not reproduced.

### SPI faults found from the record

Two host tests reproduce an SPI fault without a cable. The [tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/contained.rs) failed on `64b39802` sources.

* The radio answers `ff ff` while it is still preparing for the next transfer. The scanner treated that as a fault and restarted setup. With a simulated 30 µs preparation time no key ever arrived, as on hardware. The [stock scanner](stock-half.md#transactions) polls again, and the Neuron link already tolerates it.
* The driver checked its 120 µs deadline before looking at the finished transfer. A key scan during a transfer could fail it.

Scanner `4911a5c7` asks again after 131 µs, up to 100 times, and only times out when the bus stops moving. It also returns to a status check on `81`, as stock does. With it installed the right half typed wirelessly. Both fixes went in together, so which one mattered on hardware is not known.

Next steps:

1. Done on 25 December. Recovery Neuron `fb845926`, right half to stock, scanner `e73cd28d`, then Neuron `f947bfad`. USB needed a reconnect after both Neuron writes.
2. Done. On cable the pipe stayed up and the level read 100%. Unplugged, the half went red then dark. The pipe lasted about six seconds and did not reconnect until the cable returned.
3. Done. Started on battery alone, the half flashed red once then went dark. The RF pipe connected without the cable and dropped within about four seconds. The scanner and radio do start on battery. The Neuron never completed a wireless session in either test, even with the pipe up.
4. Done on 25 December with `64b39802`. The owner unplugged for 27 seconds, saw red then dark and typed nothing. The record read `5d090076 0000006a`: 27 seconds without a cable, no restart, no driver error, no retries left and an SPI fault first. **The half kept power and kept running. Its radio session failed.**
5. Done on 26 December. Installed `4911a5c7` with approval. Unplugged at 00:28:08 AWST, the right half joined over RF at once and the owner confirmed typing. It read 100% on battery with no further disconnect in the first 30 seconds.
6. Done on 26 December. The owner confirmed layer and Shift holds, the first key after two idle minutes and a switch off and on. The RF link held for three and a half minutes until the switch went off and returned about two seconds later on battery alone.
7. Done on 26 December. Installed `4911a5c7` on the left half directly from stock with approval. All 221,184 bytes verified. With both halves unplugged the owner confirmed typing. Both moved to RF at 100% on battery. The underglow was dark because the saved wireless underglow brightness is 0. Wired is 255.
8. Done on 26 December. The owner raised the wireless underglow to a very low level in the Configurator and confirmed it works.
9. Done on 26 December. Scanner `f7a1d229` went on both halves and the left half worked docked. The right did not, so the left half now runs `a6fcbade`. Both halves then worked docked. Next, make the [right half connect faster](#slow-right-half-while-docked) and install that scanner on the left half. Only the left half has a dock, so the right can stay on `f7a1d229`. The archive is `~/Documents/Dygma/defy-2026-12-26-reset-U1VYbA`.
10. Test a longer session and battery life.

The private archive `~/Documents/Dygma/defy-2026-12-26-right5-7LPtYU` holds the images, tools and fresh backups for `4911a5c7`. `defy-2026-12-25-right4-mYxDme` beside it holds those for `64b39802` and the recorded run in `wireless.log`. Use `run.sh temp`, `write-right-stock`, `write-right-dock` and `normal` in that order. `watch.sh 120` logs the links and battery without writing.

The private archive `~/Documents/Dygma/defy-2026-12-25-right3-CWtEYZ` holds the images and tools for `e73cd28d`. Save a fresh backup there as `before1.record` first, because `run.sh normal` compares against it. To return the right half to stock, use `run.sh temp`, `write-right-stock` and `normal` in that order.

The earlier private archive `~/Documents/Dygma/defy-2026-12-25-right2-6C1QXC` holds the images, tools, settings backups, `session.log` and `wireless.log`. `run.sh temp`, `run.sh write-right-stock` and `run.sh normal` return the right half to stock. Copy all of `~/Documents/Dygma` and the ignored `official/` folder to the next PC. Git carries neither.

## Recreate the return image on another PC

The battery diagnostic below was [removed](connection.md#removed-diagnostics). Use revision `11c9677` or earlier for those steps.

Use Linux, [the device rules](linux.md) and the repository's Nix shell. The original machine has a private archive under `~/Documents/Dygma/defy-battery-trace-f8iASM/` containing the before and repeat records, return and candidate ELFs, tool and previews. Keep backups and pairings private. Rebuild the tool locally. Neither the archive nor the ignored vendor inputs travel with Git.

Restore the following inputs under `official/` from the original machine or the pinned sources. Preserve the paths. The [harness](harness.md) also needs cached Cargo dependencies, QEMU and uv.

* `Firmware-release/Defy/Wireless Neuron/2.6.0/` needs `Wireless_neuron.hex` and `keyscanner.bin`. Both matched Dygmalab/Firmware-release revision `5c1481774b8b17c68daf6d7106c6aa80e4e7adca`.
* Follow [the historical loader instructions](n2-bootloader.md#repeat-offline) for `boot-audit/firmware-history.git` and `boot-audit/releases/Bootloader_v0.0.11_s140.hex`.
* Under `NeuronWireless_defy/libraries/`, restore `rf_host_device/rf_host_device/bin/rf_host_device.hex` from Dygmalab/rf_host_device revision `0bb8442bc0157f13146812d4928bf81e0bfbaa77` and `SDK/nRF5_SDK_17.1.0_ddde560/components/softdevice/s140/hex/s140_nrf52_7.2.0_softdevice.hex`. The SDK file is separate from the libraries checkout. [The trial code](../tools/xtask/src/trial.rs) pins its digest.

Run inside `nix develop` from the repository root. These commands do not access the keyboard. The digest covers the application bytes, not the ELF container.

```bash
set -e
unset XTASK_JOB
cargo fetch --locked
cargo xtask trial --dock-config-check
base=target/scratch/dock-config-check
digest=4b590b52c426616a6a9af9377e5ca56faeadee14bcf9b4b9ddf3a307798b9251
echo "$digest  $base/bounded.bin" | sha256sum -c -
prior=target/trial-candidate/$digest/neuron-wireless.elf
mkdir -p "$(dirname "$prior")"
if [ ! -e "$prior" ]; then cp "$base/candidate.elf" "$prior"; fi
cargo xtask trial --dock-battery-check
release='official/Firmware-release/Defy/Wireless Neuron/2.6.0/Wireless_neuron.hex'
radio=official/NeuronWireless_defy/libraries/rf_host_device/rf_host_device/bin/rf_host_device.hex
cargo flash-neuron --guarded-battery-trace "$release" "$radio" target/scratch/dock-battery-check/candidate.elf
cargo flash-neuron --guarded-battery-return "$release" "$radio" "$prior"
```

If a digest differs, investigate the revision, inputs and toolchain before proceeding. Both previews should end at `0x5a000`. A clean export on the original PC with local vendor fixtures reproduced the return digest and passed 52 Bluetooth simulations. The diagnostic rehearsal passed 8,210 recovery states per erase limit.

## Next hardware session

The battery capture below is complete. Reuse the steps for another trial. The top left key is mapped to Bluetooth and restarts the Neuron into its menu when both halves are cabled. Press it only while the installer is waiting.

1. Confirm the owner is present for the temporary Neuron update and return. No hardware confirmation carries across sessions. Use short chat prompts with a Done button. The owner asked to skip repeated wired and RF typing checks.
2. Rediscover the configuration node with `cargo flash-neuron --identify`. Check both links, take two fresh private backups and compare them. Use the current record if the owner has edited the layout. Keep both halves cabled with switches off for updates, apps closed and the Neuron recovery button accessible.
3. Use the [guarded Neuron procedure](neuron-flash.md) with the battery diagnostic and a fresh top left confirmation. Verify restart and settings. Leave both scanners alone.
4. Follow [battery packet diagnostics](connection.md#defy-battery-packet-diagnostics). Capture the cabled baseline, then the switch on change and the cable removal separately for one half. Keep the Neuron on computer USB. Compare command 40 percentage and optional millivolts with raw command 41 and filtered status. Check counters to distinguish fresh readings from cached values. Do not infer charge from the 1% value alone.
5. Restore the original Neuron with the matching return path and verify settings. Record the evidence before changing the scanner or filter. The separate wireless scanner installation remains pending the hardware checks above.
