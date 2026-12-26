# Stock wireless mode selection

The [Rust selector](../crates/dygma-connection/src/lib.rs) models one call to [CommunicationsN2](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/CommunicationsN2.cpp#L325-L614) at a time. It only emits decisions. The ordinary firmware excludes this replay. The [main loop](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/mainDefy.cpp#L430-L441) calls Communications after Kaleidoscope. The older [KeyboardManager call](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.cpp#L510-L515) is commented out. Its three second window does not describe this release.

## Startup and persistence

* The selector reads [force BLE](history/focus-storage.md#ble-metadata-at-startup) once. When set it requests BLE before testing USB. BLE startup detaches USB, starts advertising and reconciles peer references. It then clears the stored flag and requests a commit. The cached flag remains true. This suppresses servicing some pending lighting requests until restart.
* Stock samples USB readiness or BLE initialisation every 250 ms using unsigned elapsed time. It can report an available host while BLE is advertising. On a newly available USB host with neither wireless backend running it requests RF and enables both pipes. A host status request can trigger another notification.
* On wireless boards without a host, the timeout comparison is strictly above 500 ms of uptime. The local timer is zeroed on each call at `0x4BAC8`. The earlier timer assignment never reaches the test at `0x4BC46`. Automatic BLE requires exactly one asserted side input and neither battery status equal to 1 or 2. Connector inputs are GPIO observations. A simulated SPI connection alone cannot establish their level.
* With an active BLE connection or advertising and both side inputs low, the selector requests reset. A pending host notification can override that transition. A pairing press observed during the host check instead selects idle. A press during the separate pairing check selects reset.

## Cable change stall

The selector records a denial when both connector levels match or either battery status is 1 or 2. A later check with exactly one connector and no blocking battery status can stay in the connector check indefinitely. At `0x4BC98..0x4BCA0` the previously set flag causes an immediate return without changing the phase. USB readiness and pending host requests go unexamined. The rest of the main loop can still run.

The [host test](../crates/dygma-connection/src/tests.rs) repeats 64 calls with USB available and a pending request. Returning to equal inputs advances to the pairing check. The QEMU matrix hit this delay in 448 scenarios. All left the connector check on the next equal input sample. After two more calls they reached host notification or a simulated reset depending on the pairing key. This is evidence from synthetic inputs. Reproducing the symptom on an actual cable change remains unverified.

## Release comparison

Run `direnv exec . cargo xtask connection` from the repository root with the cached release. The script checks the original HEX hash and runs [the guest](../qemu/connection-guest/src/main.rs) on QEMU MPS2. It loads the application at its linked address, then redirects peripheral queries, time, logging, guard routines, transport initialisation, storage, packet delivery and reset in guest RAM. The selector at `0x4BAA0` and host packet construction at `0x4BA44` execute directly from the release. All guest addresses depend on this exact build. Never load the guest on hardware.

Two runs matched across 4,096 scenarios with 30 turns each. Checks include the phase, timer wrap, cached flags, pending requests, RF and BLE requests, stored force flag, lighting refresh count and reset requests. All 10,432 host packets matched command 52, zero initial device, length four, payload and padding before routing. Payload bytes are host availability, BLE initialisation, both connectors asserted and zero. The current wired implementation always uses zero for BLE and derives connector state from wired peers.

The comparison uses stable samples within each call. Timers are scripted. Reset returns to allow inspection of the next state. There is no radio execution, durable settings write, physical USB activity or timing measurement.

## Rust wireless support

**The installed controller still requires cables.** The regular build leaves the RF host idle. The `rf-replay` build compiles [Neuron callbacks](../firmware/dygma/defy/neuron-wireless/src/rf_host.rs) but does not enable the transmitter at startup.

The separate [RF typing trial](neuron-flash.md#offline-rf-typing-trial) replaces the short RF listener with a ten second USB keyboard session. The Neuron services the radio and both cable links, loads saved settings and omits the configuration interface until restart. The temporary build excludes Bluetooth. Its receive and transmit queues each hold 32 packets per half. The stock replay keeps 127. The trial requests shutdown at ten seconds and sets an independent RTC2 reset for fifteen seconds. The result records a count of matrix reports for each half, including empty reports. Only observing the USB output can confirm that a tap typed once.

On the [stock Defy](https://dygma.com/pages/defy-set-up), the Neuron connects to the computer for RF or docks in the back of the left half for Bluetooth. The [Bazecor Wireless tab](https://github.com/Dygmalab/Bazecor/blob/v1.13.0/src/renderer/modules/KeysTabs/WirelessTab.tsx) offers Battery Level and Bluetooth Pairing. When cabled, the [stock shortcut](https://support.dygma.com/hc/en-us/articles/22674044372381-How-to-switch-between-wired-RF-and-Bluetooth) first tries the last host or starts pairing. A second press opens the five device selector. The top left key in that menu returns to USB. The Configurator can save both assignments. The regular firmware does not yet act on either code. Battery telemetry and Live View use separate configuration events.

The [wireless model](../crates/dygma-connection/src/lib.rs) uses `Selector::step_with_events` and keeps `step` for stock comparisons. After the initial timeout and a denied dock check, a valid connector and power reading triggers another check without waiting for the next 250 ms sample. In [36 simulated transitions](../crates/dygma-connection/src/tests.rs), the dock became valid at 502 ms and the selector requested Bluetooth at 503 ms. This measures the decision only. It rechecks power, connectors and radio state before requesting Bluetooth. USB readiness takes precedence during automatic startup. Losing USB before RF starts cancels that request. Once RF is running, the selector requires a stable single connector, suitable battery status and confirmed loss of USB power for 500 ms before requesting one reset. This is a debounce choice for our firmware. Changing sides or restoring power restarts the wait. Suspending the host with power present does not qualify. A forced Bluetooth request also goes through reset when RF is active. No physical radio transition has been tested.

The installer and [gateway library](../crates/dygma-rf-gateway/src/lib.rs) share the table verifier below. It checks the RADIO, TIMER3 and SWI5 interrupt vectors and the branch instructions at `0x28778`, `0x2877c` and `0x28780`. Binding accepts direct VTOR `0x27000` or VTOR zero with the historical forwarding words `0x1000` and `0x27000`. The [QEMU guest](../qemu/connection-guest/src/main.rs) checked both paths and rejected three incorrect routes. Binding requires a trusted RF image. Checking the tables alone cannot authenticate executable code. The [host adapter](../crates/dygma-rf-gateway/src/host.rs) assumes that the board already holds the external HF clock for USB and keeps it until reset. Neither vendor clock callback can stop it. The board must reserve the radio peripherals before initialisation and keep them across errors. Startup checks the host result and all three channel allocations before setting the address, applying power and opening the two pipes. On failure, stop and reset before using the radio again.

The [stream adapter](../crates/dygma-rf-gateway/src/radio.rs) reads each side through the published receive and load functions. [Pipe::service](../crates/usb-composite/src/rf.rs) retains a partial frame, clears it on disconnect and retries a rejected write without repeating an accepted input. Disconnects are latched so a reconnect between turns still clears stale state. The board polls the gateway once and services each side independently.

Run `cargo xtask connection` to exercise the vendor table in QEMU. The guest binds before replacing the directory for the stock comparison. Radio startup uses simulated peripherals. The vendor byte queues handled 2,320 frames at every ring offset across both sides, each read in two parts, and 4,640 rejected sends before successful retries. Run `cargo test -p dygma-neuron-wireless --test usb radio_retries` for the press and release test. The plain RF replay with stack tracing left 26,988 bytes spare in the guest. Check timing, interrupt routing and memory again on the integrated target before enabling RF.

[Bluetooth HID](../crates/hid-reports/src/bluetooth.rs) shares the report map with USB. Each encrypted connection needs its own session and subscriptions. Report mode sends the payload without the report ID. A full keyboard report needs room for 29 bytes. If the transport cannot send it, keep the report pending until the payload limit permits it. Boot mode uses six key slots with rollover and three mouse bytes. Tests cover usages 4 through 221, subscriptions, suspend, LED writes and rejected sends. Only the [Neuron radio trial](neuron-flash.md#neuron-radio-trial) starts the Bluetooth stack. Pairing remains disabled. Do not allocate bond storage over either settings slot.

The Neuron's `ble-replay` feature exposes an [output queue adapter](../crates/usb-composite/src/bluetooth.rs). Create one `Connection` per encrypted host. Its `run` loop gives link events priority over pending reports. The receiving future must be safe to cancel and return `None` on disconnect or loss of encryption. A busy sender waits for transmit credit. A short payload waits for sufficient space or a protocol change. Suspend, protocol changes and keyboard resubscription discard stale work and request a fresh scan.

The [HID service](../crates/usb-composite/src/bluetooth/gatt.rs) maps the shared report descriptor, four report inputs, two boot inputs, both LED outputs, information, protocol mode and control point to stack assigned handles. The reference is Nordic SDK 17.1.0 `ble_srv_common.h` and `ble_hids.c` in the vendor checkout. Require encryption for every attribute and subscription. Pass completed writes from that link only. Use `payload_limit` with the negotiated ATT MTU, including at startup. A 23 byte MTU leaves 20 payload bytes. A 32 byte MTU carries the full keyboard report.

The ten adapter and service tests cover retries, disconnection with pending work, isolation between hosts, invalid handles and writes, LED output, mouse, system reports and a held key across suspension and a switch to boot protocol. These use simulated handles and notification sinks. The separate Neuron trial registers this service and requests nonconnectable advertising. The trial never opens the bond store.

### S140 events

The [Neuron stack comparison](neuron-flash.md#s140-comparison) matched S140 7.2.0. The [board adapter](../firmware/dygma/defy/neuron-wireless/src/ble_host.rs) reads one complete `sd_ble_evt_get` result at a time. The event identifiers, field offsets and security mode byte were checked against SDK 17.1.0 `components/softdevice/s140/headers/ble.h` compiled with Clang for Cortex M4. The tests use synthetic events. The [saved device trial](#bluetooth-peer-storage) requires stack confirmation of encryption for the chosen peer.

Create a link for the selected peer and pass in the configured server MTU. The vendor `src/sdk_config.h` uses 247. An MTU request can precede encryption. The adapter calls the reply function before accepting the negotiated limit. Bind the report queue only after a security update confirms encryption. The session ignores unrelated handles, translates completed writes and notification credits, and closes on lost encryption, disconnect, malformed packets or ATT timeout. No firmware on the keyboard currently calls these functions.

The four board tests cover 225 server MTUs with both event orders, all 256 security mode bytes, truncated events, unrelated connections and delivery blocked when encryption drops. The [startup checks](#s140-startup) and [peer storage](#bluetooth-peer-storage) run offline. The next steps are the live stack interface, service registration and advertising. The half coprocessors still need the [hardware checks](defy-power.md#pins-and-remaining-checks).

```sh
cargo test --locked -p dygma-neuron-wireless --features ble-replay --lib ble_host
cargo test --locked -p usb-composite --features ble-replay,hid-tracking,host-model bluetooth
cargo test --locked -p dygma-neuron-wireless --features rf-replay,ble-replay,half-recovery --test usb
```

### S140 startup

The [board contract](../firmware/dygma/defy/neuron-wireless/src/ble_host/startup.rs) uses S140 7.2.0 in Nordic SDK 17.1.0. We compiled the vendor headers and Defy `sdk_config.h` for Cortex M4 with Clang. The startup sequence follows `nrf_sdh.c` and `nrf_sdh_ble.c`. The trial explicitly requests one advertising set alongside the peripheral role. It supplies the RC clock parameters `[0, 16, 2, 1]`, the SWI2 event line and six aligned 12 byte configurations for one peripheral link with tag 1, event length 6, ATT MTU 247, no vendor UUIDs, a 2,400 byte attribute table and Service Changed disabled. Any error stops the sequence. Reset before reusing the hardware.

* The [resource tokens](../firmware/dygma/defy/neuron-wireless/src/ble_host/startup/board.rs) prevent the Rust RF and Bluetooth paths taking the same radio, EGU5 or reserved PPI channels. The check reads NVIC enable, pending and priority registers, PPI channel enables and group masks. It reserves SDK interrupt mask `0x4200F903`, SWI2, priorities 0, 1 and 4, channels 17 through 31 and groups 4 and 5.
* The wired startup owns CLOCK_POWER. S140 needs that line. RTC1 and the two SPI interrupts at priority 6 pass. Use a separate startup path with compatible critical sections and SoftDevice flash events before enabling the stack. Do not call the wired NVMC writer while it is active.
* The backend must configure and enable Bluetooth below `0x20005978` so that RF host RAM up to `0x20009400` remains untouched. The real stack must report its actual RAM requirement. Simulated calls exercise the failure paths and memory limits. No supervisor calls have run on the live keyboard.

### Neuron radio tests

[Dygma's connection guide](https://support.dygma.com/hc/en-us/articles/22674044372381-How-to-switch-between-wired-RF-and-Bluetooth) describes three useful test configurations. Low latency RF leaves the Neuron on the computer's USB port. Standalone Bluetooth puts it in the left dock. Stock also supports Bluetooth to a second host while both halves are cabled. That last configuration lets us test Bluetooth keyboard reports separately from scanner radio traffic.

The [trial entry point](../firmware/dygma/defy/neuron-wireless/src/radio_trial.rs) runs one radio per requested restart, before USB power detection. The temporary and saved device tests also start the wired SPI drivers. A six word [message](../crates/dygma-device/src/defy/trial.rs) in retained RAM carries either a command or a result. Firmware consumes it before touching a radio. Normal startup has no radio command. A second reset returns to wired mode. The RF and S140 checksums, forwarding words and vector table must match. These checks identify the expected software layout. They cannot authenticate an image.

* RF uses the existing gateway at zero dBm, reserves three PPI channels and opens both pipes. For two seconds it samples the hardware RADIO state after each service turn. It reads a pipe only after its connection callback and discards all received bytes. A pass requires observing RX or TX and stopping the gateway. The detail word holds the state mask in the high 16 bits and the number of turns in the low 16 bits. Bits 3 and 11 correspond to RX and TX. Neither proves a wireless link to either half.
* [Bluetooth](../firmware/dygma/defy/neuron-wireless/src/radio_trial/s140.rs) disables the wired RTC1 interrupt. The stack uses the documented S140 7.2.0 supervisor calls. Access to the 12 characteristics and five report references requires encryption. S140 requires open reads on the six notification configuration descriptors. Changing a subscription requires encryption. The advertising packet carries the name `Defy Test` and the BR/EDR unsupported flag. It is nonconnectable and nonscannable, at a nominal 100 ms interval for 10 seconds. SWI2 wakes the event loop. A pass requires the timeout event for the correct advertising handle and a successful stack stop. The detail word is the RAM base returned by the stack.
* [Pairing](../firmware/dygma/defy/neuron-wireless/src/radio_trial/s140/peer.rs) advertises `Dygma Defy` for up to 60 seconds. It loads the saved layout before S140 takes NVMC. Both wired scanners use their usual interrupt driven bridge. While S140 is active, critical sections mask application priorities 5 to 7, leaving the stack interrupts available. The temporary trial uses one connection and never saves a bond. The separate saved device trial begins with a physical slot choice.
* RTC2 requests a reset after 15 seconds for RF or advertising, 290 seconds for temporary pairing and 320 seconds for the device menu and typing if the test stalls. During pairing the reset handler runs at priority 2 above the application mask. Timeout reports distinguish startup, session key generation, advertising, authentication and typing. Pairing panics and processor faults also request a reset. This still depends on a running clock, interrupt delivery and a usable stack. A power cycle can lose the report. Only the device menu can change the Bluetooth pages. All four tests leave the layout and scanners untouched.

The [Cortex M4 guest](../firmware/dygma/defy/neuron-wireless/src/bin/radio-guest.rs) checks the SVC numbers, register arguments and memory contents against SDK 17.1.0. The first seven simulated cases cover a successful run, an already active stack, insufficient memory, failed characteristic or advertisement registration, the wrong handle and a truncated event. Eight [pairing cases](../firmware/dygma/defy/neuron-wireless/src/bin/radio_guest/pairing.rs) drive the S140 interface and both simulated SPI ports. The five successful cases enter a code across both halves, subscribe to keyboard reports and verify a neutral report, a press and a release. One forces both links down and reconnects before entry. Another restarts the right scanner while the first left digit is held. The fourth waits for the right scanner before advertising. The fifth holds the two top corners together and checks that typing ends only after both are released. The remaining three refuse legacy pairing, failed authentication and an encryption downgrade. Three additional cases check that a failure to set constant latency, request the crystal or check its state stops the trial before advertising. Thirteen more cases cover [saved devices](#bluetooth-peer-storage). The historical route replay checks SWI2 and RTC2 with the stack disabled. The RC startup replay seeds a result before entering N2, checks it through handoff and checks consumption before USB setup. These tests cannot establish RF reception, real stack memory use or over the air advertising. Follow the [hardware procedure](neuron-flash.md#neuron-radio-trial) next.

On 22 December the first real test returned RF error 1 on the left pipe before either half had connected wirelessly. The [gateway replay](../qemu/connection-guest/src/gateway.rs) reproduces error 1 with an offline lookup and verifies that all 2,320 frames remain available after reconnecting. S140 returned invalid parameter 7 on the first report characteristic (UUID `0x2a4d`). SDK 17.1.0 `ble_gatts.h` requires open reads on a CCCD, also shown in `ble_srv_common.c`. The first Bluetooth test stopped before advertising. Both tests returned to wired mode with identical settings.

The revised Neuron `6c9ce380` passed both hardware tests on 22 December with both scanners wired and their battery switches off.

* RF completed 613 service turns over two seconds. State mask `0x000b` includes disabled, receive ramp up and receive. This measures the diagnostic loop with its deliberate delay. It gives no estimate of key latency, energy use or packet delivery.
* Bluetooth registered all HID attributes. S140 returned RAM base `0x20002eb8`, leaving 10,944 bytes below the `0x20005978` boundary for this configuration. A separate BlueZ observer saw `Defy Test` during the trial at 06:48:28 AWST. S140 delivered the expected timeout and acknowledged shutdown. Fresh scans before and after saw no such advertisement.
* Each restart returned to the same USB port with identical settings and both cabled links active. The owner confirmed wired typing and layer colours on the revised image. The diagnostics did not pair a host, exchange reports with an untethered scanner or exercise docking.

### Bluetooth passkey entry

The [pairing replay](../firmware/dygma/defy/neuron-wireless/src/ble_host/pairing/tests.rs) uses both physical top rows and a repeated digit. It interrupts the left scanner during every digit, then repeats the run with the right scanner interrupted instead. The simulated passkey matches on both runs. The two moving strips stay in step and return to the saved layer. The [cable simulation](../firmware/dygma/defy/neuron-wireless/tests/passkey.rs) also starts the right scanner late, exercises all four digits and Delete and swaps the two sockets.

On 22 December the [first authenticated host session](neuron-flash.md#neuron-radio-trial) reached typing. The owner reported repeated letters. In the replay, four failed polls during one press produced five key downs. Each fast scanner probe cleared the matrix until the next report arrived three milliseconds later. The revised cable handler retains the last state for up to 12 ms during renegotiation. A real report replaces it immediately. Further probes cannot move the deadline. Explicit disconnects and legacy probes still release at once. The replay now shows one press with its original release time and a separate tap 10 ms later on either side.

The diagnostic build packs accepted HID reports into the low 16 bits of a successful pairing result. The next two bytes count scanner handshakes on sockets one and two during typing, each capped at 255. Neither count identifies the keys. A handshake count alone cannot prove that an interruption coincided with a press.

The [second authenticated session](neuron-flash.md#neuron-radio-trial) counted at least 255 handshakes per socket during 30 seconds of typing with cabled scanners. The owner saw both lights and typing cut out. The [scanner replay](defy-halves.md#brief-wired-interruptions) now exercises brief periods when the controller cannot respond. Compare handshake counts, light continuity and single taps on both hands in the same trial. A successful connection alone does not verify typing.

The Neuron asks each cabled scanner to run its local blue chase during discovery and entry. The temporary session uses the first channel. Each scanner moves two blue LEDs one position every 40 ms across all 53 positions without a stream of frames from the Neuron. The override survives a handshake and ends after authentication. It leaves the saved effect, layer, brightness and palette alone. A simulated pair of scanners completed one full circuit and returned to the layer colours. The earlier hardware trial on `a4e9362c` never requested this effect.

The [keypad](../firmware/dygma/defy/neuron-wireless/src/ble_host/pairing/keypad.rs) intercepts physical wired rows before layout, shortcuts and RF merging. [Dygma's firmware](https://github.com/Dygmalab/NeuronWireless_defy/blob/c6ee25a3337034859a35bf01bbed31d3fc8d76c6/libraries/Ble_manager/Ble_hmi.cpp#L380-L410) completes entry on the sixth release. [Stock uses mapped digits](https://support.dygma.com/hc/en-us/articles/25649352965789-I-m-having-issues-connecting-my-keyboard-via-Bluetooth). Use the top row or right number pad in any combination without a layer key. On the tested Dvorak layout, G C R give 7 8 9, H T N S give 4 5 6 0 and M W V give 1 2 3. These positions apply only to passkey entry. The highest left key is 3. The highest right key is 0.

```text
Cancel  1  2  3  4  5  6     7  8  9  0  ·  ·  Delete
                             ·  ·  7  8  9  ·  ·
                             ·  ·  4  5  6  0  ·
                                ·  1  2  3  ·  ·
```

Before advertising, the Neuron waits up to three seconds for fresh reports from both scanners with every key released. It sends the pairing mode ahead of the saved palette and layer colours. The saved colours are sent after authentication.

Release the sixth digit to submit. Both scanners must report all keys released before entry, at submission and before typing. A reconnect invalidates the affected half until it sends a fresh key report. During entry the keypad retains that half's previous state for up to one second so a held key cannot repeat through a synthetic release. The other half can still supply digits. A longer interruption cancels entry and clears the buffer, even before the first digit. Each scanner has its own deadline. The result identifies the missing side with bit 0 for left and bit 1 for right. This does not extend the ordinary key release timeout.

After an authentication timeout the tool distinguishes waiting for the host request, initial release, no input, incomplete entry, final release and waiting for authentication after submission. It reports neither the digits nor their positions.

The entry diagnostic trial on timeout stores the phase in bits 0 to 7, the count of accepted digits in bits 8 to 10 and flags for ignored, early and corrected presses in bits 11 to 13. Bit 15 marks scanner diagnostics. The upper bytes are the handshake counts on each socket from the start of authentication, capped at 255. The [tests](../firmware/dygma/defy/neuron-wireless/src/ble_host/pairing/tests.rs) check identical progress with different input, early presses, unmapped keys, simultaneous presses and corrections. A partial count cannot prove which key was missed.

The [cable clock trial](neuron-flash.md#neuron-radio-trial) asks the S140 stack for constant latency and the high frequency crystal while in the temporary cabled pairing mode. It checks the clock before advertising. The automatic reset at the end of the trial clears both requests. The SVC identifiers and mode value come from the local SDK 17.1.0 S140 7.2.0 `nrf_soc.h`. The [guest](../firmware/dygma/defy/neuron-wireless/src/bin/radio_guest/pairing.rs) verifies the order and refusal of each call. Board timing and current require measurement. This trial also accepts the first press immediately after a clean snapshot of both halves. If either scanner is missing or a key is down, entry still waits for both halves to report released keys.

The [hardware comparison](neuron-flash.md#neuron-radio-trial) on 22 December registered all four right digit positions during the deliberate timeout and measured one handshake per side. Two subsequent authenticated typing windows recorded zero handshakes on both cables. This is a short cabled test. A longer session, stored pairing, battery life and an RF link between the scanners and the Neuron are separate checks.

The [pairing state](../firmware/dygma/defy/neuron-wireless/src/ble_host/pairing.rs) requires authenticated LE Secure Connections, the passkey reply, a successful authentication event and a level 4 security update with a 16 byte key on the same connection. S140 provides randomness and handles pairing. RustCrypto P256 handles the key agreement. The key buffers stay in RAM. Neither the passkey nor typed keys go into the result. The host tool compares the saved settings before and after the trial. A positive report count means S140 accepted notifications. Confirm delivery separately by typing in a scratch window.

### Returning from the Bluetooth trial

The extended trial reserves both outer top corner keys after authentication. Hold just those keys together for one second and release both. The [keypad](../firmware/dygma/defy/neuron-wireless/src/ble_host/pairing/keypad.rs) requires reports from both scanners throughout the hold and a clean release before requesting the return. A missing half or a third key interrupts the hold. The gesture has no effect on the wired keymap. The session also ends on disconnect or after three minutes of typing time. The [report](../crates/dygma-device/src/defy/trial.rs) uses bits 0 to 13 for the accepted report count, capped at 16,383. Bit 14 marks the key gesture and bit 15 marks expiry. The two upper bytes count scanner reconnects as before.

### Configurator access

On 22 December the live BlueZ session exposed a 200 byte HID descriptor without the configuration usage page `0xff60`. The attached desktop Configurator loaded the keyboard again after the corner gesture returned it to USB.

USB configuration uses [64 byte reports](config-protocol.md#interface). The opt in Bluetooth configuration trial uses an encrypted vendor collection on the same HID service as typing. It requires a saved device session, a secure authenticated connection and notifications on report 5. Each 20 byte payload contains the five byte header and up to 15 bytes of data. Events and replies have independent assemblers. USB configuration is offline while Bluetooth is active.

Linux hidraw and WebHID select this format from the descriptor. The browser must expose the vendor collection. A previously paired host may still advertise the older report map. Check the report descriptor before changing any saved pairing.

Install the [Linux keyboard rules](linux.md) for access after each reconnect. On Linux the Bluetooth HID node can require a separate permission grant even when USB works. For a temporary grant, check the name and report descriptor first. This example assumes slot 1 is on `hidraw0`. Substitute the actual node and slot. Disconnecting removes the grant.

```sh
grep -qx 'HID_NAME=Dygma Defy 1' /sys/class/hidraw/hidraw0/device/uevent &&
    sudo setfacl -m "u:$USER:rw" /dev/hidraw0
```

The [channel](../crates/usb-composite/src/bluetooth/configuration.rs) supports live edits, battery and key events, Save and Save status. Macro execution, scanner timing changes, loader access and maintenance commands stay on USB. The [storage adapter](../firmware/dygma/defy/neuron-wireless/src/bluetooth_settings.rs) writes the alternate settings slot through S140. Save waits for completion and readback. The cabled trial needs USB power. It cannot establish battery operation in the dock.

Run `cargo xtask trial --ble-config-check` for the controller build and recovery rehearsal. This trial extends to page boundary `0x56000`. The guarded installer uses `--guarded-ble-config` from the slot cancellation build. Use `--guarded-ble-update` only from the Bluetooth key fix with CRC32 `9764dae5`. Use `--guarded-ble-return` for the slot cancellation build or `--guarded-ble-stock` for the extended stock recovery. Keep the same release and radio files. These operations affect the controller only.

### Bluetooth peer storage

On the Wireless Neuron with the radio trial and loader key enabled, assign the **Bluetooth** icon in Wireless and save. With USB and both halves cabled, tap the assigned switch to restart into the five slot menu. Release all keys before selecting a slot. An armed loader or scanner confirmation takes priority. Only a physical wired press can open the menu.

The [USB live event writer](../crates/usb-composite/src/config.rs) lets a physical Bluetooth or loader request interrupt a stalled live report. The normal checks still run before a restart. A pending live report can be dropped. Configuration requests and saves still run to completion. To test, close the Configurator, switch layers several times, release the layer key and tap Bluetooth. The slot menu should open without starting a host application.

In the Bluetooth menu trial, tap the assigned key during Bluetooth typing and release all keys. Wait for the slot lights. Tap the top left key to return to USB or choose a slot to switch hosts. With Bluetooth on the top left, use two separate taps with a pause for the menu. The two outer corners held together for a second still return directly to USB. Timed diagnostics retain that gesture.

In the slot cancellation build, tap the top left key while waiting for a device or entering a code. The Neuron stops Bluetooth and returns to the slot menu without saving a new pairing or clearing the saved device. Release the key before choosing another slot or tapping it again to return to USB. Once the final digit has been submitted, wait for authentication. The timed diagnostic commands retain their existing controls.

The mapped action skips the 250 ms delay for a USB to Bluetooth restart. On menu return, the Neuron disconnects, stops S140 and saves the current peer before offering choices. The scanner tasks keep running. Each new session starts with a new encrypted endpoint. Crossing between USB and Bluetooth still requires a restart. A scanner keeps the last frame for 300 ms after a link fault. Longer interruptions may still blank the lights.

The [USB handler](../crates/usb-composite/src/config.rs) blocks the shortcut after an accepted settings write until a successful save or restart. Discard also sends writes, so the shortcut can stay blocked after discarding. A restart loses any unsaved edits. The diagnostic command remains separate.

The slot lighting trial shows empty slots in blue and saved devices in white. A red key below a saved slot indicates the three second forget gesture. The menu starts with no slot selected. Release a slot key to start the blue edge chase and pulse the selected key on both halves. Temporary pairing skips the menu. When the host asks for a code, the Neuron sets byte 3 of the five byte pairing status to 1. The [updated scanner](../firmware/dygma/defy/rp2040/src/status.rs) keeps the left keys unchanged and lights just the ten right number pad keys in blue. Both edge animations keep their position. Both sets of slot controls are available in the menu. The top row still accepts digits during entry. Reconnecting a saved host skips entry. Older scanners ignore the new byte and keep showing the slots. The [scanner replay](../firmware/dygma/defy/neuron-wireless/tests/passkey.rs) checks both halves for every slot.

The [slot menu](../crates/dygma-connection/src/channel.rs) models five choices. After a clean release, tapping a slot returns a pairing request for an empty slot or a reconnect request for a saved peer. Holding the key directly below an occupied slot for three seconds requests removal. A second key, missing scanner, changed column or early release cancels the hold. This follows [Dygma's gesture](https://support.dygma.com/hc/en-us/articles/22674044372381-How-to-switch-between-wired-RF-and-Bluetooth) with a continuous hold even across timer wrap. A simulated phone removal and replacement leave the desktop and laptop records intact. The saved device trial takes these choices directly from both scanners. The light animation follows the chosen channel. The normal wired keymap and the temporary pairing test skip the menu.

The [peer store](../firmware/dygma/defy/neuron-wireless/src/ble_host/bonds.rs) has five independent slots for opaque backend records up to 512 bytes each. The [reserved pages](memory.md#bluetooth-and-settings-pages) start blank for our format. We do not import the stock FDS records. Each device needs to pair once with the new firmware. The peer record contains sensitive keys in local flash. It is separate from the normal settings backup.

A changed peer commits to the other page and verifies it before retiring an obsolete copy. Identical entries cause no flash writes. The third page records up to 1,022 slot selections for a given record sequence. An ordinary change takes one word. A full page causes a fresh snapshot before reuse. The sequence and slot are each stored with a complement so the reader can skip interrupted writes. A failed update consumes the in-memory state. Reload before accepting another connection.

The tests use simulated flash. They exercise all five peers across restarts, removal, replacements, invalid records, 1,024 switches including rollover, and interruptions during replacement, removal and selected switches. When the phone slot is cleared, every simulated cut restores either the original phone record or an empty slot. The selected laptop and the desktop record survive. Normal wired startup leaves Bluetooth disabled. The pairing trial starts the stack on request and keeps no bond.

The [S140 peer model](../firmware/dygma/defy/neuron-wireless/src/ble_host/pairing/bonded.rs) uses the selected slot only. A successful pairing with bonding enabled needs a complete passkey exchange, the authenticated encryption event and a bonded Secure Connections result with both encryption and identity information. The 42 byte version 2 header contains its format and slot, the 17 byte encryption information and the 23 byte identity key structure from SDK 17.1.0. The identity includes the host address. When a host offers no identity key, version 3 stores its public or static random address from the same connection with the identity key field cleared. The controller filters by address and skips the resolving list for these hosts. Both versions require the authenticated 16 byte encryption key. A missing promised identity key fails pairing. Up to 470 bytes of opaque S140 system attributes follow the header. The Cortex M4 layout check used the local S140 headers.

The pairing record and selection commit in the same snapshot. An occupied slot has to be cleared explicitly before a new pairing. Reconnection requires the saved identity on the connection event, a successful stack reply and the authenticated security update on the same handle. Nordic documents DRGN-10340 in the S140 7.2.0 release notes. A key request can contain the private address after the stack has resolved the identity. The trial accepts that address form only on a handle already resolved to the selected peer. Direct connections still require the same identity in both events. An unresolved address, failed reply or lower security level stops that attempt. The [peer tests](../firmware/dygma/defy/neuron-wireless/src/ble_host/pairing/tests.rs) simulate five devices and a restart. The [flash tests](../firmware/dygma/defy/neuron-wireless/src/ble_host/bonds/tests.rs) interrupt the commit at every simulated write and erase.

The [saved device driver](../firmware/dygma/defy/neuron-wireless/src/radio_trial/s140/saved.rs) restricts reconnect advertisements to the chosen identity. It restores that peer’s system attributes and reads back all six notification settings after encrypted reconnection. Typing waits for a clean release from both scanners. The driver reads the latest attributes after disconnection and verifies that S140 has stopped before returning the flash peripheral. The [flash adapter](../firmware/dygma/defy/neuron-wireless/src/nvmc/store.rs) checks power, loader and page bounds. The first write requires three blank pages. Unknown data without a valid record blocks initialisation, including a torn first save. No automatic erase is attempted.

The [Cortex M4 rehearsal](../firmware/dygma/defy/neuron-wireless/src/bin/radio_guest/saved.rs) uses simulated S140 calls and flash. It selects a slot from the left, pairs, types, exits with the corners, reloads and selects the same slot from the right. On reconnect the host sends no second passkey or subscription write. Negative cases include identity mismatch, a failed reply, lower security, invalid attributes, re-pairing requests and an unconfirmed stack shutdown. Selective removal and continuous use through the mapped pairing key still need hardware tests. See the [trial steps](neuron-flash.md#neuron-radio-trial).

The [nRF52833 USB regulator](https://docs.nordicsemi.com/r/bundle/ps_nrf52833/page/power.html) supplies the USB signalling interface. Its `OUTPUTRDY` flag requires the USB peripheral to be enabled. The saved device trial boots before the USB driver starts. It requires the USB peripheral and pullup to be off, with cable power present. Wired saves and loader entry still require the regulator to be ready. Both paths block on a pending removal, power warning, USB reset or running watchdog. The [flash power check](../firmware/dygma/defy/neuron-wireless/src/nvmc.rs) runs before opening the peer store, before each erase slice and before writing each word. A Bluetooth session must return the flash peripheral with S140 stopped before saving.

The [scanner replay](../firmware/dygma/defy/neuron-wireless/tests/passkey.rs) lost a one second slot press when a cable restarted during the hold. The menu now preserves a recognised selection for the same 12 ms as the split link. Both scanners must report again before a release counts. A longer gap, a different key or simultaneous keys cancel selection. A gap of any length still cancels a removal hold. The [menu tests](../crates/dygma-connection/src/channel.rs) cover the boundary across timer wrap.

While the cabled menu is open, the Neuron uses constant latency mode with S140 stopped. It returns power control to the usual mode before starting S140. On timeout the controller reports whether both scanners were ready together, whether any press was seen, whether a slot press started, interruptions and the two handshake counts. This report contains no positions or digits. It cannot distinguish physical cable movement from a scanner retry.

**Saved computer trial, 23 December 2026.** On v0.1.2, the host bonded and S140 accepted 189 HID reports with no scanner reconnects before the corner gesture. After USB power cycling, selecting slot 1 reached filtered advertising. S140 rejected call `0x72` with `0x3201` because the packet still requested general discovery. The computer retained its bond. The [advertising code](../firmware/dygma/defy/neuron-wireless/src/radio_trial/s140/peer.rs) now uses flags `0x04` with the saved host filter and `0x06` for new pairings. The emulator checks both packets. Confirm the keyboard reports an authenticated session after reconnect because USB resumes automatically on failure.

The [reconnect trial](neuron-flash.md#neuron-radio-trial) on `8bf7711a` then sent 91 authenticated reports on slot 1 without another code. While pairing slot 2, the desktop connected automatically and sent a security information request (event `0x14`) before the second host could pair. BlueZ reported the desktop connection and disconnection. The [slot identity trial](../firmware/dygma/defy/neuron-wireless/src/ble_host/pairing/bonded.rs) keeps the original factory address on slot 1 and derives four distinct random static addresses for slots 2 through 5. The controller sets the same local address before pairing and reconnecting. Each occupied slot still checks the remote identity and requires encryption.

**Two hosts, 23 December 2026.** On `4f1e2302`, Android paired in slot 2 with 199 authenticated reports and no scanner reconnects. After cycling USB power, slot 1 reconnected without a code for 30 reports with two left scanner reconnects. Slot 2 failed twice. On `3339e6ce`, the Neuron reported event `0x39` during authentication. USB resumed and desktop typing worked. This event is a GATT client notification or indication. The new code acknowledges indications and ignores notification contents. Neither grants typing permission. The emulator sends an indication before the MTU exchange and checks confirmation before the saved key request.

The [shared advertising packet](../crates/keyboards/src/bluetooth.rs) uses the keyboard catalogue display name, normally the brand and model. It reserves the suffix before shortening long names at a UTF8 boundary. The GAP name and advertised name use the same bytes. The Defy uses `Dygma Defy 1` through `Dygma Defy 5` and temporary pairing uses `Dygma Defy`. This change leaves addresses and stored peers alone. The mapped Bluetooth action renews the typing session while connected. The diagnostic command retains its three minute typing limit.

**Physical number pad update, 23 December 2026.** Installed Neuron `9364f860` and scanner `30d1996b`. The updater verified both halves in 108.81 seconds and returned with the same 2,324 settings bytes. Android slot 2 passed the earlier GATT event and failed authentication on event `0x14` before typing. The owner then held the red key for slot 2 and the controller reported a successful removal. This build returned to USB immediately.

The slot menu candidate reopens the menu after a verified removal with the updated occupied slots. Release the held key before selecting a slot. The menu allows 30 seconds after each removal. Exit or timeout reports the last removed slot. At most five slots can be removed before a new pairing. The test checks that keeping the key held cannot trigger another action and selecting the same slot then requests a new pairing.

**Android number pad test, 23 December 2026.** The owner confirmed Android paired and typed in slot 2. Only the ten right pad keys lit up during entry. The left lights stayed unchanged and both edges animated. On the corner return the controller confirmed the saved slot, 185 authenticated reports and zero scanner reconnects during typing. A fresh reconnect failed again at event `0x14`. Both attempts returned all 2,324 matching settings bytes.

The installed reconnect trial `b2e2ef20` reads the three defined S140 security request bits and ignores the reserved bits. It still requires an encryption request alone, the saved identity, the expected master identifier and authenticated encryption. The host tests all 256 flag bytes. Rejections distinguish the identity, identifier and request type without recording host addresses or keys.

**Android reconnect, 23 December 2026.** After the Neuron update, the slot 2 connection matched the saved identity. The key request failed with detail `0x114`. USB returned with the same 2,324 settings bytes. This locates the mismatch without identifying the address type on the physical device. The offline build `1b6b3bd5` and combined menu build `6b605211` handle DRGN-10340 as described above. The simulated phone uses a private address on the second event. Tests reject a different handle, an unresolved connection, a different public identity and malformed address bits.

## RF table layout

The [package verifier](../tools/neuron-inspect/src/radio.rs) checks the four directory entries starting at `0x27200` against the pinned [JayLabs headers](https://github.com/Dygmalab/rf_host_device/tree/983721e1e6842bf4b51d4a8786db109f493c2fa5/includes). It checks the 16 byte markers and exact declared Thumb pointers after verifying the input hash. This is static inspection. The tool never calls an RF entry.

| Directory slot | Table address | Marker | Declared functions |
| --- | --- | --- | ---: |
| 0 | `0x2CBE0` | RFHDEV_API | 1 |
| 1 | `0x2CAB4` | BUFFER_API | 9 |
| 2 | `0x2CB10` | CRC32_API | 1 |
| 3 | `0x2CB8C` | RFGW_API | 17 |

The declared buffer table ends before the next marker. Do not infer extra API entries from adjacent words. The header fixes the registration callback order as clock start, clock stop, PPI allocation, sleep postponement and millisecond clock. Stock passes null for sleep postponement. Callback ownership and availability during interrupts still need verification.

## RF startup and Focus power

The same [QEMU comparison](../qemu/connection-guest/src/radio.rs) now runs the released [radio manager](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/RF_manager/Radio_manager.cpp#L37-L120). The fixture supplies a disposable EEPROM buffer, allocator, commit counter and gateway table. It records the API calls without executing the radio backend.

* Setup at `0x431A8` reads byte 1660. Only 255 requests a rewrite to zero. Zero, one and two select 0, 4 and 8 dBm. Values 3 through 254 remain readable but skip power selection.
* Initialisation at `0x4323C` sets the running flag before gateway initialisation, accepts a suggested address, optionally sets power, enables the gateway and opens pipes one and two. Across 256 stored bytes and four simulated result codes, all 1,024 sequences followed this order. Stock continues after error, busy and incomplete results. No actual RF success can be inferred from the running flag.
* The Focus comparison calls `0x432B0` with simulated parsed numbers, help handling and end of line checks. Stock narrows to eight bits at `0x433BC`, then accepts power through two. The channel hopping setter stores all 16 bits at `0x4340E` without a commit. The [Rust decimal parser](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/tests/bazecor.rs) and released numeric handlers each passed every value from zero through 65,535 against these rules. The stock serial tokenizer itself was bypassed.
* The Rust USB replay accepts power 258 as two, ignores three and restores two after a RAM save. Channel hopping reads back 65,535 and resets to zero. The ordinary device build only keeps these values in RAM. Neither setter operates a physical radio.

## BLE startup and pairing key

The [peer comparison](../qemu/connection-guest/src/peers.rs) runs the published metadata routines on synthetic data in QEMU. It substitutes the storage allocator, commit callback, LED output, name and channel setup, USB detach, BLE services, clock and Peer Manager enumeration. The release executes its own copies and comparisons in guest RAM. Every test checks both 234 byte copies and the adjacent buffer bytes.

* The released setup at `0x427E0` matched 1,055 startups including first use and a repeat. Occupied slot indicators agreed. All 3,159 calls to the reconciliation routine at `0x421D4` matched metadata and commit counts. No actual bond collection or radio executes.
* At `0x43090` setting the force flag requests a commit even if the byte was unchanged. Only a changed buffer became dirty. The selector replay now executes this setter and the BLE manager initialisation with five synthetic references.
* At `0x42C74` the [pairing key handler](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Ble_manager/Ble_manager.cpp#L465-L490) with BLE inactive requires a wireless board, either connector asserted, code `0xD35D` and low two state bits equal to two. Higher bits did not suppress the request. All 6,144 combinations of board type, connectors, three neighbouring codes and 256 state bytes matched. The 192 matching events set the force flag, requested a commit, set the pairing indicator and entered a reset stub. This bypasses earlier keyboard plugins.
* In the [EEPROM simulation](../crates/dygma-connection/src/tests.rs), the pairing edit flushes on planned reset. Clearing force at 57 ms and restarting at 1,057 ms repeats BLE startup despite USB readiness. After the 1,058 ms save completes, the next boot no longer forces BLE. The elapsed time uses the last commit and assumes no further edits.

## BLE channel selection

The [stock overlay](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Ble_manager/Ble_manager.cpp#L598-L699) selects channels on release. Columns 1 through 5 and 10 through 14 select the same five slots. Selecting the current channel exits the overlay unless advertising. Presses at columns 0 and 9 request reset. The [QEMU comparison](../qemu/connection-guest/src/channels.rs) checked all 1,280 top row cases with BLE active, idle wake disabled and no passkey prompt. All 160 switches matched the 18 operations and selected byte at offset 1893.

The release at `0x42E90..0x42F88` and `0x43042..0x4306E` requests five waits of 200 ms each. It requests a commit and forced update after the first wait, before updating the address. Advertising uses a filter for a referenced slot. These are requested delays. The callbacks replace the clock delay, name update, LEDs, storage and BLE services. Any extra work inside those calls remains unmeasured.

The [asynchronous model](../crates/dygma-connection/src/channel.rs) stops on a failed operation. With a simulated 400 ms flush it completed at 1,400 ms or stopped on failure at 600 ms. An immediate flush finished the switch at 1,000 ms. In each [host replay](../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/channel.rs) both sockets rearmed every simulated millisecond across clock wrap and the complete 2,048 field Focus macro table arrived through a single packet buffer. Keeping USB active here deliberately stresses scheduling. Stock BLE startup detaches USB. No device build uses this model.

## Pairing hold timing

In the [row one handler](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Ble_manager/Ble_manager.cpp#L561-L596) mirrored keys share a timestamp per channel. A second press restarts that timer for both hands. Releases bypass the clearing branch. The next held sample can therefore use an old timestamp even without a fresh press.

At `0x42FCC..0x43040` the release widens a 32 bit clock to 64 bits before subtracting. In QEMU, a press at `u32::MAX - 1000` followed by a held sample at zero requested removal after only 1,001 ms. All 160 such probes on selectable columns reproduced it. The [comparison](../qemu/connection-guest/src/channels.rs) matched 9,216 events across all column pairs, checking all five timestamps and the handler return each time. A recorder replaces the entire removal routine at `0x42AFC`. Repeated requests under this stub cannot establish what happens after a real deletion. The stock timing model is for offline comparison only.

## Channel switch interruption

The [combined simulation](https://github.com/mbwilding/KeyHoarder/blob/e65d60f/firmware/dygma/defy/neuron-wireless/tests/usb/sockets/journal/channel.rs) steps the switch, both sockets, USB and the [journal](history/focus-storage.md#ble-edits-during-focus-saves) once per synthetic millisecond. The clock wraps during the switch. A brightness edit shares the channel save. All 272 runs delivered the complete macro table through a single packet buffer. These elapsed counts depend on the simulated poll rate.

| Result injected at each of 68 callback positions | Elapsed simulated ms | Switch outcome |
| --- | ---: | --- |
| Success after 499 ms | 1,846 | Advertised after both verified copies |
| Failure or rejection after 499 ms | 1,898 to 1,995 | Retried the affected copy and advertised |
| No callback | 773 to 1,014 | Timed out before address update and rejected late success |

A timeout during staging leaves both settings at their previous values. A timeout during the primary copy leaves the new channel and brightness selected on the next simulated boot, even though the switch stopped before advertising. Cancelling the switch does not roll back a published image.

## Forced startup across publication

The [selector test](../crates/dygma-connection/src/tests.rs) interrupts the journal before every completion callback when setting the force flag for a pairing restart and again when clearing it during BLE initialisation. With a simulated USB host available, all 136 restarts picked the mode indicated by the selected image before primary repair. The 34 staging cuts per direction retained the old mode. The 34 primary copy cuts per direction selected the new mode.

Each of the 68 forced starts queued the clear at 57 ms, including while the primary copy was incomplete. By 1,057 ms the model had finished any required repair and another restart would still choose BLE. After draining the save at 1,058 ms all 136 paths selected RF with USB available and retained the original synthetic references. This checks a single unchanged Peer Manager list.

## RF receive turns

The [Rust parser](../crates/dygma-protocol/src/rf.rs) accepts the two slices of a stable circular buffer. It examines one frame and joins at most 34 bytes when a frame crosses the end. The callback can refuse a valid packet without advancing. The caller must keep the view stable and apply the returned byte count. No RF driver or queue is allocated by the parser.

The [stock parser](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/Communications_protocol_rf.cpp#L57-L161) requires the frame to be strictly smaller than the maximum load, which is already one less than the ring length. A 34 byte frame therefore needs a ring of at least 36 bytes. Incomplete data consumes nothing. A bad delimiter, invalid length or CRC consumes one byte. The [pipe](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/Communications_rf_pipe.cpp#L93-L192) holds 127 packets in 128 slots.

The [QEMU comparison](../qemu/connection-guest/src/pipe.rs) substitutes the gateway function returning the ring pointer. The released queue, parser, CRC and RF component buffer routines run at `0x4B68E`, `0x4C124`, `0x41A58` and through the table at `0x2CAB4`. Synthetic 40 byte rings exercise every starting position, both pipe IDs, payload sizes zero through 28, both continuation states and queue counts 0, 126 and 127. Additional probes truncate and corrupt each byte position and set maximum load equal to frame length. All 18,676 cases matched queue position and count, enqueued bytes, read cursor, load and free space. The [host tests](../crates/dygma-protocol/tests/rf.rs) also cover consecutive frames, recovery after CRC errors and all length flag values.

## RF transmission and routing

The [transmitter](../crates/dygma-protocol/src/rf.rs) stores 127 slots of 32 bytes and three control bytes. It adds the delimiter only when submitting a frame. Its 4,067 bytes per instance compare with 4,358 bytes per [stock queue](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/Communications_rf_pipe.h). Neither transmitter nor radio is active in the Rust device build.

* The [release](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/Communications_rf_pipe.cpp#L171-L230) recalculates CRC when enqueueing. A disconnected or full pipe rejects the packet. At `0x4B6E2` one frame waits if space is short, then leaves the queue after the send call regardless of the return code. Rust exposes this return to the caller. No delivery acknowledgement can be inferred from a pop.
* QEMU ran the pipe constructor, enqueue, poll and disconnect against a stub gateway on both IDs. All 794 submitted frames matched byte for byte, including both continuation states, all sizes and three nonzero gateway results. Polls with one byte too little space retained the head. Disconnect discarded the outstanding backlog.
* The [RF model](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/com_models/Communication_model_rf.cpp#L85-L122) takes its side from the definition at `0x51A24`. Left accepts device 3 and right accepts 4. Outgoing device 0 addresses both. Each accepted copy gets device 6 before CRC. [ComSide](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/common/Communications_side.cpp#L366-L382) makes a separate copy for each connected side.
* Testing all device bytes with both side definitions and both pipe IDs matched 1,024 decisions per direction. Eight outgoing cases passed. Four incoming cases delivered and 1,020 triggered a reconnect event after dequeue. Testing crossed IDs isolates the lookup. Normal startup assigns left to pipe 1 and right to pipe 2. Detaching a model clears its queues while the gateway link can remain connected.

## Confirmed gateway rejections

The [gateway replay](../qemu/connection-guest/src/gateway.rs) calls the published free space and send functions at `0x2765C` and `0x27C2C`. It keeps the stock pipe lookup and circular write at `0x27BD4`. It replaces the live link lookup with a synthetic descriptor, supplies a RAM ring and counts notifications. After a successful space query it simulates a missing link, then a ring with one byte too little space, then sufficient space. These are injected conditions. Their frequency on hardware is unknown.

Both rejection paths returned 1 without changing any data, cursor, count or notification. For both IDs, all 40 write positions and each payload length zero through 28, the optional Rust `try_transmit` kept the rejected head. All 4,640 rejections left the ring untouched and all 2,320 final attempts wrote one complete frame and signalled once. This establishes handoff to the ring only. Use the stock comparison for ambiguous results. A real disconnect still clears the queue. No live retry policy is enabled.

## Side handshake and cable priority

The [link replay](../crates/dygma-connection/src/link.rs) runs [ComSide](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/common/Communications_side.cpp#L123-L314) before [ComN2Side](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/CommunicationsN2_side.cpp#L253-L371). The [QEMU guest](../qemu/connection-guest/src/link.rs) calls the original constructors, enable methods and side loop at `0x4C08E`. It uses synthetic SPI and RF connection flags, a controlled microsecond clock and stand ins for model sends, reads, detach and packet callbacks. All 131,072 turns across both side definitions matched the handshake state, outer state, mode, reconnect flags, SPI registration, send attempts, reads, deadlines and callback commands.

* A successful probe starts a 100,000 microsecond deadline. A reply one microsecond early is read. At the deadline the side returns to probing before reading anything. A rejected probe remains pending. This differs from the current wired implementation which [times retries from a read](stock-half.md).
* Enabling RF or BLE sets a reconnect flag even on a detached side. With RF already available, the first probe goes out and the outer controller requests disconnect on that same turn. The following turn detaches without reading the reply. A fresh connection can then proceed.
* SPI has priority over RF when attaching. In BLE mode a registered SPI port takes the relay path. A connected RF side can still deliver a key packet on the turn SPI appears. In the [directed test](../crates/dygma-connection/src/tests.rs) the next turn stopped reads, the following turn emitted a disconnect, then the side attached to SPI and probed on the next two turns. RF teardown retains the SPI registration. Wired and relay teardown drop it. This describes software ordering only.

## Matrix releases across transports

The [stock callbacks](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.cpp#L187-L237) track BLE, cable and RF in that priority order for each hand. If BLE is initialised, a cable connection records the BLE device in the cable slot. Losing BLE clears both BLE and cable slots. A disconnect checks both hands and clears held rows on each hand with no remaining path.

The [key callback](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/universalModules/Hand.cpp#L49-L89) compares five bytes and marks changed rows only when different. It checks the device ID independently of the preferred path. The [Rust model](../crates/dygma-connection/src/hands.rs) requires an exact five byte key payload. The stock callback copies five bytes without checking the declared length.

The [QEMU replay](../qemu/connection-guest/src/hands.rs) calls the release at `0x43A7C`, `0x439FC`, `0x435A4`, `0x44054` and `0x44068` with LED enable replaced and BLE status simulated. All 32,768 sequences matched six connection slots, preferred IDs, hand rows and change flags across every occupancy mask, device byte and BLE status. The [keyboard test](../crates/dygma-connection/src/tests.rs) kept Shift and Q held when one of two paths disappeared and released each once on final disconnect in both orders. These are synthetic overlaps. Normal cable takeover can disconnect RF before the wired handshake completes.

## RF frames through emulated USB

The [two pipe replay](../crates/usb-composite/src/rf.rs) joins frame parsing, bounded queues, stock probes, side routing and matrix callbacks. Each gateway turn accepts at most one packet and submits at most one frame. A dispatch advances both sides independently and the [USB test](../firmware/dygma/defy/neuron-wireless/tests/usb/rf.rs) scans the combined matrix. It checks the probe and acknowledgement frames, simultaneous Ctrl and P, blocked HID writes, both release orders, malformed key lengths and a device mismatch. The initial host model omitted configuration, battery, host status and lighting responses. The broadcast replay below adds configuration and host status. It uses generated RF frames and the mock Embassy USB driver.

### Missing release during a new handshake

A connected side receiving IS_ALIVE switches to probing without delivering a disconnect. If RF drops during the probe or wait, the common state machine detaches immediately. Only its normal connected disconnect path delivers DISCONNECTED. The [directed QEMU test](../qemu/connection-guest/src/link.rs) forwards observed callback commands with synthetic rows to the original hand routines. It found stale connection slots and held keys on both hands when dropping the link in either of those two phases. A loss before the probe or after the new acknowledgement released normally. These are four affected cases out of eight deliberately chosen interruptions. The USB replay still reported the lost hand's key after releasing the surviving hand. This is an offline reproduction with synthetic transport events.

### Comparing RF release policies

The host replay keeps stock as its default. The optional detach policy drops only the affected RF connection if teardown supplied no disconnect callback. It clears keys only when no other path remains for that hand. It released correctly at all eight interruption points, including the four that stayed held on stock. A separate test checked duplicate teardown and cable or relay overlap with each hand.

If an offline notification is followed by an online notification before dispatch, neither stock nor the detach policy notices the lost connection in the simulated handshake. The optional latched policy records the falling edge and lets the side execute teardown before accepting another handshake. Across both hands and one or three outages between turns, blocked USB delivered one release followed by a fresh press from the new session. The unaffected half stayed held. This policy can split a continuous hold if the gateway signals a transient loss. No hardware policy has been chosen.

## RF configuration broadcasts

The [connected handler](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/CommunicationsN2.cpp#L268-L305) sends configuration 51 with one zero byte, then host status 52 with four bytes. Both go to every ready side, including an already connected partner. [QEMU](../qemu/connection-guest/src/broadcast.rs) calls the released handler at `0x4BDF4` with actual routing and RF queues. It supplies host, connector and BLE flags and sets each handshake and gateway state independently. All 4,096 combinations matched queue counts and packet bytes with 0, 125, 126 or 127 existing entries. A single remaining slot accepts only configuration. The other pipe can still accept both.

The [host replay](../crates/usb-composite/src/rf.rs) dispatches left before right. When both acknowledge in one turn, left gets its acknowledgement and two configuration and status pairs. Right gets its acknowledgement and one pair. Host status requests from both sides share one flag. [USB tests](../firmware/dygma/defy/neuron-wireless/tests/usb/rf.rs) check one notification per side after the next selector check, mode refresh requests, queue saturation in both directions and the partner's extra pair on reconnect. The mode refresh is a decision only.

## Battery callbacks and Focus reads

KeyHoarder treats a level of `0xfe` as unavailable immediately. The replay checks that distinction separately while the stock filter waits for repeated reports.

The QEMU guest compared 36,864 sequences twice against the released level, status, disconnect, Focus and reporting paths at 0x41C5C, 0x41FB4, 0x41BE8, 0x41D24 and 0x41EA8. It supplies the cycle clock, BLE minimum callback, Focus help, end of line and number output, and captures broadcasts. The original command matching runs. Six device IDs, every byte value, three start times including wrap and four interruptions before or at each deadline cover the [timers and Focus reads](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Battery_manager/Battery.cpp#L78-L206) and [callbacks](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Battery_manager/Battery.cpp#L238-L322).

The filter starts at 4. A changed sample counts as one on the right and zero on the left. Four counts publish a status. Disconnect resets the level to 100 immediately and sets status to 4 after 3,000 ms unless a level or status arrives. Each status read restarts its timer. Only the left requests a broadcast after 1,500 ms without a status sample. Disconnect zeroes the timestamp while preserving a pending request, so the broadcast can be immediate. The wired firmware shares only the sample filter. The remaining timing is simulated.

## RF telemetry over CDC

The host replay publishes the preferred hand IDs and both battery snapshots at each USB scan. A completed status query records the current simulated millisecond before the CDC write can block. The next RF turn consumes those requests before handling new samples. The selector reads filtered statuses. The replay accepts one or three bytes for level and one for status, applying the wired length checks to RF.

[USB tests](../firmware/dygma/defy/neuron-wireless/tests/usb/rf.rs) check IDs 3 and 4, an independent disconnect, grace expiry, the earlier right confirmation and refresh before a sample on the deadline. A blocked status reply retains its original value while both queues get one empty command 41. Right alone sends nothing. Poll the replay at each simulated cycle to timestamp reads. This does not enable a live radio.

## Battery saving mode

The released Focus routine at 0x41D24 takes the low byte of all 65,536 synthetic numeric inputs. [QEMU](../qemu/connection-guest/src/battery.rs) substitutes numeric input, end of line, packet capture and commit. The release writes byte 1659 in the RAM image, marks it dirty only on change and requests one commit even for identical data. Each write broadcasts command 42 with the byte. A separate 3,072 calls at 0x41AAC cover every mode on six devices with both continuation flags. This callback preserves the sender and flag. The comparison checks the header fields and declared payload only.

The Rust setter now narrows the same way. The [startup model](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/image/boot.rs) repairs 255 to zero on restart. The host replay stages up to 127 edits between scans, including duplicates, and remembers the latest mode even if a broadcast drops. Connection sends it only to that hand after configuration and host status. This order follows [Communications initialisation before plugin setup](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/mainDefy.cpp#L412-L415). QEMU exercised the callbacks separately. Physical storage and packet delivery remain unverified.

## RF deadline ordering

[Focus runs before Battery](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/mainDefy.cpp#L373-L377) in [beforeReportingState](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/Runtime.cpp#L39-L52). [Communications runs afterwards](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/mainDefy.cpp#L431-L440). The host replay previously dispatched samples before checking expiry. It now runs the timers before the selector and both callbacks. QEMU invokes the released functions in this source order.

USB replay at 1,499 ms cancels a left refresh. At 1,500 or 1,501 ms both hands get one request even if a fresh sample arrives that cycle. This held across clock wrap. After either hand disconnects with status 2, the connector check still denies BLE at 2,999 ms and permits initialisation at 3,000 ms with one asserted connector and an otherwise eligible selector.

## RF brightness delivery

KeyHoarder selects brightness per transport. Each directly cabled half uses the wired pair. RF and docked peers use the wireless pair even while the socket inputs settle. Host status and the idle clock still use the combined connector state. A missed RF brightness broadcast remains pending on the affected pipe. Loading the settings also queues the level for RF, because a half can join before USB is configured and receive the factory level. The [mixed lighting test](../firmware/dygma/defy/rp2040/src/board/tests/usb/lighting.rs) changes each cable independently with wireless underglow at zero. It checks the key and strip output on both hands at three simulated link delays.

The [host replay](../crates/usb-composite/src/rf.rs) broadcasts command 20 after configuration and host status and before the targeted saving mode. A disconnect callback also refreshes the remaining ready hand. Each parsed brightness setter records all four values before waiting for the acknowledgement. The replay uses connector and BLE state at dispatch. It explicitly clears continuation for these independent broadcasts. [QEMU checks payloads separately](lighting-stock.md#brightness-continuation-bit). Full plugin ordering remains unverified.

[Emulated USB](../firmware/dygma/defy/neuron-wireless/tests/usb/rf.rs) checked all eight connector and BLE combinations, four ordered edits, blocked output, an unread trailing command and the surviving hand. In the stock replay only two asserted inputs with BLE off select wired levels. Queue tests cover zero to three free slots on the other hand. A full partner does not block the connecting hand.

## Bounded RF lighting delivery

The host [lighting service](../crates/dygma-split-link/src/radio_delivery.rs) has a separate pending mask per hand and separate update flags from SPI. Call Pair::poll_lighting once per simulated service turn. It offers at most one frame per ready hand and waits for that pipe to drain before queuing another. It clears the pending bit on queue acceptance. Gateway failure after acceptance still follows the selected transmit policy. RF frames clear continuation. Brightness on connection uses the separate callback above.

[USB tests](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/lighting.rs) checked all 64 palette bytes, both hands' key and underglow indices across ten layers and layer zero mode. With one pipe unable to transmit, the other finished its 24 frames and one 25 frame retry despite two requests. Retry starts with keys, then palette, underglow, brightness and mode. Both SPI first and RF first consumed a fresh Focus upload independently. The Rust palette includes each final white byte as in the [wired correction](lighting-stock.md#palette-discrepancy-in-the-release). The service is explicit in the replay. No live RF task is enabled.

## Mixed cable and RF input

Before the [input merge](../crates/dygma-connection/src/inputs.rs), holding Ctrl on cable and pressing P on RF yielded an empty report because each transport replaced the whole matrix. The host replay now updates only the hand with a valid key callback. It remembers even identical samples from one link, since the other link may have since changed the hand. A disconnect releases rows when both links for that hand are gone. Cable takes precedence for the side ID during overlap.

[USB tests](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/mixed.rs) cover both cable assignments and release orders, overlap on each hand, alternating status polls, timeout during suspend or bus reset and RF loss during either interruption. After resumption the first scan from the lost transport still reports the surviving hold. The shared battery model below replaces the initial cable cache fallback. The physical handshake and radio remain untested.

## Mixed battery samples

The [host input model](../crates/dygma-connection/src/inputs.rs) now applies raw cable and RF samples to one battery per hand. Focus records a request when it parses the line. A status on either transport can cancel that request before the next reporting cycle. The selector and emulated USB now share the filtered values. Cable alone retains the existing wired diagnostic behaviour until the RF replay runs.

[USB replay](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/mixed.rs) alternated samples across both transports to confirm a changed status after five samples on the left and four on the right. A cable status prevented the scheduled broadcast. An RF level superseded an earlier wired one. After cable timeout the level reset to 100, and a fresh RF level one millisecond before expiry kept the old status. Only the RF queues receive simulated refresh broadcasts so far.

## RF queues during cable takeover

The [stock main loop](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/CommunicationsN2.cpp#L606-L613) runs both RF pipes before side dispatch. [Receive processing](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/Communications_rf_pipe.cpp#L110-L190) can continue while SPI owns the hand if the gateway stays connected. Detaching clears both queues once. The host selector now uses cable registration to stop RF dispatch after the last callback and detach. Direct poll_usb still permits forced overlap.

The [takeover test](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/mixed.rs) covers both hands, three release policies and four reply timings. A reply before detach was cleared. One queued during cable use or just before the new probe replayed a stale press under Stock and OnDetach. Both even accepted an acknowledgement while the new probe was blocked. LatchedLoss discards frames through the first probe submission and accepts a subsequent reply and key sample. The detached transmit queue starts empty and the probe is its first frame. Submission does not confirm delivery. A late old reply after submission is indistinguishable from a fresh one. This is a simulated risk. Whether a stock half actually keeps sending those frames remains unknown.

## RF idle lighting and side sleep

The host replay uses [the shared idle clock](lighting-stock.md#automatic-idle-lighting-and-side-sleep) driven by Bridge tick even with neither cable present. In the stock model the first RF CONNECTED after a gateway connection consumes the pending registration flag from either pipe. A duplicate enables the display without resetting either timer. An accepted brightness broadcast consumes the corresponding display update, leaving queued mode work intact. RF registration flags are shared between RF pipes only. SPI still tracks each port separately.

In the KeyHoarder RF model (`Release::LatchedLoss`), a connection requests a matrix rescan and leaves the idle clock alone. While asleep, the controller suppresses brightness broadcasts because even zero brightness wakes the scanner. The returning hand receives a sleep request after its lighting data. A real input cancels pending sleep and restores lighting. The [restart tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/sleep.rs) check each hand during idle and again during sleep.

[Emulated USB tests](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/lighting.rs) verified blanking at 1,001 ms and one empty command 4 per available hand at 2,002 ms with both limits set to one second. RF and SPI now consume sleep changes independently. A blocked brightness frame delayed one sleep request until a key cancelled it. Both assignments preserved the wake key and restored brightness and mode. A duplicate handshake after expiry lit both hands and blanked again on the following tick. Only fresh registration granted another full interval. These tests inject key samples and cannot establish physical wake behaviour.

## Sleep already in the RF queue

In [six queue replays](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/lighting.rs) one gateway submitted command 4 and the other had zero free bytes. An incoming key woke the keyboard with a Focus scan interval edit behind the blocked sleep. Stock and OnDetach still submitted sleep before the edit. LatchedLoss cancelled the empty sleep at the queue head before submission and delivered the edit, brightness and mode in order. Lighting only queues on an empty pipe, so cancelling that head requires no search. [Ring tests](../crates/dygma-protocol/tests/rf.rs) exercised every head position at capacity. A frame already handed to the gateway cannot be withdrawn. A wired wake must reach RF service before the next submission to cancel it.

## Docked Bluetooth replay

When the Neuron is docked, the [stock BLE model](https://github.com/Dygmalab/DefyCommunications/blob/55bbaa79a6f3451552faf760aeeae766f1cb07c7/src/device/neuron/defyN2/com_models/Communication_model_ble.cpp#L82-L147) allows both hands on a single SPI port. The docked half routes messages for the other half. The Neuron uses Bluetooth towards the computer or phone. The [stock side driver](https://github.com/Dygmalab/DefyCommunications/blob/55bbaa79a6f3451552faf760aeeae766f1cb07c7/src/device/neuron/defyN2/CommunicationsN2_side.cpp#L47-L66) keeps its RF gateway and Bluetooth modes mutually exclusive.

The [replay](../firmware/dygma/defy/neuron-wireless/tests/passkey/dock.rs) supplies one SPI link. The [controller](../crates/dygma-split-link/src/dock.rs) probes as device 8 on an accepted read, validates packet CRCs and keeps independent state for devices 9 and 10. The [bridge](../firmware/dygma/defy/neuron-wireless/src/bridge/dock.rs) forwards key rows through the pairing keypad and keyboard engine. A simulated encrypted HID session checks press and release reports. The replay supplies the encryption state. It never contacts a Bluetooth host.

In the [scanner replay](../firmware/dygma/defy/rp2040/src/dock.rs), the first device 8 probe selects the host role and opens the opposite hand’s pipe. The test compares the setup and read requests with the [stock replay](defy-power.md#returning-to-an-enabled-radio). Reads require a matching link event followed by a data event. A full send queue preserves the request. Disconnect or reset invalidates it. Each accepted read reserves room for a full 64 byte reply plus a partial packet. The scanner validates the pipe, sender and checksum before converting RF device 3 or 4 to SPI device 9 or 10. It retains complete packets until the output accepts them. A disconnect clears partial packets and drains an outstanding reply before permitting a new operation.

The docked scanner probes the other half as radio device 6. On a valid command 2 it notifies the Neuron before sending the radio confirmation. The Neuron accepts a late notification for the other side while the first side is connected. The relay consumes the Neuron’s empty acknowledgement locally. A remote command 1 during a session queues a disconnect for that hand before probing again. This explicit disconnect is a KeyHoarder choice to release stale keys and refresh lighting.

The relay serialises radio reads and writes. Status 2 leaves the original deadline intact. Status 0 advances a write. Rejection or timeout stops the session until setup is repeated. Only an acknowledged probe without a peer response is retried after 100 ms. The scanner exposes the next deadline for the event loop. These timings and recovery choices are unverified on hardware.

The replay feeds both hands through 12 split points each, including a blocked SPI output. Each press and release produces one Bluetooth report. A remote battery level at 248 ms leaves the key timeout at 249 ms. During passkey entry the remote scanner model uses RF packets for keys and receives the Neuron's lights through the reverse route. The test feeds the first probe to the local scanner and radio setup, brings up the radio pipe at 150 ms, runs the remote handshake and restarts the remote scanner at 600 ms before entering the code. It supplies radio events and coprocessor acknowledgements. It uses standard five byte key reports, without negotiating the compact session extension.

The [scanner model](../firmware/dygma/defy/rp2040/src/dock.rs) uses the scanner debounce and light routines. It waits for acceptance before advancing a pending packet. Held keys refresh every 16 ms, release repeats once after 3 ms and idle reports use 250 ms. The controller disconnects a held hand after 50 ms without a key report. A battery update cannot keep a held key alive. These are proposed timings for our relay. Stock timing and battery cost remain unmeasured.

The [event driven selector](../crates/dygma-connection/src/lib.rs) requires confirmed absence of USB power for automatic Bluetooth. An unknown reading waits. A cold boot matrix covers 300 combinations of USB power, connectors and battery states. Only a single connector with power absent and neither half charging or externally powered selects Bluetooth. The passkey test follows that decision with simulated advertising and a new relay session. The [experimental Neuron startup](../firmware/dygma/defy/neuron-wireless/src/radio_trial/dock.rs) uses the same automatic Bluetooth eligibility check with a fresh timer when the socket changes. It samples P0.28 and P0.29 every 10 ms until one socket is stable and USB power is absent. This assumes a high input identifies a connected half. Battery status starts at zero because the Neuron has no scanner telemetry before the first probe. Neither assumption has been verified on the dock. A USB powered boot skips this wait.

The selected socket serves both hands. A 1 ms timer services the relay during outstanding transfers. Every 10 ms the controller checks USB power, using S140 service 0x50 when the stack owns POWER. Power returning or a failed power query stops the relay and requests exit through the slot menu and session cancellation signals. This lets the existing save and stack shutdown code finish before the controller resets. The stalled socket is never reused. Host tests cover the probe, a stalled exchange and the exit signals. The ARM guest runs the power query against a simulated S140 interface. Six cases check USB absent and present with the stack on or off, and errors from each service. Two more inject USB return during passkey collection and a saved connection. Both check that the stack stops, the occupied slots stay unchanged and the menu exits. The guest does not test physical USB enumeration.

The dock scanner model queues a disconnect when its radio loses a confirmed hand or one awaiting confirmation. It retains this message across repeated loss events and blocked cable transfers. A new handshake waits until the cable accepts it. The two orientation tests hold keys on both hands, block one transfer, then see only the lost hand release on the first available transfer. The 50 ms expiry still covers silent loss.

The [Cortex M0 guest](../firmware/dygma/defy/rp2040/layout/dock.rs) exercises the [scanner scheduler](../firmware/dygma/defy/rp2040/src/dock.rs) in QEMU on the microbit machine with Thumb v6M instructions. Both dock orientations run at zero and across timer wrap. A single scanner keeps its local matrix active while the remote hand connects twice. The scheduler alternates cable slots between hands, prioritises a lost hand's release and keeps the debounce and reply deadlines running while the output queue is full.

The [SPI driver](../firmware/dygma/defy/rp2040/src/coprocessor/spi.rs) distinguishes a dropped grant or expired unsent operation from a missing reply after transmission. An unsent probe, confirmation or read can be offered again. A dropped lighting write releases the remote hand and requests a fresh handshake. Once transmission is uncertain, a late acknowledgement cannot reconnect the peer. The guest checks a valid radio restart followed by a fresh setup, a malformed restart, a busy cable grant, continued local typing and recovery across timer wrap.

The [board driver](../firmware/dygma/defy/rp2040/src/board/dock.rs) waits for a valid device 8 probe before starting radio setup. The board test supplies a simulated Neuron, RP2040 registers and coprocessor replies. Each orientation delivered a local press and release, 40% from a scripted 3,800 mV sample and a filtered status of 1. A separate [end to end test](../firmware/dygma/defy/neuron-wireless/tests/passkey/dock.rs) exercises full duplex cable transactions with delayed radio responses and two cable stalls. The encrypted Bluetooth model received each local and remote key edge once, including overlapping holds. Neither simulation measures actual transfer timing.

The combined scanner switches from RF when a paired half receives a valid device 8 probe. It disables the old role before enabling the new one. Two missed transactions leave the dock session intact. Three consecutive failures return it to RF. The [board test](../firmware/dygma/defy/rp2040/src/board/tests/shared/pairing/sleep/wireless.rs) checks both hands with a key released during removal or held through reconnection. It uses simulated peripherals.

A press at 110 ms used to disappear when the cable missed its replies at 114 and 115 ms. The scanner now retains queued input and unsent reports across those faults. If delivery is uncertain, the scanner retries a valid key matrix snapshot before sending later changes. A duplicate snapshot leaves the held keys unchanged. One off commands still stop after an uncertain transmission. The Neuron now signals an error when the dock rejects a packet instead of acknowledging a corrupt report. Three consecutive failures still trigger RF handover.

The board test sweeps 11 press times, two release times and both hands. Previously a missing press at 267 ms reached Bluetooth at 283 ms. The [Bluetooth replay](../firmware/dygma/defy/neuron-wireless/tests/passkey/dock.rs) now tests a lost grant, lost data, a bad checksum and a lost confirmation. Across 114 cases covering both orientations, overlapping keys, Ctrl, momentary layer changes and two seven millisecond taps, each expected transition arrived once within one simulated millisecond of the reference time. The model does not establish physical radio latency.

If a hand disconnects, restarts its handshake or stops refreshing held keys for 50 ms, the Neuron releases that hand. When it rejoins, only positions held at the interruption wait for a reported release. The other positions work immediately. A release and new press entirely inside the outage cannot be distinguished from a continuous hold. In that case, lift the key and press it again.

Before this change, Ctrl went down at 120 ms, up on a handshake at 122 ms and down again at 172 ms without a new physical press. The [rejoin tests](../firmware/dygma/defy/neuron-wireless/tests/passkey/dock.rs) check Ctrl and a momentary layer on both hands through three types of interruption. A separate 100 ms cable stall released both hands without replaying either on return. A subsequent shortcut worked normally. The [matrix test](../crates/dygma-split-link/tests/matrix.rs) exercises all 80 report bits independently across timer wrap. These include unused switch positions.

The [current combined scanner](#docked-configuration-check) occupies 13 pages with 47,252 code bytes and 2,864 bytes of static RAM. Stack records total 15,556 bytes against a 16,384 byte reservation. This is a build check, not a measured stack high water mark.

After the monitor and dock checks below, run these from the repository root with the local stock fixtures.

```sh
layout=firmware/dygma/defy/rp2040/layout
work=target/scratch/dock-recovery-check/clock-build
cargo test --locked -p defy-half --features dock-budget,mixed-budget --lib automatic_dock_and_return
uv run "$layout/monitor.py" "$work" target/scratch/scanner-budget/clock-build/scanner.uf2 --dock
cargo xtask scanner-budget --dock-catalogue
DEFY_DOCK_IMAGE="$PWD/$work/scanner.dock" cargo test --locked --release -p defy-half-loader --features rescue,host --test recovery interrupted_larger_images_return_to_stock -- --ignored --nocapture
```

The ARM replay covered 257 partial seal lengths and 66 cold wired fallback cases. The [host recovery test](../crates/defy-half-loader/tests/recovery.rs) used the sealed bytes. The catalogue command uses a separate scratch build with a disabled entry point. It combines the six page battery fixture and the 13 page dock scanner with stock and wired returns. It checks all 81 digest entries in the linked controller, then exercises transfers on ARM and interruptions on the host. The previous wired recovery measurement used 119,968 bytes of flash with 27,488 spare and 48,112 bytes of static RAM. All 24 ARM cases passed. Each simulated hand recovered from 428 interrupted installs, 442 interrupted stock returns and 442 interrupted wired returns. The full stock replay also tested 1,834 interruptions per hand. The [temporary recovery controller](neuron-flash.md#dock-scanner-recovery) supports 13 pages. The ordinary installer still allows four. No combined scanner is approved for installation. The [electrical and recovery checks](defy-power.md#pins-and-remaining-checks) remain open.

The earlier offline dock image `a090ca9e` ended at `0x57958` exclusive. Its recovery check stopped at `0x58000`. Use the [combined check](#docked-configuration-check) below for the larger controller.

Run the scanner guest alone with `cargo xtask scanner-budget --dock`. The following checks include the Neuron.

```sh
cargo test --locked -p dygma-neuron-wireless --features radio-trial --test passkey dock::
cargo xtask scanner-budget --monitor
cargo xtask trial --dock-check
cargo xtask trial --dock-recovery-check
```

The first command exercises dock discovery, slot selection, passkey entry, lighting, typing, bad frames, independent timeouts and reconnection. The second uses ARM scanner code with simulated RF and battery hardware. The third runs the scanner guest, builds the Neuron with `dock-runtime`, checks its application bytes against the loader input and runs the S140 guest. The fourth builds the combined image with Bluetooth configuration and rehearses clock startup and recovery. The optional `dock-replay` feature compiles the relay for the ARM targets without selecting it at boot. The tests supply the link between halves. The initial RF handshake, coprocessor write acknowledgements, startup without USB and physical docking still need verification.

### Docked configuration check

Run `cargo xtask trial --dock-config-check` for the combined RF, dock and Bluetooth configuration build. It checks the controller image, builds the sealed scanner and runs separate scanner and S140 simulations. It creates no installer.

On `08b4573e` the left dock produced a dark left half and red right half, later reversed. Cycling both switches and selecting desktop slot 1 did not produce a Bluetooth connection. No report survived removal from the dock. The initial failure remains unexplained.

Trial `c578c862` sends host status `01 01 00 00` to both relay peers, as in the [released handler replay](../qemu/connection-guest/src/broadcast.rs). Seven dock tests reproduced the missing Bluetooth flag before the fix. The SPI interrupt can now acknowledge incoming writes for up to 25 ms after arming. Reads still require the relay to choose the next packet. The dock menu allows 180 seconds for selection. USB powered selection keeps its 30 second timeout. After a timeout the controller restarts and skips dock detection on the result boot.

On 24 December the loader verified `c578c862` and acknowledged start. USB returned after a cable cycle. Wired typing and both RF links worked. With the Neuron docked, the owner saw the left half dark, then the right. No desktop slot 1 connection was observed. The Neuron left USB at 19:40:51 AWST and returned at 19:42:11, too early for the 180 second menu timeout to explain the symptom. The result query returned Busy. Both stock halves resumed RF typing at 100% reported charge and the settings still matched all 2,324 bytes.

The previous combined trial `0867b770` enabled `dock-trace`. It waits for one stable connector for more than 500 ms with USB power absent. If that fails for five seconds and radio preflight succeeds, the Neuron sends a nonconnectable ten second advertisement named `Defy DpXX`. If the saved slot menu times out after 15 seconds, it sends `Defy Dpsm` instead. The trace replaces the long menu timeout only for this diagnostic. The controller restarts afterwards. These broadcasts contain no key values, host records or settings.

* `p` is the connector mask at the time of the reading. P0.28 contributes one and P0.29 contributes two.
* `s` is the highest stage seen. Zero means no SPI transfer, one a transfer, two a prepared reply beyond the header, three incoming data beyond the header, four one recognised peer and five both peers. Discovery alone does not establish a completed handshake.
* `m` marks hands missing matrix reports at timeout. One marks left, two right, three both and zero neither.

Start a Bluetooth LE scan before docking. No observed broadcast is inconclusive. A missing power supply, an early startup failure, failed radio preflight or host filtering can all prevent observation.

The docked controller reads the saved hosts after checking the loader and page boundaries. Up to `ba1899e0`, choosing an empty slot or requesting removal returns to the menu, so pair hosts on USB first. Neuron `99d656ef` [allows both in the dock](defy-handover.md#slot-menu-while-docked). Reconnecting does not update the stored slot or subscription data. The authenticated Configurator can read settings and make temporary edits. Save reports disabled. Flash operations retain the USB power checks.

The 24 December controller `aa6a018b` uses 179,552 application bytes. The measured main frame and nested settings load use 26,016 of 39,108 available stack bytes. This static check excludes interrupt usage and is not a physical stack measurement. Returning to a shorter image needs an erase through `0x5a000` exclusive. The earlier dock recovery rehearsal did not cover those last two pages.

After the 105 second desktop scan on `0867b770` no dock advertisement was observed. Back on computer USB, both RF links reported 100% and no disconnects. There were 114 read errors on each link, unchanged on a second sample, and no send errors. All 2,324 settings bytes matched. The result query returned Busy.

The temporary diagnostic `61340369` used `dock-power-trace`. On a boot with no pending radio request or result it samples power and both connector inputs after 600 ms. Following radio preflight it advertises `Defy Pabc` for three seconds without accepting connections. The three bits in order are VBUS detection, P0.28 and P0.29. A one indicates a high reading. The controller restarts with the result in RAM and resumes normal USB or dock selection. This adds startup latency even on USB. A VBUS reading does not prove that a computer enumerated the Neuron. The diagnostic does not change flash permissions.

On 24 December a desktop scan on the paired address saw `Defy P111` on USB with both cables. In the timed check USB detached at 20:54:13 AWST. The scan received `Defy P101` at 20:54:20 while docked and `Defy P100` at 20:55:14 on return to computer USB without half cables. USB enumerated at 20:55:17. All 2,324 settings bytes matched. This board asserts VBUS in both positions. Waiting for VBUS to disappear prevents dock entry. The old runtime would also exit the dock as soon as it saw power.

The physical return from diagnostic `61340369` to `0867b770` passed the application CRC check. USB and both cable links returned. The settings record matched all 2,324 bytes before the powered dock trial.

The powered dock build `3ab1fbb8` passed the loader CRC and start checks. USB returned after a manual power cycle with both halves cabled and switches off. Typing worked and all 2,324 settings bytes matched. During the requested right cable only test the host saw USB disappear without a slot 1 connection. This does not establish whether the Neuron restarted or entered dock mode. After recovery both cable links and all settings matched. The owner confirmed right hand typing after restarting with only the right cable and both switches off. Both RF links subsequently reported 100% on battery and the owner verified typing and layers. Docking produced no visible menu and no slot 1 HID during the 100 second watch. The owner returned to computer USB with both switches off. Both cables were active and all 2,324 settings bytes matched. Instrument the decision to enter dock mode separately from the relay handshake.

The `3ab1fbb8` trial checks for the observed P0.28 low and P0.29 high pattern during the first four seconds of USB startup. A continuous 1,500 ms is required. An online USB host or a recognised scanner on socket two cancels the check for that boot. RF and USB stop before a checked RAM request restarts the controller. The request is consumed once. The Neuron checks the connector inputs again after 100 ms and requires VBUS before using socket two for the Bluetooth relay. Loss of VBUS or a failed power read ends relay service. Docked settings and bonds remain protected against writes. A slow USB host with an unrecognised single scanner could mimic the dock. Test this case as well as normal USB, RF and dock startup.

Trial `ea8fd976` waits before sending the first wired scanner probe. The previous build could start a device 5 handshake, then disqualify itself from dock mode when a scanner connected. This is a possible cause, not a confirmed hardware trace. USB address assignment or configuration immediately permits wired probes, as does a reading with both cables present. Otherwise the trial samples the pins every 5 ms for up to four seconds. A continuous P101 reading for 1,500 ms requests the dock restart. The RF gateway runs during this wait. A host that has yet to assign an address after that interval can still look like a dock.

With both halves switched on and uncabled, move the Neuron from computer USB into the left dock. Leave the menu untouched for 30 seconds. The trial uses the 15 second menu timeout and the ten second `Defy Dpsm` broadcast described above. That broadcast proves the menu ran. The stage and missing hand fields help distinguish an idle link from a partial handshake. No broadcast is inconclusive. Check USB and both RF links after returning the Neuron. Test saved slot 1 separately.

The `15b28551` trial delays RF until the USB and connector check permits ordinary operation. The hostless replay hands off at 1,500 ms without starting the gateway. No radio shutdown is required. The dock path uses two separate checked RAM requests. The first starts a ten second nonconnectable `Defy DpXX` broadcast after a 100 ms pin sample. The second rechecks the pins and enters the existing Bluetooth relay. The short menu and its timeout broadcast remain diagnostic only. The extra restart isolates the diagnostic Bluetooth stack from the relay.

Start scanning before docking and leave the keyboard untouched for 45 seconds. A fresh `Defy D2XX` confirms that startup chose the dock and observed the expected connector after restart. A subsequent `Defy Dpsm` confirms the menu timed out and gives the relay stage and missing hands. A cached name alone proves neither. Return to computer USB and check both RF links. No broadcast is inconclusive.

The combined dock trial uses size optimisation for the split link and connection crates. Its 179,880 byte payload leaves 344 bytes in the same 44 pages. The measured controller frames use 26,024 of 38,884 stack bytes, excluding interrupts. Recovery covered 1,450 interrupted installs, 1,452 returns to `ea8fd976` and 1,211 stock rollbacks with both blank and saved settings. All 8,226 states per erase limit passed in simulation. After physical confirmation, the Neuron CRC, automatic USB return, both cables and 2,324 settings bytes passed. Neither scanner changed. Wired and RF typing worked. Both halves showed the blue menu in the left dock. On the paired address the scan saw `Defy D2XX` at 21:49:13 AWST and `Defy D252` at 21:49:39. Both peers were detected, but right columns were absent at timeout. USB returned at 21:50:27 and the settings matched.

Run `cargo xtask trial --dock-recovery-check` with the historical loader fixtures and the archived `0181bdfc` build at `target/trial-candidate/1aa4363b67ab22146fe89a1b1b5de6949972614a61a7bb23e84f654636710ab7/neuron-wireless.elf`. The test checks the extracted application digest before using it. The [guarded Neuron installer](neuron-flash.md#combined-neuron-trial) recognises this controller and its return path. Both scanners remain separate.

For the powered dock trial, at both erase limits the Neuron loader replay covered 1,448 interrupted installs, 1,451 returns to dock trace build `0867b770` and 1,211 stock rollbacks with both blank and patterned storage. All 16,440 states recovered to stock. The test compared flash from byte four onwards, including the pairing and settings pages. It stops before stock firmware runs. It cannot establish which records stock will keep after boot.

For `ea8fd976` each erase limit covered 1,452 interrupted installs, 1,448 returns to `3ab1fbb8` and 1,211 stock rollbacks, each with blank and patterned storage. All 8,222 states per limit passed. The live Neuron accepted the CRC and start, returned to USB automatically and reported both cable links. All 2,324 settings bytes matched. Wired and RF typing passed. The owner saw no dock menu and the 110 second scan saw no diagnostic on the paired address. Back on USB both RF links reported 100%, all settings matched and the radio status query returned Busy. Next, instrument startup before RF initialisation to distinguish an early failure from a missing relay handshake.

The combined build produced a 51,968 byte scanner with SHA256 `464246b9e72bd96b002a5d60b7116e09f7012679332b5a32c4ff2e0462bad539`. Use the same `XTASK_JOB` for the monitor, recovery and catalogue commands. With a named job, replace `target/scratch` in the examples with `target/xtask/jobs/$XTASK_JOB/scratch`. The catalogue reads both inputs from that job. The [desktop preview](neuron-flash.md#dock-scanner-recovery) checks the current packages only.

Both catalogue inputs matched their source builds byte for byte. The combined catalogue passed 24 ARM cases. Each simulated half recovered from 432 interrupted installs, 442 interrupted stock returns and 442 interrupted wired returns. The separate full stock test recovered 1,834 interrupted restores per half. The recovery controller used 121,232 bytes of flash and 48,112 bytes of static RAM. The dock and mixed scanners each passed 66 [cold wired fallback cases](defy-power.md#radio-reply-faults). No physical radio, battery or dock tests ran.

### Physical wireless acceptance

Before installing custom wireless scanners, establish [radio power, isolation, timing and recovery](defy-power.md#pins-and-remaining-checks) for both halves. Use compatible scanners and a controller with the corresponding runtime enabled. Preserve the working cabled setup until those checks pass.

| Mode | Setup | Verify |
| --- | --- | --- |
| RF | Neuron on computer USB, both halves on battery | Both hands type once per tap, a cross hand layer hold releases, both levels and colours update, either half can leave and rejoin without restarting the other |
| Docked Bluetooth | Neuron in left dock with no computer USB, both halves on battery | Select a saved slot, confirm typing on that host, repeat with a second host, check both strips, sleep and wake, right hand loss and reconnection |
| Return | Restore the cabled setup | Check typing, saved host slots, settings and both scanner links after a power cycle |

### Stock scanner RF test

Run `cargo flash-neuron --battery --device /dev/hidrawN` on the configuration interface with other keyboard clients closed. This reads one telemetry snapshot. Devices 1 and 2 use cable, 3 and 4 use RF, and 9 and 10 use the dock relay. After disconnecting a cable wait for the wireless device number before testing. A status of 2 means full. With the switches off both stock scanners reported 1% alongside full. The Configurator shows Full in that case. The command retains both readings for diagnosis.

On 24 December the stock 2.6.0 right half typed over RF alongside the wired KeyHoarder left. Device 4 reported 100% and status 0. The owner confirmed layer changes and colours. With both stock scanners unplugged the combined Neuron `79e8f0ad` reported receive error 1 on pipe index zero, including after a cold start. Both halves showed red. Error 1 also occurs during an offline gateway read in the emulator. The report cannot distinguish a read from a send failure.

The first [continuous session](../firmware/dygma/defy/neuron-wireless/src/rf_session.rs) fix treated error 1 as link loss on that hand only. Timed diagnostics still report it.

On Neuron `e50dcf1d` the owner confirmed both mixed configurations. Either stock scanner typed wirelessly with its partner cabled. With both cables removed, restarting the Neuron restored left typing with the right turned off. When the right joined, only two of 120 snapshots across the transition showed both RF routes. Each reported 100% separately. Normal colours alone do not establish a working keyboard link.

The USB timing trial `b78a842f` requested constant latency before starting continuous RF on USB power. Both cable links expired normally when unplugged. Neither wireless link stayed active, even after restarting the Neuron with both unplugged. Colours returned briefly without typing. Both hands worked after reconnecting the cables. The next build removes the extra power request.

Later builds [removed](#removed-diagnostics) this. On the RF diagnostics build, `cargo flash-neuron --half-links --device /dev/hidrawN` includes four counters for each hand, independent of the cable socket order. These count gateway connect and disconnect callbacks, failed receive operations including the size query, and failed transmissions including the space query. Each wraps at 65,536 and resets on Neuron restart. A full queue with no failed call is not a send error. Compare with `--battery` to distinguish gateway connections from completed scanner handshakes. Neither command collects key data.

With diagnostics `09c117f5`, the first wired baseline held at 14 read errors per hand for 100 samples. After USB returned and both cables were removed the counts rose together to 1,373 per hand. Both reported one gateway connection, no disconnects and no send errors. Reconnecting the left cable restored right RF at 100%. The counters cannot identify which underlying radio operation made the gateway unavailable.

The retry trial keeps the handshake when the gateway returns 1 briefly. A continuous stall clears that hand after 32 ms since the last successful exchange. A disconnect callback still latches the loss immediately. A rejected send retains the queued packet. The [USB replay](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/timed.rs) reproduces the failure with two simultaneous 14 ms gaps during Ctrl+P. After the change, HID reports match the uninterrupted replay. A 100 ms error on one side releases only that hand, then both battery readings recover.

On Neuron `08b4573e` the owner confirmed both halves worked with both cables out. All 100 snapshots over 69 seconds showed left RF 3 and right RF 4, both at 100% on battery. Each gateway reported one connection, zero disconnects and zero send errors. Read errors rose from 161 to 250 per hand. All 2,324 settings bytes matched over USB with both scanners wireless. This test did not measure latency.

The owner then tested each hand alone and restarted both halves together. Both rejoined. After six seconds without computer USB the Neuron started with both halves on RF, one connection each, 103 read errors per side and no disconnects or send errors. Both hands typed and layer colours returned. All 2,324 settings bytes matched. With only the left cable attached and both switches off, four readings showed P0.28 high and P0.29 low. This confirms the cable mapping for that arrangement only.

## Continuous RF over USB

The [offline controller build](neuron-flash.md#continuous-rf-controller-check) opts into `rf-controller`. With USB power and no pending radio request, a fresh boot checks the radio resources and starts the gateway alongside both cable links and the full USB interface. A Bluetooth request takes effect on a separate boot. Returning from Bluetooth allows RF again. An RF result selects a wired boot so a failed start cannot cause a restart loop. This does not implement Bluetooth with the Neuron docked and USB absent.

The [host replay](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/timed.rs) held a key from 9,999 to 10,010 ms, received a change event with 63% left and 76% right, queried both readings and set wireless key brightness to 82. A second test armed the coordinated scanner update over USB and simulated the top left key on the cabled left half. The RF gateway stopped and completed 50 shutdown polls before the controller handed control to the updater. Power loss, transfer, lighting and shutdown failures retain their error codes.

The [paired scanner replay](../firmware/dygma/defy/rp2040/src/board/tests/usb/timed.rs) ran both ARM images against the host controller for 10,200 ms with three reply schedules. The final key stayed down across ten seconds and released after the physical switch opened at 10,100 ms. At 10,180 ms both simulated levels still read 51% and 64%. The emulator supplies the radio and voltages. Actual link timing, power and sensor accuracy still require [board checks](defy-power.md#pins-and-remaining-checks).

## Gateway callback lifetime and PPI ownership

The [QEMU callback guest](../qemu/connection-guest/src/callbacks.rs) uses the pinned RFHDEV table before the other guest stubs are installed. The [vendor configuration](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/rf_host_device/rf_host_device_api.c) supplies two clock callbacks, PPI allocation, a null sleep hook and milliseconds. The released function at 0x27420 copied five words to 0x20007AA8 through 0x20007ABB. All 32 combinations of absent and present callbacks worked after overwriting the source, with guard words unchanged. The source structure can expire after registration. Callback code and referenced state must remain valid. No physical clock was started.

At 0x27694 the release requests **three consecutive single byte outputs** from the allocator. Use a byte pointer and return zero for success. Do not write a word through this pointer. For all 6,840 ordered triples of distinct channels 0 through 19, the first two bits shared a mask at 0x20007A80 and the third used 0x20007A84. The six words at 0x20007A88 held three event endpoint addresses then three task endpoint addresses. QEMU checked the computed addresses in RAM without touching the peripheral.

An allocation failure at any position stopped further calls and left the previous masks and pointers intact. The caller at 0x27E08 ignores that failure. With five subsequent operations and their cleanup stubbed, 24 combinations showed success whenever those five returned success, including all three allocation failure positions. This does not prove a real radio can run in that state. Reserve all three exclusive resources before entry and verify callback completion separately. Do not rely on the gateway return code or share channels with an enabled SoftDevice.

## RF resource preflight

[Reservation](../firmware/dygma/defy/neuron-wireless/src/rf_resources.rs) takes static Embassy tokens for RADIO, TIMER3, EGU5 and three configurable PPI channels on the nRF target. A successful finish retains those tokens. The host constructor checks the same channel constraints using simulated IDs. All 32,768 triples drawn from 0 through 31 admitted exactly the 6,840 distinct programmable triples. Five gateway results crossed with zero through seven allocation requests accepted only three requests followed by success. Invoke allocate only with a valid output location and write its single byte immediately. Any failure after gateway entry must prevent further use until reset.

This is a compile checked ownership model. It is not called from startup. Peripheral tokens alone cannot guarantee S140 is disabled, prevent raw register access, arbitrate the HF clock with USB or establish safe interrupt forwarding.

## Gateway poll and shutdown

The [poll guest](../qemu/connection-guest/src/poll.rs) runs release enable, disable, poll and pipe open at 0x28428, 0x27450, 0x28378 and 0x273E4. Lower radio startup, stop and driver operations use guest stubs. The [stock loop](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/CommunicationsN2.cpp#L148-L153) polls before servicing both pipes.

* A failed start leaves the host inactive. Successful enable enters state 1. Repeated enable and immediate disable return 1. The first poll enters state 2 and services the driver once. Further running polls each invoke service once.
* Disable from state 2 enters state 3. The next poll requests driver stop once. Across 1,056 combinations of 1 through 32 running polls and 0 through 32 extra waiting polls, the driver closed on the first poll after its busy flag cleared. One further poll returned the host to state 0. This does not permit enabling S140 without reset.
* Opening a pipe checks the engine state separately. Across seven phases, all byte IDs and four driver results, IDs 1 through 7 reached the driver exactly while the engine was running. That includes immediately after enable and after disable before the next poll. Other IDs and phases returned 1. The Rust integration opens only IDs 1 and 2.

The [timed session](../firmware/dygma/defy/neuron-wireless/src/rf_session.rs) owns the pair with latched disconnects. The [Neuron gateway](../firmware/dygma/defy/neuron-wireless/src/rf_host.rs) supplies radio packets and link changes. Each turn polls the gateway, services both pipes, advances host selection and queues lighting after up to fifteen extra battery samples per side. When lighting enters a queue, the Neuron attempts transmission before the next millisecond delay without reading another radio packet. A busy transmitter retains the packet for retry. In the [paired replay](defy-power.md), the largest gap between layer colour changes fell from 3.631 ms to 2.631 ms with a cabled left hand and wireless right hand. With both hands on RF the largest gap was 32 µs. A reset request ends normal service. The [mixed transport tests](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/mixed.rs) verify release of RF keys, preservation of cabled holds and removal of queued input before a dock reset. The temporary Neuron build selects this loop with `rf-typing-trial`.

On exit the session disconnects both RF pipes. USB continues to send releases during the 50 shutdown polls, including the delay after a failed disable. [Radio::stop](../crates/dygma-rf-gateway/src/radio.rs) consumes the radio, polls once before disable and starts the driver stop immediately. The returned handle permits only polling. The caller must keep servicing it and retain peripheral ownership until reset. A failed disable also requires reset. Another 1,089 QEMU trials covered zero through 32 previous service calls and zero through 32 extra busy turns. Each accepted stop closed the driver once and none restarted it. This does not enable BLE or measure real radio shutdown.

## Paired RF backlogs

The [release guest](../qemu/connection-guest/src/pipe.rs) ran both ComRfPipe instances with synthetic 128 byte rings. Each ring started with eleven key packets including a final release. One receive queue already held 127 battery levels. Across all 128 starting positions and both blocked hands, 5,632 key packets retained order. A full queue delayed consumption of the first frame by one poll. With one queue read per poll, the queued telemetry delayed the first key by 127 polls. The last release arrived on poll 138 compared with poll 11 on the other hand.

The same guest then filled all 127 usable bytes of each ring with thirteen [negotiated key reports](defy-power.md#losing-the-final-release). Five ordinary frames took 11 bytes each, four tagged presses took 12 each and four compact releases took six each. The last three were consecutive releases. Across all starting positions and either blocked hand, the stock pipe preserved all 6,656 frames in order, including the CRC and payload length. This exercises the stock frame transport only. Stock firmware does not negotiate the custom key format.

[USB replay](../firmware/dygma/defy/neuron-wireless/tests/usb/rf.rs) reproduced both release positions with Ctrl and P held. When HID writes resumed it reported only the surviving hold followed by all keys up. Ring size and backlog are synthetic. Counts measure polling turns and cannot establish elapsed latency.

### Key reports behind battery readings

The [Rust RF model](../crates/usb-composite/src/rf.rs) reproduced a modifier arriving after a key had already been released on the other hand. A queued battery reading delayed dispatch by one turn per sample. A complete negotiated key report can now pass a queue containing only correctly addressed, complete battery samples of the expected lengths. A full queue needs one slot to become available. A previous key, handshake, partial frame, unknown command or [idle status](defy-power.md#idle-matrix-in-the-status-report) preserves arrival order. The check examines at most 126 queued packets without allocating another queue.

The [paired half tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/backlog.rs) cover 432 combinations of hand, queue placement, edge time, coprocessor speed and USB blocking. All six transitions arrived in order within 4 to 5 simulated ms or when USB resumed. Each filled queue delivered all 127 callbacks. In a separate loss case, the queue delayed the idle report to 1,127 ms. The next press at 1,050 ms waited until 1,128 ms to preserve ordering. Actual latency and CPU cost remain unmeasured.

## Bounded telemetry drain

After both ordinary callbacks, [optional host replay](../crates/usb-composite/src/rf.rs) can drain up to fifteen additional battery samples per hand. It stops before any other command, malformed or misdirected sample, cable registration or interrupted handshake. The default path is unchanged. The [USB tests](../firmware/dygma/defy/neuron-wireless/tests/usb/rf.rs) check both release orders with blocked HID and the asymmetric battery filter. Batching advances sample visibility and may change which status or refresh the selector sees.

The [ARM benchmark](../tools/xtask/src/connection.rs) measures only the extra queue work across both pipes. It uses MPS2 AN386 with icount shift 3 and SysTick, 127 starting positions and both single byte sample types. Results are synthetic guest ticks including loop overhead. They exclude ordinary dispatch, selector work, interrupts and physical radio timing.

| Extra samples per hand | Last queued release poll | Other release poll | Mean ticks | Peak ticks |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 138 | 11 | 9 | 10 |
| 1 | 75 | 11 | 71 | 72 |
| 3 | 43 | 11 | 182 | 186 |
| 7 | 27 | 11 | 405 | 417 |
| 15 | 19 | 11 | 851 | 877 |

## Decoded RF queue

[OwnedPacket](../crates/dygma-protocol/src/lib.rs) retains the command, device, length, continuation and up to 28 payload bytes. Only the validated gateway callback inserts packets. The [split frame test](../crates/dygma-protocol/tests/rf.rs) compares reencoded bytes for all supported lengths, continuation flags, splits and hand IDs. Bad wire checksums still fail before insertion. The receive array saves 127 bytes per hand before alignment.

Repeating the [same benchmark](#bounded-telemetry-drain) twice gave identical results. The baseline at 1d6a1c1 regenerated a checksum before storage and checked the stored copy on every read. The decoded queue checks the original wire checksum once. This also removes detection of corruption inside the queue after insertion.

| Extra samples per hand | Mean ticks | Peak ticks | Previous peak |
| ---: | ---: | ---: | ---: |
| 0 | 8 | 9 | 10 |
| 1 | 29 | 30 | 72 |
| 3 | 62 | 67 | 186 |
| 7 | 128 | 142 | 417 |
| 15 | 260 | 292 | 877 |

Seven extra samples is a candidate for mixed traffic. Increasing to fifteen saved eight more polls at the cost of another 150 peak guest ticks. Keep batching optional until simultaneous SPI and USB timing is measured.

## ARM RF and USB replay

The opt in rf-replay feature builds the simulated pair, mixed input and side edits for Thumb. It never calls the gateway or registers a radio interrupt. The pair now uses four brightness values and the shared display enable state. Removing its duplicate lighting object shrank the host pair from 18,008 to 16,152 bytes. The Thumb pair is 16,248 bytes.

Run `cargo xtask connection --replay plain --trace-stack` in the development shell. The [ARM guest](../qemu/replay-guests/examples/rf-replay.rs) sets Ctrl and P explicitly at positions 64 and 29, connects both pipes, holds the shortcut and blocks keyboard reports. The simulated configuration interface writes and reads back a 448 byte macro slice. The guest verifies all nine reply frames and both full keyboard reports after unblocking. In each of eight cases a single release follows 127 battery samples on one hand and the other hand releases immediately. Extra budgets of zero, three, seven and fifteen delivered the delayed release on turns 128, 33, 17 and 9 respectively. The other release stayed on turn one.

The lowest sampled SP was 0x20011e28 with 57,816 bytes of stack and 34,116 bytes spare above static data. This guest places events and USB futures on the stack. It uses simulated RF and USB, a wired bridge with no connected halves and no live interrupt traffic. This margin cannot be transferred directly to the deployed executor.

## ARM RF with a RAM journal

Use `cargo xtask connection --replay journal --trace-stack` to add the disposable [settings journal](history/focus-storage.md) and trace the stack. Each run starts with factory defaults in RAM, uses the external Focus runtime and advances the simulated storage clock past the save delay after the upload acknowledgement. Each USB poll permits at most one storage step. Both pipes receive battery samples while the last writes drain. All eight runs completed 68 simulated operations, retired staging and preserved all 2,048 uploaded bytes. The macro readback and both 30 byte HID releases are checked byte for byte.

In the first combined guest the lowest sampled SP was 0x20010DD8 with 61,992 stack bytes and **2,072 bytes spare**. The static runtime includes the writer and Focus, with both simulated flash images in RAM. A live device would have different storage, executor and interrupt costs. This result does not establish safe headroom.

## Interrupted ARM RF saves

With `cargo xtask connection --replay journal --trace-stack all` each submitted RAM operation is interrupted once before its completion callback. Both RF hands continue sending battery frames during readback and saving. Restart discards the volatile parser, pair and controller, opens the retained journal, reconnects both hands and accepts empty key matrices during repair. The cold Focus query verifies every macro byte and the terminator. Cuts 1 through 34 retained the factory table. Cuts 35 through 68 recovered the whole upload. No mixed table was accepted.

The first implementation could pass the data checks while the stack crossed the static boundary. Those runs were discarded. Separate frames for journal creation, event construction and USB service removed the overlap. The corrected trace covered eight complete uploads and all 68 cuts with lowest SP 0x20011198, 61,032 stack bytes and 3,032 bytes spare. TRACE_STACK=1 only traces the eight complete cases and cuts 34 and 35. Neither mode exercises real flash.

## Compact Focus replay

The [device window](memory.md#compact-focus-replies) fits the full help response. Table replies recycle consumed bytes before the next packet plus up to five extra decimal bytes could exceed the window. Host tests compare ten responses with complete replies at every packet size from 1 to 64 and at the window limit. They cancel a macro read at every USB packet boundary, reset during an incomplete upload and read back the original table with varying packet sizes.

The combined replay again recovered all 68 interrupted uploads at the same selection boundary. The compact guest reached SP 0x20011B88, using 58,488 stack bytes and leaving 12,120 bytes spare. Both static allocation and stack frames changed. In the separate 412 turn wired journal replay all instruction totals and both socket maxima matched the full buffer. Sampled stack use fell from 47,888 to 45,856 bytes and spare RAM rose from 16,176 to 24,752 bytes. These measurements apply to the QEMU guests.

Selecting desktop slot 1 on `15b28551` timed out. On the next attempt the owner tapped a right home row letter first. The scan saw `Defy D2XX` at 21:56:05 AWST and `Defy D252` at 21:56:31. The menu still timed out. This identifies a missing report at timeout but cannot tell us which earlier presses arrived. Both wired links and the original settings returned.

Trial `d81eaaa5` keeps the RF startup delay, removes the diagnostic broadcasts and gives the dock menu three minutes. A replay with two connected peers and only one sending key reports reproduced the stalled selection. In the dock a saved slot now requires an idle report, a single slot key press and a release from the reporting half. Losing that half cancels the press. The Bluetooth connection and typing stages can proceed after an idle report from one half. Authentication still uses the saved bond. Pairing and clearing slots remain unavailable in the dock. The ordinary USB powered menu still requires both halves.

For the hardware check, start with both halves on RF. Move the Neuron into the left dock, wait for blue and tap the second top key from the far left once. Check desktop slot 1, both hands, a layer hold across halves and the return to computer USB. Record any missing hand separately from the desktop connection.

Recovery passed 8,224 states per erase limit. Installed Neuron `d81eaaa5` after loader confirmation. The application CRC, automatic USB restart, both wired links and all 2,324 settings bytes matched. Neither stock scanner changed. The first wired snapshots showed 40 RF read errors per side, with no increase across samples. The archived installer printed the preceding trial names. Its image hash and CRC matched the saved slot build. The labels are corrected in source.

Wired and RF typing passed. Both RF readings were 100%. After USB removal the desktop saw no Bluetooth keyboard in 100 seconds. The read error counters reached 55 per side during the RF transition, with no send errors. A 40 second Bluetooth scan saw no fresh advertising event for the paired address. The stored name `Defy D252` came from the earlier diagnostic.

Both halves displayed the blue menu on `d81eaaa5`. The owner saw no reaction to slot 1. Both cabled links returned afterwards and the settings matched. The single hand fix alone did not resolve the issue.

Trial `8592dbe5` uses a 15 second menu timeout and a ten second diagnostic broadcast. In a fresh `Defy Dfsm` name, subtract ASCII A from the letter f to obtain the menu flags. Bit zero means both halves reported idle together. Bit one means a nonempty matrix was seen. Bit two means a saved slot press was recognised. Bit three means a hand went missing after both reported idle. The digit s is the highest relay stage and m is the missing hand mask at timeout. For example, A52 means both peers connected at some point, no press was seen and right reports were missing at timeout. C52 adds activity and G52 adds a recognised press. An authenticated connection can start without this timeout broadcast. No broadcast alone is inconclusive.

The two builds of `8592dbe5` matched all 180,112 bytes. Passed 8,228 simulated recovery states per erase limit. After confirmation the CRC and automatic restart passed. Both wired links returned with 75 RF read errors per hand and all 2,324 settings bytes matched.

At 22:15:24 AWST the paired address broadcast `Defy DP52`. The menu had seen both idle, a press, a slot selection and an interruption. Right reports were missing at timeout. The owner may have pressed twice. The flags cannot establish the order of the interruption and selection or count taps. Both halves showed the menu but no host connected. Both cables returned and all 2,324 settings bytes matched.

The `1aa25006` trial keeps the diagnostic. While the slot menu is open, an otherwise active scanner no longer loses its connection merely because a held key has not refreshed in 50 ms. The general peer timeout still applies. A one second press with battery traffic but no repeated key report reproduced a lost selection on the earlier implementation. Both sides passed the revised replay at 1, 49, 50, 51, 150 and 1,000 ms. A full second of silence still cancels the gesture. The 50 ms deadline remains for typing and passkey entry.

After physical confirmation the Neuron accepted `1aa25006` and restarted automatically. Both cables and all 2,324 settings bytes matched. RF read errors showed 100 per side on the first cabled snapshot.

Both RF links reported 100% battery. The owner saw the blue menu time out. The scan saw the desktop address without a fresh name. No Bluetooth keyboard connected. Both wired links returned, typing worked and all settings matched. The RF read error counters were 117 left and 215 right on battery, with no send errors. The cached DP52 name cannot prove the same gesture on this run. Next, distinguish link loss from a missed physical release using separate selecting hand and release flags, with a distinct broadcast prefix for each trial.

Trial `5f0b5a8e` starts the saved host reconnect on the first single slot press after idle. A key already held when the hand first reports cannot select a host. A second hand cannot finish the first hand's release. Host filtering, authentication and subscription restoration are unchanged. The typing gate requires an idle matrix including the selecting hand after authentication. Selecting an empty slot and clearing a pairing remain disabled in the dock. The USB powered menu still selects on release.

A fresh timeout broadcast uses `Defy Kfsm` to distinguish it from the cached D series. The activity flags, relay stage and missing hand mask use the same encoding. An accepted slot press now leaves the menu immediately, so a menu timeout can no longer include the selecting flag. Check desktop Bluetooth HID enumeration separately from the name and the RF battery readings.

Both 180,192 byte builds matched. After confirmation the Neuron CRC and automatic USB restart passed. Both wired links returned with 154 RF read errors each. All 2,324 settings bytes matched.

On 24 December the owner never saw the blue menu on `5f0b5a8e`. The Neuron left computer USB at 22:40:59 AWST. Fresh broadcasts KJ52 and KJ53 at 22:41:42 and 22:42:18 show idle reports followed by lost columns in two windows with no press. Linux registered Dygma Defy 1 over Bluetooth at 22:42:39, 22:43:08 and 22:43:54. The owner reported a few left keystrokes reaching the desktop and brief right layer colours. The connection dropped while docked.

The second session lasted approximately 38 seconds. A Bluetooth configuration read matched all 2,324 settings bytes. Both halves reported disconnected in battery snapshots during that session and the next. Back on USB both cables returned and all settings matched. No docked write was attempted.

The stock BLE model uses the shared SPI port for connection state. The earlier replay expired each peer after one second without its own packet, even with regular idle SPI polls. In a new replay both peers lost their first key report after five seconds of idle polls. The next trial counts a two byte FF FF poll for already connected idle peers. It cannot create a peer, refresh a held key or override an explicit disconnect. A remote half that loses power without a disconnect message might still appear online while the local half polls.

On 24 December the owner confirmed installation of Neuron `89d4966b`. The CRC, automatic restart and both cables passed. All 2,324 settings bytes matched. At 22:55:07 AWST Linux saw slot 1. Both relay peers reported 100% at 22:55:10, then unknown batteries four seconds later. Bluetooth disappeared at 22:55:16. On the second connection at 22:56:00 the left was absent at the first sample. Both were absent from 22:56:07 through 22:57:45 despite the desktop receiving Bluetooth configuration replies. Both cables returned and a fresh backup matched. These observations do not establish the cause of the first disconnect.

A replay lost the entire peer after a held key went 50 ms without a refresh. Trial `7243c5b9` releases that hand's keys and clears its reported columns while retaining the handshake. The same position remains blocked until physically released. A fresh report can restore the columns without another handshake. An explicit disconnect or a full link timeout still drops the peer. The replay failed on the installed code and passed with the change. The owner confirmed brief typing followed by loss of input. Two approval windows for the new build expired without writing.

The next confirmation succeeded. Neuron `7243c5b9` restarted automatically with both cables active and all 2,324 settings bytes unchanged. Both RF read error counters showed 120 at the first wired snapshot and did not advance during the next minute.

Linux registered slot 1 at 23:07:12 AWST. Both dock peers reported 100% from 23:07:14 through 23:08:56. A configuration read over Bluetooth matched all 2,324 bytes. The owner confirmed typing on both halves, but Backspace did not repeat, Shift failed and momentary layers dropped immediately.

A replay of a single press followed by shared FF FF polls released the key at 70 ms after a press at 20 ms. Trial `2aac3aba` refreshes the held key deadline for connected peers on these polls. Replays cover both hands with Shift, Backspace and a momentary layer held for two seconds until a physical release or explicit disconnect. With a final poll at 649 ms followed by silence, both hands release together at 699 ms. This replaces the separate deadlines at 686 and 689 ms in the simulated cable outage. A silent remote failure while the local half keeps polling could leave a key held. Use a scratch window for loss testing and remove the Neuron from the dock if a key sticks.

After one expired confirmation the owner approved `2aac3aba`. Both cables returned, settings matched and slot 1 connected at 23:17:44 AWST. Both relay peers reported 100%. The right half stayed red despite accepting keys. The owner still observed premature releases. Running the replay with 250 ms between polls instead of 10 ms reproduced the problem. The real interval is unknown.

Trial `dcb4b6e1` removes the separate held key deadline. Stock peer silence expires after one second. Explicit loss still releases immediately. The simulated 100 ms pause now preserves the layer until a release arrives. Shared polls can still hide silent remote loss. On leaving the menu both hands receive host status, brightness and normal mode once. This is a candidate fix for the red lights.

The approved Neuron update to `dcb4b6e1` verified and restarted automatically. The first cabled snapshot showed 69 RF read errors on each side and no send errors. Slot 1 appeared at 23:27:19 AWST. Both peers reported 100% on battery from 23:27:21 through 23:28:48. The owner confirmed Shift, Backspace and momentary layers worked and released correctly, with normal layer colours. Only the right half showed the Bluetooth menu. The left was red but accepted slot 1. A backup returned Unexpected while the battery monitor was running. With the monitor stopped, a separate Bluetooth backup matched the USB record byte for byte (2,324 bytes). No settings writes or scanner updates. The cause of the first read error is unconfirmed.

On `dcb4b6e1`, opening the slot menu while docked disconnected the desktop. The owner saw the menu on the left and red on the right. Neither selection nor cancellation appeared to work. Restarting the left half and selecting slot 1 restored desktop Bluetooth. The former Exit path restarted the Neuron into dock detection. A single reporting hand was insufficient to trigger the mapped menu key while typing.

Trial `c9e52d76` keeps the authenticated session open while choosing a saved device in the dock. After releasing the mapped Bluetooth key, tap it again or select the current slot to resume. Only another occupied slot requests teardown and passes the chosen slot to the reconnect loop. An empty slot does nothing. The selecting hand must report release before normal typing. Initial dock selection still needs a saved slot and the cabled menu still supports pairing and removal.

The controller resends host status, brightness and mode once after 300 ms when both peers are connected. The tests verify outbound packets, not physical delivery. The first build used 181,000 bytes. Sharing the keyboard lookup across the dock and wired paths reduced duplication and the revised image fits in the existing 44 pages.

Installed `c9e52d76` and verified all 2,324 settings bytes over USB and Bluetooth. Both halves sometimes stayed red despite accepting the desktop slot. After two manual restarts, an isolated menu test lost desktop Bluetooth at 23:47:14 AWST without a manual restart. The left showed the blue animation and the right stayed red. After switching the left half off and on and selecting slot 1 the keyboard returned at 23:49:22. Both relays reported 100% on battery. The disconnect reason is unknown.

With no second tap, the replay on that build stayed in the menu indefinitely. Trial `e1b970f7` exits a connected menu after 15 seconds and drains held keys. The relay test checked both normal mode and keyboard press and release reports on timeout, cancellation and current slot selection. If the session ends while the connected menu is open, the next attempt uses the same saved slot. Docked sessions skip reading service attributes after disconnection because they never save them. Recovery from a reset or a stalled scanner is unverified.

The approved `e1b970f7` update verified and returned with both cables active. Both RF read error counters showed 177 on the initial snapshot. All 2,324 settings bytes matched. Recovery covered 8,172 simulated interruption states per erase limit. Linux saw slot 1 at 23:57:06, read both relays at 100%, then lost it by 23:57:13. After restarting the left half, both relays returned at 23:58:58. With battery reads stopped, BlueZ reported `org.bluez.Reason.Timeout` when opening the menu. The 15 second exit did not restore typing. The owner restarted the left half and slot 1 returned. This does not identify a controller stall, power interruption or radio fault. An isolated replay omitting the stock pairing effect only during connected selection passed all 29 passkey cases with the lighting assertion adjusted. That variant was not installed.

The `02162705` diagnostic keeps normal lighting when a connected host opens the dock menu. This also avoids the host status and brightness refresh triggered by changing the menu indicator. Initial selection and authentication keep their lights. Host replay confirmed both taps and automatic return still deliver subsequent key presses. A successful hardware run would implicate the group of lighting and status changes without identifying a specific packet.

Installed `02162705` over `e1b970f7` with physical confirmation. CRC and restart succeeded. Both cabled peers returned, both RF read error counters showed 74 at the first snapshot and all 2,324 settings bytes matched. Neither scanner was updated. Initial docking required a left restart. BlueZ saw slot 1 connect at 00:11:02 AWST on 25 December and remain connected for over a minute without battery queries. The owner confirmed entering the menu and selecting the slot worked. Red lighting appeared when reopening the menu while connected despite suppressing the pairing effect. The evidence supports keeping the connected selector separate from the initial lighting sequence. It does not identify the cause of the earlier timeouts.

On `02162705`, the replay of a first response at exactly 100 ms produced another discovery packet instead of acknowledgement. When one hand arrived 500 ms later, the shared retry fired as the second hand joined. It missed a separate retry for that hand. The original dock telemetry also counted a waiting hand as connected.

Trial `b0e1d497` retries unanswered discovery at 100 ms when granted a read. It accepts delayed replies until one second after the last probe, consumes the probe on connection and reports only confirmed peers. Each hand gets one menu status, brightness and mode refresh 300 ms after joining or changing menu state. Closing the menu cancels outstanding refreshes. Simulated cases covered both arrival orders, elapsed time across clock wrap, explicit disconnection and a stale reply. The hardware cause of the red lights remains unconfirmed.

After one expired window the owner approved `b0e1d497`. The Neuron CRC and restart succeeded. Both cables were active, with 188 RF read errors per side at the first snapshot and no send errors. The settings backup matched all 2,324 bytes. Both scanners stayed on Dygma 2.6.0.

The cabled RF read counters remained at 188 per side before undocking. The owner reported needing a second attempt with the left half red. Linux registered slot 1 at 00:22:44 AWST and still reported it connected at 00:24. Both confirmed peers returned 100% on battery at 00:23:36. These readings establish the later working connection only.

### Dock counters

Later builds [removed](#removed-diagnostics) this. On `79c25121`, use `cargo flash-neuron --dock-links --device /dev/hidrawN` on the authenticated Bluetooth configuration interface. The diagnostic returns six saturating bytes per hand, left first. They count completed joins, incoming status or mode requests, prepared host replies, prepared pairing modes, prepared normal modes and initial top row presses seen on a hand’s first matrix report before a release baseline. They contain no key positions, digits or addresses. Prepared packets do not prove the scanner displayed them. A fresh dock session starts with zero counters. An unavailable report returns Unsupported. USB recovery, SPI and flash page diagnostics remain unavailable over Bluetooth.

The Neuron accepted the CRC and restarted into `79c25121`. Both cables were active. The first snapshot reported 17 RF read errors per side, no send errors and matching settings. No changes to scanner firmware.

After the first dock attempt stalled, restarting the left half let the owner select desktop slot 1 despite red lights on the left. The restart cleared the failed session. Left and right each reported one join and no early press. Left reported three requests, six status replies and six menu modes. Right reported two requests, six replies and five menu modes. Normal modes rose to six each while joins and menu counts stayed unchanged. The owner reported that reopening the menu kept the layer colours and selecting the second top key restored typing.

Trial `954980d0` uses a standard solid blue mode for the selector opened while connected. The first slot menu is unchanged. The selector does not change the saved lighting settings. Its replay checks one blue mode and one restored layer mode per half without a new host or brightness command. Menu counters include the selector mode.

After one expired prompt, the Neuron accepted the update and restarted. The settings matched all 2,324 bytes. The scanners remained on stock 2.6.0. The first two snapshots showed 56 RF read errors per side with no send errors. The left half reported 1% and charging before and after the update. The right reported 100%. The percentage is a scanner reading. No voltage was measured.

On the same USB session the left changed from 1% charging over cable to 100% on battery over RF. The right stayed cabled at 100%. Multiple RF reads retained the new value. This was visible through the Neuron inspector independently of the Configurator. The RF handover clears the measured flag. The default 100 is hidden until a level packet arrives. The USB replay accepts 52 and 67 from synthetic traffic. This does not validate the stock voltage estimate. With the left switch on, reconnecting its cable changed status to charging and retained 100%. Switching it off while cabled also left 100% reported. These snapshots cannot distinguish a retained level from a new measurement. Capture command 40 at startup and on handover next.

On the first dock attempt, both edges animated after slot selection but BlueZ saw no slot 1 connection. Restarting the left half allowed slot 1 to connect at 00:53:30 AWST despite uneven initial lighting. The owner confirmed both halves turned solid blue on reopening the selector and typing resumed. Prepared menu counts rose from 6 and 5 to 8 and 7. Normal counts rose from 2 to 4 each. Both join counts stayed at one and both host reply counts stayed at six. No desktop disconnect was observed during selection. The failed startup session was lost on restart. Next, distinguish a missing slot selection from a failed saved host connection before restarting the dock.

### Docking with the left switch on

The owner reports that the desktop has never connected on the first attempt using this sequence. Switch the left half on, unplug the top cable and insert the Neuron into the back while the half stays on. Switching the left off and on with the Neuron already inserted is a separate recovery path. Earlier successful reports without the exact power sequence do not confirm the first case. The initial animated lights appeared even when Linux never saw the keyboard. Red lighting also appeared during successful connections.

On `f947bfad` the dock uses the same solid blue cue for initial and connected selection. Later builds show the [slot menu](defy-handover.md#slot-menu-while-docked) instead. Green means a slot has been accepted and the Neuron is attempting a connection. It can be brief or skipped on a fast connection. Normal lighting resumes after the saved session is authenticated and subscriptions are restored. An idle report is still required before a new press can select the slot. The colour is only a hint because the scanner can miss lighting packets. The cabled pairing screen and number pad are unchanged.

The old replay sent command 52 as the slot key went down. On the new replay each hand gets one initial host reply instead of three before selection. A settled link needs a mode packet per hand on selection and another on resume. This moves layer upload ahead of the first cue. With one simulated read per millisecond, the relay prepared three palette, ten key, ten underglow and one brightness packet per hand before the blue mode at 52 and 53 ms. These are replay offsets, not physical timings. Scanner requests and actual reconnects can add traffic. This change has not established the cause of failed first connections.

Later builds [removed](#removed-diagnostics) this. For one hardware check close the Configurator and run `cargo flash-neuron --watch-dock 1` on the Linux desktop before removing USB. It observes matching configuration HID nodes for three minutes, samples dock counters two seconds after the Bluetooth node appears and writes no settings. It cannot see the earlier Bluetooth advertising stage, establish physical dock placement or read a failed session without a Bluetooth link. A restart clears the previous session counters.

1. Leave both switches on as the cables come out. Dock the Neuron on the left without cycling either switch.
2. At blue or after 15 seconds, tap the second top key from the far left once. Record the last colour on each half and whether typing starts within 20 seconds.
3. Only if it fails, switch the left off for five seconds, switch it on again with the Neuron still docked and repeat the slot selection once. Report both outcomes together. Return the Neuron to computer USB if still stuck. No separate wired or RF typing check is needed.

After a top left confirmation, `f947bfad` passed its CRC check and restarted automatically. Both cable links returned. The first snapshot showed 76 RF read errors per hand with no send errors. All 2,324 settings bytes matched. Both stock scanners reported 1% charging before and after installation. The watcher saw USB disappear at 49.8 seconds and slot 1 appear at 64.3 seconds. The 14.5 second interval includes physically moving the Neuron and choosing the slot. At 66.3 seconds each hand had one join and zero early presses. The left reported three host replies and four menu modes, the right two replies and three menu modes. The owner reported blue, green and successful typing on the first attempt. This single success does not establish repeatability.

At 01:11:45 and 01:11:53 AWST the authenticated desktop connection returned one join per half and 100% on battery for both relay devices. The earlier cable snapshots showed 1% charging on both. Dock peer levels start unknown and take the first payload byte of command 40. Repeat reads can return the same stored sample. These checks do not establish when the scanners measured their levels or which reading is accurate.

### Checking the installed scanners

Use `cargo flash-neuron --identify --device /dev/hidrawN` for the controller version and each connected half’s reported version word. No version was present on either dock relay on 25 December. The controller version does not identify the scanners. The 24 December stock installation logs verified 221,184 bytes on each half, SHA256 `796d136dc419791bd83b4aa54e11ad1101192f52362924cd5fd2434bd0ee731e`. The archived image matches the 220,928 byte stock release followed by 256 bytes of FF. Subsequent recorded updates changed the Neuron only.

The combined scanner replay restored stock after 432 interrupted installs and one complete install per side. Each side also recovered from 1,834 interrupted restores in simulation. This assumes a working half loader. The [hardware checks](defy-power.md#hardware-verification-before-an-rf-trial) remain open.

The offline dock preview now checks a direct start from the verified stock image as well as the wired image. The [host model](../crates/defy-half-loader/tests/recovery.rs) recovered all 432 interrupted direct writes per side to both stock and wired targets. The preview does not alter the controller catalogue. The [dock replay](../firmware/dygma/defy/neuron-wireless/tests/passkey/dock.rs) exercised two KeyHoarder scanners, saved slot selection, blue and green feedback, layer colours, letters, Ctrl and momentary layers in both orientations. It simulates host acceptance. Physical hot docking has only been demonstrated with stock scanners.

The [desktop and Neuron USB simulation](../firmware/dygma/defy/neuron-wireless/tests/capture/recovery/paged.rs) now receives the exact sealed package from `cargo xtask scanner-budget --dock-catalogue`. Standalone tests use a synthetic package unless `DEFY_DOCK_IMAGE` is set. On 25 December the isolated run used 51,968 bytes (`464246b9`). On each hand the separate simulated catalogue installed directly from stock and restored all 221,184 bytes. Four partial operations including the final seal write recovered to stock. A controller expecting the wired source and four individual byte changes to stock caused no erase or write. The 24 ARM cases exercised the existing catalogue, separately from this host simulation. The recovery build had 26,200 bytes spare.

### Wireless scanner search and battery refresh

The combined scanner waits half a second before pulsing the edge red for six seconds while searching. It uses existing radio and watchdog wakeups. Known battery levels at or below 20% suppress the cue. The cable and online states clear it. The light is a scanner search indication, separate from the loader.

A refresh arriving between loss of a reading and its delivery could cancel the pending unavailable message. The [RF tests](../firmware/dygma/defy/rp2040/tests/radio.rs) cover a change of provider with an outstanding acknowledgement and expiry of level and status together. This does not explain the readings observed on stock.

The 52,224 byte combined preview has SHA256 `ee35abf2026e4a99ed4e27b26d5be0fd9ee7e675f58ca81e57265a4e1728fe02`. Both desktop previews matched the complete target prefix `5c79a29b`. The isolated catalogue replay covered 434 interrupted direct installs per side, 442 interruptions for each return path and 24 ARM cases. The desktop permits comparison and restoration but keeps installation of this package offline. The [physical checks](defy-power.md#hardware-verification-before-an-rf-trial) remain open. RF address changes still last only until reboot on the combined scanner.

The [temporary Neuron](neuron-flash.md#dock-scanner-recovery) now uses the same stock source as the USB replay. Its six plans and 81 digests matched the independently built ARM test catalogue. On both simulated sides the read only stock check accepted a correct image and rejected corruption at byte zero, the first byte beyond the 13 pages and the final byte. No comparison erased or programmed a page. Physical tests remain outstanding.

### Battery event ordering and scanner validation

On 25 December both cabled halves reported status 2 and level 1 repeatedly. The inspector prints the full status and labels the separate percentage reading. The Configurator already gives the status priority. The read only backup matched all 2,324 bytes. Neither the source voltage nor the age of the reading is known. This observation on stock is separate from the delayed reply found in the experimental scanner.

The combined package at that point, since replaced by [`fedb4aa8`](neuron-flash.md#dock-scanner-recovery), had SHA256 `d76649c217f108b32076121ef9b7402f784027f46b36e7d1590bb94de9d12772`. Full readback would start with SHA256 `3efe5bf5`. All changes in the temporary Neuron application were confined to catalogue hashes. The [rehearsal](neuron-flash.md#dock-scanner-recovery) returned to the archived hot dock application. The monitor run initially expected wireless lighting on a cabled half. With key and strip values of 204 and 127 on the cable and 102 and 64 on RF, all 36 timed trials and the continuous trial passed separately. The six and ten page interruption tests passed separately. The entire monitor command was not repeated after the lighting fixture correction. The combined 13 page catalogue and interruption checks passed in full.

### Removed diagnostics

On 26 December 2026 the test code left the firmware and the tools to save space. [Revision `11c9677`](https://github.com/mbwilding/KeyHoarder/tree/11c9677) is the last with it. Build the tools from there to read a keyboard running earlier firmware.

* `--test-rf`, `--test-ble`, `--test-pair`, `--test-devices` and `--radio-status`. The Bluetooth key opens the slot menu.
* `--half-links`, `--watch-half-links`, `--dock-links` and `--watch-dock`. Use `--battery` to check that both halves are connected.
* `--rf-typing-trial`, `--rf-only-trial` and `--dock-battery-check`, with their features.
* The [run record](defy-handover.md#run-record) on the halves.

The wired link counters still build with `spi-diagnostics` for the offline replays. No installed image includes them. Loader entry, scanner recovery and stock rollback stay in the firmware.

### Defy battery packet diagnostics

This diagnostic was [removed](#removed-diagnostics) and the steps are kept for reference.

On 25 December the installed Neuron reported full and a separate 1% level on both cabled halves. Repeated reads and matching settings backups ruled out a changing configuration during those reads. The ordinary status report has no sample time. It cannot distinguish a stale percentage from two contradictory packets.

Run `cargo xtask trial --dock-battery-check` for the offline rehearsal. It needs the stock, historical loader and scanner fixtures and the archived `f947bfad` ELF. The `battery-trace` feature adds 512 application bytes and 100 bytes of static RAM to the dock build. With the feature off the rebuilt image matched the archive byte for byte at the time. The diagnostic still installs over `f947bfad` only, so return the installed build to that one first. A rebuild from current sources no longer matches its pin.

The following previews do not access hardware. Use the release and radio paths in [the Neuron guide](neuron-flash.md).

```sh
work=target/scratch/dock-battery-check
prior=target/trial-candidate/4b590b52c426616a6a9af9377e5ca56faeadee14bcf9b4b9ddf3a307798b9251/neuron-wireless.elf
cargo flash-neuron --guarded-battery-trace "$release" "$radio" "$work/candidate.elf"
cargo flash-neuron --guarded-battery-return "$release" "$radio" "$prior"
```

The installer checks source CRC `f947bfad` for the diagnostic and `bb441766` for the return. Both use 44 application pages ending before `0x5a000`. The diagnostic SHA256 is `684564fd67b9ef0c5f0279f885ba1cdc492d8dbb6b6bbbcdea1b7aa7edbdbc35`. Return to the archived image before starting a scanner recovery session.

On the diagnostic build, compare `--half-links` with `--battery` using the same configuration device. Use `--watch-half-links` across a cable change without restarting the Neuron. The latest level and status are kept independently for each hand and transport. A line from an inactive transport is historical. Compare its counter between reads. Times are the controller tick when a callback was processed, in milliseconds modulo 2³². Queued packets drained together can share a tick. No keys or host identifiers are captured.

The optional `BAT1` suffix follows the RF counters. Eight 12 byte samples are ordered by hand (left then right), link (cable then RF) and command (40 then 41). Each contains a little endian 32 bit count and timestamp, payload length and up to three payload bytes padded with zeroes. Length zero means no sample. Command 40 can include a little endian millivolt reading after the percentage. Command 41 carries the raw charge state before filtering. The trace does not request extra samples. It cannot measure supply rails, validate the charger or determine the actual charge from conflicting readings alone.

Both preview directions passed 169 simulated interruptions each. The ARM rehearsal passed 52 S140 cases, 288 clock starts and 8,210 interruption states per erase limit. These simulations assume an accessible loader. Neither scanner was updated.

#### Battery readings by switch position

Hardware capture on 25 December 2026 with diagnostic `bb441766` and stock 2.6.0 on both halves. The Neuron stayed on computer USB apart from the restarts below.

| State | Command 40 | Command 41 |
| --- | --- | --- |
| Cable in, switch off, both halves | 1% | 1 at first, then 2 |
| Cable in, switch on, both halves | 100% | 1, then 2 |
| Left on battery over RF | 100% | 0 |

Turning on the left switch changed only the left level. Turning on the right switch then changed only the right level. Fresh samples arrived about once a second, so the 1% comes from the scanner and is not a cached Neuron value. A likely explanation is that the switch isolates the battery from the measurement. The circuit was not inspected. No packet included millivolts, so the 100% was not checked against a voltage. RF was tested on the left only.

Full with 1% together matched a switched off battery. Charging with 1% also appeared with the switch off, and a flat battery could report the same.

USB disconnected four times from 15:05:25 to 15:05:40 around the left switch change and once at 15:10:08 around the left cable removal. The owner's top left key is mapped to Bluetooth, which restarts the Neuron into the device menu when both halves are cabled. A deliberate press and return at 15:25:31 dropped USB for six seconds and `--radio-status` reported a menu exit without slot changes. The read error counters stayed near zero afterwards, as they did after the earlier drops, against about 135 after a normal start. The earlier presses were not recorded.

The Configurator shows **Check battery switch** and `--battery` reports an unknown level when a cabled half sends full with exactly 1%. Other readings are unchanged.
