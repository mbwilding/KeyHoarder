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

**The installed controller still requires cables.** The regular build leaves the RF host idle. The `rf-replay` build compiles [Neuron callbacks](../keyboards/dygma/defy/neuron-wireless/src/rf_host.rs) but does not enable the transmitter at startup.

On the [stock Defy](https://dygma.com/pages/defy-set-up), the Neuron connects to the computer for RF or docks in the back of the left half for Bluetooth. The [Bazecor Wireless tab](https://github.com/Dygmalab/Bazecor/blob/v1.13.0/src/renderer/modules/KeysTabs/WirelessTab.tsx) offers Battery Level and Bluetooth Pairing. One [pairing key](https://dygma.com/blogs/product-development/dygma-news-14) opens the selector for five devices. The Configurator can save both assignments. The regular firmware does not yet act on either code. Battery telemetry and Live View use separate configuration events.

The [wireless model](../crates/dygma-connection/src/lib.rs) uses `Selector::step_with_events` and keeps `step` for stock comparisons. After the initial timeout and a denied dock check, a valid connector and power reading triggers another check without waiting for the next 250 ms sample. In [36 simulated transitions](../crates/dygma-connection/src/tests.rs), the dock became valid at 502 ms and the selector requested Bluetooth at 503 ms. This measures the decision only. It rechecks power, connectors and radio state before requesting Bluetooth. USB readiness takes precedence during automatic startup. Losing USB before RF starts cancels that request. The model does not stop a running RF backend or start a physical Bluetooth connection.

The installer and [gateway library](../crates/dygma-rf-gateway/src/lib.rs) share the table verifier below. Binding requires a trusted RF image. Checking the tables alone cannot authenticate executable code. The [host adapter](../crates/dygma-rf-gateway/src/host.rs) assumes that the board already holds the external HF clock for USB and keeps it until reset. Neither vendor clock callback can stop it. The board must reserve the radio peripherals before initialisation and keep them across errors. Startup checks the host result and all three channel allocations before setting the address, applying power and opening the two pipes. On failure, stop and reset before using the radio again.

The [stream adapter](../crates/dygma-rf-gateway/src/radio.rs) reads each side through the published receive and load functions. [Pipe::service](../crates/usb-composite/src/rf.rs) retains a partial frame, clears it on disconnect and retries a rejected write without repeating an accepted input. Disconnects are latched so a reconnect between turns still clears stale state. The board polls the gateway once and services each side independently.

Run `cargo xtask connection` to exercise the vendor table in QEMU. The guest binds before replacing the directory for the stock comparison. Radio startup uses simulated peripherals. The vendor byte queues handled 2,320 frames at every ring offset across both sides, each read in two parts, and 4,640 rejected sends before successful retries. Run `cargo test -p dygma-neuron-wireless --test usb radio_retries` for the press and release test. The plain RF replay with stack tracing left 29,180 bytes spare in the guest. Check timing, interrupt routing and memory again on the integrated target before enabling RF.

[Bluetooth HID](../crates/hid-reports/src/bluetooth.rs) shares the report map with USB. Each encrypted connection needs its own session and subscriptions. Report mode sends the payload without the report ID. A full keyboard report needs room for 29 bytes. If the transport cannot send it, keep the report pending until the payload limit permits it. Boot mode uses six key slots with rollover and three mouse bytes. Tests cover usages 4 through 221, subscriptions, suspend, LED writes and rejected sends. There is no Bluetooth stack or pairing on this build. Do not allocate bond storage over either settings slot.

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
* The Focus comparison calls `0x432B0` with simulated parsed numbers, help handling and end of line checks. Stock narrows to eight bits at `0x433BC`, then accepts power through two. The channel hopping setter stores all 16 bits at `0x4340E` without a commit. The [Rust decimal parser](https://github.com/mbwilding/keyboard/blob/0bbc045/crates/focus-protocol/tests/bazecor.rs) and released numeric handlers each passed every value from zero through 65,535 against these rules. The stock serial tokenizer itself was bypassed.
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

The [asynchronous model](../crates/dygma-connection/src/channel.rs) stops on a failed operation. With a simulated 400 ms flush it completed at 1,400 ms or stopped on failure at 600 ms. An immediate flush finished the switch at 1,000 ms. In each [host replay](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/channel.rs) both sockets rearmed every simulated millisecond across clock wrap and the complete 2,048 field Focus macro table arrived through a single packet buffer. Keeping USB active here deliberately stresses scheduling. Stock BLE startup detaches USB. No device build uses this model.

## Pairing hold timing

In the [row one handler](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Ble_manager/Ble_manager.cpp#L561-L596) mirrored keys share a timestamp per channel. A second press restarts that timer for both hands. Releases bypass the clearing branch. The next held sample can therefore use an old timestamp even without a fresh press.

At `0x42FCC..0x43040` the release widens a 32 bit clock to 64 bits before subtracting. In QEMU, a press at `u32::MAX - 1000` followed by a held sample at zero requested removal after only 1,001 ms. All 160 such probes on selectable columns reproduced it. The [comparison](../qemu/connection-guest/src/channels.rs) matched 9,216 events across all column pairs, checking all five timestamps and the handler return each time. A recorder replaces the entire removal routine at `0x42AFC`. Repeated requests under this stub cannot establish what happens after a real deletion. The stock timing model is for offline comparison only.

## Channel switch interruption

The [combined simulation](https://github.com/mbwilding/keyboard/blob/e65d60f/keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/journal/channel.rs) steps the switch, both sockets, USB and the [journal](history/focus-storage.md#ble-edits-during-focus-saves) once per synthetic millisecond. The clock wraps during the switch. A brightness edit shares the channel save. All 272 runs delivered the complete macro table through a single packet buffer. These elapsed counts depend on the simulated poll rate.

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

The [two pipe replay](../crates/usb-composite/src/rf.rs) joins frame parsing, bounded queues, stock probes, side routing and matrix callbacks. Each gateway turn accepts at most one packet and submits at most one frame. A dispatch advances both sides independently and the [USB test](../keyboards/dygma/defy/neuron-wireless/tests/usb/rf.rs) scans the combined matrix. It checks the probe and acknowledgement frames, simultaneous Ctrl and P, blocked HID writes, both release orders, malformed key lengths and a device mismatch. The initial host model omitted configuration, battery, host status and lighting responses. The broadcast replay below adds configuration and host status. It uses generated RF frames and the mock Embassy USB driver.

### Missing release during a new handshake

A connected side receiving IS_ALIVE switches to probing without delivering a disconnect. If RF drops during the probe or wait, the common state machine detaches immediately. Only its normal connected disconnect path delivers DISCONNECTED. The [directed QEMU test](../qemu/connection-guest/src/link.rs) forwards observed callback commands with synthetic rows to the original hand routines. It found stale connection slots and held keys on both hands when dropping the link in either of those two phases. A loss before the probe or after the new acknowledgement released normally. These are four affected cases out of eight deliberately chosen interruptions. The USB replay still reported the lost hand's key after releasing the surviving hand. This is an offline reproduction with synthetic transport events.

### Comparing RF release policies

The host replay keeps stock as its default. The optional detach policy drops only the affected RF connection if teardown supplied no disconnect callback. It clears keys only when no other path remains for that hand. It released correctly at all eight interruption points, including the four that stayed held on stock. A separate test checked duplicate teardown and cable or relay overlap with each hand.

If an offline notification is followed by an online notification before dispatch, neither stock nor the detach policy notices the lost connection in the simulated handshake. The optional latched policy records the falling edge and lets the side execute teardown before accepting another handshake. Across both hands and one or three outages between turns, blocked USB delivered one release followed by a fresh press from the new session. The unaffected half stayed held. This policy can split a continuous hold if the gateway signals a transient loss. No hardware policy has been chosen.

## RF configuration broadcasts

The [connected handler](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/CommunicationsN2.cpp#L268-L305) sends configuration 51 with one zero byte, then host status 52 with four bytes. Both go to every ready side, including an already connected partner. [QEMU](../qemu/connection-guest/src/broadcast.rs) calls the released handler at `0x4BDF4` with actual routing and RF queues. It supplies host, connector and BLE flags and sets each handshake and gateway state independently. All 4,096 combinations matched queue counts and packet bytes with 0, 125, 126 or 127 existing entries. A single remaining slot accepts only configuration. The other pipe can still accept both.

The [host replay](../crates/usb-composite/src/rf.rs) dispatches left before right. When both acknowledge in one turn, left gets its acknowledgement and two configuration and status pairs. Right gets its acknowledgement and one pair. Host status requests from both sides share one flag. [USB tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/rf.rs) check one notification per side after the next selector check, mode refresh requests, queue saturation in both directions and the partner's extra pair on reconnect. The mode refresh is a decision only.

## Battery callbacks and Focus reads

The QEMU guest compared 36,864 sequences twice against the released level, status, disconnect, Focus and reporting paths at 0x41C5C, 0x41FB4, 0x41BE8, 0x41D24 and 0x41EA8. It supplies the cycle clock, BLE minimum callback, Focus help, end of line and number output, and captures broadcasts. The original command matching runs. Six device IDs, every byte value, three start times including wrap and four interruptions before or at each deadline cover the [timers and Focus reads](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Battery_manager/Battery.cpp#L78-L206) and [callbacks](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Battery_manager/Battery.cpp#L238-L322).

The filter starts at 4. A changed sample counts as one on the right and zero on the left. Four counts publish a status. Disconnect resets the level to 100 immediately and sets status to 4 after 3,000 ms unless a level or status arrives. Each status read restarts its timer. Only the left requests a broadcast after 1,500 ms without a status sample. Disconnect zeroes the timestamp while preserving a pending request, so the broadcast can be immediate. The wired firmware shares only the sample filter. The remaining timing is simulated.

## RF telemetry over CDC

The host replay publishes the preferred hand IDs and both battery snapshots at each USB scan. A completed status query records the current simulated millisecond before the CDC write can block. The next RF turn consumes those requests before handling new samples. The selector reads filtered statuses. The replay accepts one or three bytes for level and one for status, applying the wired length checks to RF.

[USB tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/rf.rs) check IDs 3 and 4, an independent disconnect, grace expiry, the earlier right confirmation and refresh before a sample on the deadline. A blocked status reply retains its original value while both queues get one empty command 41. Right alone sends nothing. Poll the replay at each simulated cycle to timestamp reads. This does not enable a live radio.

## Battery saving mode

The released Focus routine at 0x41D24 takes the low byte of all 65,536 synthetic numeric inputs. [QEMU](../qemu/connection-guest/src/battery.rs) substitutes numeric input, end of line, packet capture and commit. The release writes byte 1659 in the RAM image, marks it dirty only on change and requests one commit even for identical data. Each write broadcasts command 42 with the byte. A separate 3,072 calls at 0x41AAC cover every mode on six devices with both continuation flags. This callback preserves the sender and flag. The comparison checks the header fields and declared payload only.

The Rust setter now narrows the same way. The [startup model](https://github.com/mbwilding/keyboard/blob/0bbc045/crates/focus-protocol/src/image/boot.rs) repairs 255 to zero on restart. The host replay stages up to 127 edits between scans, including duplicates, and remembers the latest mode even if a broadcast drops. Connection sends it only to that hand after configuration and host status. This order follows [Communications initialisation before plugin setup](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/mainDefy.cpp#L412-L415). QEMU exercised the callbacks separately. Physical storage and packet delivery remain unverified.

## RF deadline ordering

[Focus runs before Battery](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/mainDefy.cpp#L373-L377) in [beforeReportingState](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/Runtime.cpp#L39-L52). [Communications runs afterwards](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/mainDefy.cpp#L431-L440). The host replay previously dispatched samples before checking expiry. It now runs the timers before the selector and both callbacks. QEMU invokes the released functions in this source order.

USB replay at 1,499 ms cancels a left refresh. At 1,500 or 1,501 ms both hands get one request even if a fresh sample arrives that cycle. This held across clock wrap. After either hand disconnects with status 2, the connector check still denies BLE at 2,999 ms and permits initialisation at 3,000 ms with one asserted connector and an otherwise eligible selector.

## RF brightness delivery

The [host replay](../crates/usb-composite/src/rf.rs) broadcasts command 20 after configuration and host status and before the targeted saving mode. A disconnect callback also refreshes the remaining ready hand. Each parsed brightness setter records all four values before waiting for the acknowledgement. The replay uses connector and BLE state at dispatch. It explicitly clears continuation for these independent broadcasts. [QEMU checks payloads separately](lighting-stock.md#brightness-continuation-bit). Full plugin ordering remains unverified.

[Emulated USB](../keyboards/dygma/defy/neuron-wireless/tests/usb/rf.rs) checked all eight connector and BLE combinations, four ordered edits, blocked output, an unread trailing command and the surviving hand. Only two asserted inputs with BLE off select wired levels. Queue tests cover zero to three free slots on the other hand. A full partner does not block the connecting hand.

## Bounded RF lighting delivery

The host [lighting service](../crates/dygma-split-link/src/radio_delivery.rs) has a separate pending mask per hand and separate update flags from SPI. Call Pair::poll_lighting once per simulated service turn. It offers at most one frame per ready hand and waits for that pipe to drain before queuing another. It clears the pending bit on queue acceptance. Gateway failure after acceptance still follows the selected transmit policy. RF frames clear continuation. Brightness on connection uses the separate callback above.

[USB tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/rf/lighting.rs) checked all 64 palette bytes, both hands' key and underglow indices across ten layers and layer zero mode. With one pipe unable to transmit, the other finished its 24 frames and one 25 frame retry despite two requests. Retry starts with keys, then palette, underglow, brightness and mode. Both SPI first and RF first consumed a fresh Focus upload independently. The Rust palette includes each final white byte as in the [wired correction](lighting-stock.md#palette-discrepancy-in-the-release). The service is explicit in the replay. No live RF task is enabled.

## Mixed cable and RF input

Before the [input merge](../crates/dygma-connection/src/inputs.rs), holding Ctrl on cable and pressing P on RF yielded an empty report because each transport replaced the whole matrix. The host replay now updates only the hand with a valid key callback. It remembers even identical samples from one link, since the other link may have since changed the hand. A disconnect releases rows when both links for that hand are gone. Cable takes precedence for the side ID during overlap.

[USB tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/rf/mixed.rs) cover both cable assignments and release orders, overlap on each hand, alternating status polls, timeout during suspend or bus reset and RF loss during either interruption. After resumption the first scan from the lost transport still reports the surviving hold. The shared battery model below replaces the initial cable cache fallback. The physical handshake and radio remain untested.

## Mixed battery samples

The [host input model](../crates/dygma-connection/src/inputs.rs) now applies raw cable and RF samples to one battery per hand. Focus records a request when it parses the line. A status on either transport can cancel that request before the next reporting cycle. The selector and emulated USB now share the filtered values. Cable alone retains the existing wired diagnostic behaviour until the RF replay runs.

[USB replay](../keyboards/dygma/defy/neuron-wireless/tests/usb/rf/mixed.rs) alternated samples across both transports to confirm a changed status after five samples on the left and four on the right. A cable status prevented the scheduled broadcast. An RF level superseded an earlier wired one. After cable timeout the level reset to 100, and a fresh RF level one millisecond before expiry kept the old status. Only the RF queues receive simulated refresh broadcasts so far.

## RF queues during cable takeover

The [stock main loop](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/CommunicationsN2.cpp#L606-L613) runs both RF pipes before side dispatch. [Receive processing](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/Communications_rf_pipe.cpp#L110-L190) can continue while SPI owns the hand if the gateway stays connected. Detaching clears both queues once. The host selector now uses cable registration to stop RF dispatch after the last callback and detach. Direct poll_usb still permits forced overlap.

The [takeover test](../keyboards/dygma/defy/neuron-wireless/tests/usb/rf/mixed.rs) covers both hands, three release policies and four reply timings. A reply before detach was cleared. One queued during cable use or just before the new probe replayed a stale press under Stock and OnDetach. Both even accepted an acknowledgement while the new probe was blocked. LatchedLoss discards frames through the first probe submission and accepts a subsequent reply and key sample. The detached transmit queue starts empty and the probe is its first frame. Submission does not confirm delivery. A late old reply after submission is indistinguishable from a fresh one. This is a simulated risk. Whether a stock half actually keeps sending those frames remains unknown.

## RF idle lighting and side sleep

The host replay uses [the shared idle clock](lighting-stock.md#automatic-idle-lighting-and-side-sleep) driven by Bridge tick even with neither cable present. The first RF CONNECTED after a gateway connection consumes the pending registration flag from either pipe. A duplicate enables the display without resetting either timer. An accepted brightness broadcast consumes the corresponding display update, leaving queued mode work intact. RF registration flags are shared between RF pipes only. SPI still tracks each port separately.

[Emulated USB tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/rf/lighting.rs) verified blanking at 1,001 ms and one empty command 4 per available hand at 2,002 ms with both limits set to one second. RF and SPI now consume sleep changes independently. A blocked brightness frame delayed one sleep request until a key cancelled it. Both assignments preserved the wake key and restored brightness and mode. A duplicate handshake after expiry lit both hands and blanked again on the following tick. Only fresh registration granted another full interval. These tests inject key samples and cannot establish physical wake behaviour.

## Sleep already in the RF queue

In [six queue replays](../keyboards/dygma/defy/neuron-wireless/tests/usb/rf/lighting.rs) one gateway submitted command 4 and the other had zero free bytes. An incoming key woke the keyboard with a Focus scan interval edit behind the blocked sleep. Stock and OnDetach still submitted sleep before the edit. LatchedLoss cancelled the empty sleep at the queue head before submission and delivered the edit, brightness and mode in order. Lighting only queues on an empty pipe, so cancelling that head requires no search. [Ring tests](../crates/dygma-protocol/tests/rf.rs) exercised every head position at capacity. A frame already handed to the gateway cannot be withdrawn. A wired wake must reach RF service before the next submission to cancel it.

## Gateway callback lifetime and PPI ownership

The [QEMU callback guest](../qemu/connection-guest/src/callbacks.rs) uses the pinned RFHDEV table before the other guest stubs are installed. The [vendor configuration](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/rf_host_device/rf_host_device_api.c) supplies two clock callbacks, PPI allocation, a null sleep hook and milliseconds. The released function at 0x27420 copied five words to 0x20007AA8 through 0x20007ABB. All 32 combinations of absent and present callbacks worked after overwriting the source, with guard words unchanged. The source structure can expire after registration. Callback code and referenced state must remain valid. No physical clock was started.

At 0x27694 the release requests **three consecutive single byte outputs** from the allocator. Use a byte pointer and return zero for success. Do not write a word through this pointer. For all 6,840 ordered triples of distinct channels 0 through 19, the first two bits shared a mask at 0x20007A80 and the third used 0x20007A84. The six words at 0x20007A88 held three event endpoint addresses then three task endpoint addresses. QEMU checked the computed addresses in RAM without touching the peripheral.

An allocation failure at any position stopped further calls and left the previous masks and pointers intact. The caller at 0x27E08 ignores that failure. With five subsequent operations and their cleanup stubbed, 24 combinations showed success whenever those five returned success, including all three allocation failure positions. This does not prove a real radio can run in that state. Reserve all three exclusive resources before entry and verify callback completion separately. Do not rely on the gateway return code or share channels with an enabled SoftDevice.

## RF resource preflight

[Reservation](../keyboards/dygma/defy/neuron-wireless/src/rf_resources.rs) takes static Embassy tokens for RADIO, TIMER3, EGU5 and three configurable PPI channels on the nRF target. A successful finish retains those tokens. The host constructor checks the same channel constraints using simulated IDs. All 32,768 triples drawn from 0 through 31 admitted exactly the 6,840 distinct programmable triples. Five gateway results crossed with zero through seven allocation requests accepted only three requests followed by success. Invoke allocate only with a valid output location and write its single byte immediately. Any failure after gateway entry must prevent further use until reset.

This is a compile checked ownership model. It is not called from startup. Peripheral tokens alone cannot guarantee S140 is disabled, prevent raw register access, arbitrate the HF clock with USB or establish safe interrupt forwarding.

## Gateway poll and shutdown

The [poll guest](../qemu/connection-guest/src/poll.rs) runs release enable, disable, poll and pipe open at 0x28428, 0x27450, 0x28378 and 0x273E4. Lower radio startup, stop and driver operations use guest stubs. The [stock loop](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/CommunicationsN2.cpp#L148-L153) polls before servicing both pipes.

* A failed start leaves the host inactive. Successful enable enters state 1. Repeated enable and immediate disable return 1. The first poll enters state 2 and services the driver once. Further running polls each invoke service once.
* Disable from state 2 enters state 3. The next poll requests driver stop once. Across 1,056 combinations of 1 through 32 running polls and 0 through 32 extra waiting polls, the driver closed on the first poll after its busy flag cleared. One further poll returned the host to state 0. This does not permit enabling S140 without reset.
* Opening a pipe checks the engine state separately. Across seven phases, all byte IDs and four driver results, IDs 1 through 7 reached the driver exactly while the engine was running. That includes immediately after enable and after disable before the next poll. Other IDs and phases returned 1. The Rust integration should open only IDs 1 and 2, reject new work during shutdown and keep polling while stopping.

## Paired RF backlogs

The [release guest](../qemu/connection-guest/src/pipe.rs) ran both ComRfPipe instances with synthetic 128 byte rings. Each ring started with eleven key packets including a final release. One receive queue already held 127 battery levels. Across all 128 starting positions and both blocked hands, 5,632 key packets retained order. A full queue delayed consumption of the first frame by one poll. With one queue read per poll, the queued telemetry delayed the first key by 127 polls. The last release arrived on poll 138 compared with poll 11 on the other hand.

The same guest then filled all 127 usable bytes of each ring with thirteen [negotiated key reports](defy-power.md#losing-the-final-release). Five ordinary frames took 11 bytes each, four tagged presses took 12 each and four compact releases took six each. The last three were consecutive releases. Across all starting positions and either blocked hand, the stock pipe preserved all 6,656 frames in order, including the CRC and payload length. This exercises the stock frame transport only. Stock firmware does not negotiate the custom key format.

[USB replay](../keyboards/dygma/defy/neuron-wireless/tests/usb/rf.rs) reproduced both release positions with Ctrl and P held. When HID writes resumed it reported only the surviving hold followed by all keys up. Ring size and backlog are synthetic. Counts measure polling turns and cannot establish elapsed latency.

### Key reports behind battery readings

The [Rust RF model](../crates/usb-composite/src/rf.rs) reproduced a modifier arriving after a key had already been released on the other hand. A queued battery reading delayed dispatch by one turn per sample. A complete negotiated key report can now pass a queue containing only correctly addressed, complete battery samples of the expected lengths. A full queue needs one slot to become available. A previous key, handshake, partial frame, unknown command or [idle status](defy-power.md#idle-matrix-in-the-status-report) preserves arrival order. The check examines at most 126 queued packets without allocating another queue.

The [paired half tests](../keyboards/dygma/defy/rp2040/src/board/tests/usb/backlog.rs) cover 432 combinations of hand, queue placement, edge time, coprocessor speed and USB blocking. All six transitions arrived in order within 4 to 5 simulated ms or when USB resumed. Each filled queue delivered all 127 callbacks. In a separate loss case, the queue delayed the idle report to 1,127 ms. The next press at 1,050 ms waited until 1,128 ms to preserve ordering. Actual latency and CPU cost remain unmeasured.

## Bounded telemetry drain

After both ordinary callbacks, [optional host replay](../crates/usb-composite/src/rf.rs) can drain up to fifteen additional battery samples per hand. It stops before any other command, malformed or misdirected sample, cable registration or interrupted handshake. The default path is unchanged. The [USB tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/rf.rs) check both release orders with blocked HID and the asymmetric battery filter. Batching advances sample visibility and may change which status or refresh the selector sees.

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

The opt in rf-replay feature builds the simulated pair, mixed input and side edits for Thumb. It never calls the gateway or registers a radio interrupt. The pair now uses four brightness values and the shared display enable state. Removing its duplicate lighting object shrank the host pair from 18,008 to 16,152 bytes. The Thumb pair is 16,136 bytes.

Run `cargo xtask connection --replay plain --trace-stack` in the development shell. The [ARM guest](../qemu/replay-guests/examples/rf-replay.rs) connects both pipes, holds Ctrl and P, blocks HID and uploads 2,048 macro bytes over emulated CDC. It verifies the five byte acknowledgement, every byte of the 8,197 byte readback and both full keyboard reports after unblocking. In each of eight cases a single release follows 127 battery samples on one hand and the other hand releases immediately. Extra budgets of zero, three, seven and fifteen delivered the delayed release on turns 128, 33, 17 and 9 respectively. The other release stayed on turn one.

The lowest sampled SP was 0x2000F920 with 67,296 bytes of stack and 25,864 bytes spare above static data. This guest places events and USB futures on the stack. It uses simulated RF and USB, a wired bridge with no connected halves and no live interrupt traffic. This margin cannot be transferred directly to the deployed executor.

## ARM RF with a RAM journal

Use `cargo xtask connection --replay journal --trace-stack` to add the disposable [settings journal](history/focus-storage.md) and trace the stack. Each run starts with factory defaults in RAM, uses the external Focus runtime and advances the simulated storage clock past the save delay after the upload acknowledgement. Each USB poll permits at most one storage step. Both pipes receive battery samples while the last writes drain. All eight runs completed 68 simulated operations, retired staging and preserved all 2,048 uploaded bytes. The macro readback and both 30 byte HID releases are checked byte for byte.

In the first combined guest the lowest sampled SP was 0x20010DD8 with 61,992 stack bytes and **2,072 bytes spare**. The static runtime includes the writer and Focus, with both simulated flash images in RAM. A live device would have different storage, executor and interrupt costs. This result does not establish safe headroom.

## Interrupted ARM RF saves

With `cargo xtask connection --replay journal --trace-stack all` each submitted RAM operation is interrupted once before its completion callback. Both RF hands continue sending battery frames during readback and saving. Restart discards the volatile parser, pair and controller, opens the retained journal, reconnects both hands and accepts empty key matrices during repair. The cold Focus query verifies every macro byte and the terminator. Cuts 1 through 34 retained the factory table. Cuts 35 through 68 recovered the whole upload. No mixed table was accepted.

The first implementation could pass the data checks while the stack crossed the static boundary. Those runs were discarded. Separate frames for journal creation, event construction and USB service removed the overlap. The corrected trace covered eight complete uploads and all 68 cuts with lowest SP 0x20011198, 61,032 stack bytes and 3,032 bytes spare. TRACE_STACK=1 only traces the eight complete cases and cuts 34 and 35. Neither mode exercises real flash.

## Compact Focus replay

The [device window](memory.md#compact-focus-replies) fits the full help response. Table replies recycle consumed bytes before the next packet plus up to five extra decimal bytes could exceed the window. Host tests compare ten responses with complete replies at every packet size from 1 to 64 and at the window limit. They cancel a macro read at every USB packet boundary, reset during an incomplete upload and read back the original table with varying packet sizes.

The combined replay again recovered all 68 interrupted uploads at the same selection boundary. The compact guest reached SP 0x20011B88, using 58,488 stack bytes and leaving 12,120 bytes spare. Both static allocation and stack frames changed. In the separate 412 turn wired journal replay all instruction totals and both socket maxima matched the full buffer. Sampled stack use fell from 47,888 to 45,856 bytes and spare RAM rose from 16,176 to 24,752 bytes. These measurements apply to the QEMU guests.
