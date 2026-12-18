# Defy raw HID and the Lens overlay

The wireless 2.6.0 firmware sends **key gestures and layer notifications to [Dygma Lens](lighting-bazecor.md)**. These packets carry no colours, LED positions or lighting commands. USB Focus uses CDC. The same HID report ID also has a separate use for Focus over Bluetooth.

The stock behaviour below comes from the [pinned sources](defy-2.6.0.md#source-revisions) and the saved USB descriptors. No device access or packet capture was performed for this audit. Paths below are relative to the indicated Git repositories under `official/NeuronWireless_defy`.

## USB report 5

The [captured HID descriptor](../fixtures/defy-usb/report_descriptor.bin) at offset 200 contains a 36 byte vendor collection. The usage page is `0xFF00`, application usage 1, input usage 2 and output usage 3. Both directions specify 63 bytes of unsigned data, logical range 0 to 255. The [configuration](../fixtures/defy-usb/descriptors.bin) exposes interface 2 with interrupt IN endpoint `0x83`, 64 bytes every millisecond. HID output uses control transfers on EP0.

| USB byte offset | Value |
| --- | --- |
| 0 | Report ID `05` |
| 1 | Magic `AA` |
| 2 | Packet type |
| 3 | Gesture or layer value |
| 4 through 63 | 60 zero bytes |

The descriptor builder in `2fa34ea:src/hid_report_descriptor.cpp` replaces the BLE tail with the USB version. In `libraries` at `10edd2a`, `KeyboardioHID/src/hidDefy.h` lines 80 to 107 select usage 1. The layout specific usage 3 is inside disabled code. `KeyboardioHID/src/HID-Settings.h` selects report ID 5. The plugin passes the ID separately to the HID driver. The [Rust report helper](../crates/defy-core/src/hid.rs) takes just the three payload bytes, prepends the ID and pads to 64 bytes.

## Plugin behaviour

The tagged `build/Makefile` line 406 compiles the plugin. `src/mainDefy.cpp` lines 353 to 381 register it after Combos and before Autoshift and the key role manager. The plugin consumes mapped overlay keys, so their keycodes must not appear in the normal keyboard bitmap. It requires no host enable packet.

The following paths use `libraries/kaleidoscope_adapter/kaleidoscope` at `9b1fc45`. The keycodes follow `src/Kaleidoscope-Ranges.h` lines 23 to 68. Packet types, values and transitions come from `src/kaleidoscope/plugin/OverlayKeyDygma.cpp` lines 45 to 204 and its header lines 34 to 46.

| Source | Type | Value and timing |
| --- | --- | --- |
| `54112` overlay key, tap | 1 | First down and up are silent. Send 1 after more than 100 ms since release. No later release packet. |
| `54112` overlay key, hold | 1 | Send 2 after more than 200 ms down, then 0 on release. |
| `54112` overlay key, double tap | 1 | A second press while waiting for the single tap immediately sends 3. Its release sends 0. |
| Layer notification | 2 | Send the most recently activated layer index. Layer zero is valid. |
| `54113` simple tap | 3 | Send 1 on press and 0 on release. |
| `54114` simple hold | 4 | Send 2 on press and 0 on release. |

There is one gesture state shared by all `54112` bindings. The simple keys bypass it. `src/kaleidoscope/Runtime.h` line 121 uses wrapping unsigned subtraction and strict `>`. At a 1 ms cadence the first eligible hold tick is 201 ms and the first eligible tap tick is 101 ms. `Runtime.cpp` lines 39 to 51 scan keys before calling `beforeReportingState`. A release or second press seen on the first overdue cycle can therefore win over timer expiry. The plugin has no display lifetime or LED restoration timer.

### Events from other plugins

* `CombosDygma.cpp` lines 158 to 168 exclude overlay keys as combo members. Its action filter at lines 88 to 97 allows overlay codes. A combo can therefore produce an overlay gesture through the rewritten or deferred action path.
* `Superkeys/Actions/ActionsDriver.cpp` lines 103 to 130 and `DynamicMacros.cpp` lines 33 to 56 inject selected actions through `handleKeyswitchEvent`. In `src/kaleidoscope/key_events.cpp` lines 87 to 129, injected events still reach plugin hooks. OverlayKey checks the mapped code and edge without rejecting injected events. Check synthetic presses and releases separately. The Superkey action handler can inject a press alone, so a matching release cannot be inferred from that call.

## Layer events

The plugin attempts an initial type 2 notification once when BLE is connected or TinyUSB is mounted. It sets its flag before sending and never clears it on host disconnect. Every `onLayerChange` separately attempts a notification. These paths can repeat the same value. The layer index is the last item in activation order, independent of its numerical rank.

* `src/kaleidoscope/layers.cpp` lines 151 to 216 always notify on a move. Activation of an already active layer and deactivation of an inactive layer return early. Removing a lower layer can notify without changing the top layer.
* `src/kaleidoscope/plugin/LayerFocus.cpp` lines 35 to 74 route Focus edits through these same functions. A `layer.state` write first moves to zero, deactivates zero, then activates each selected layer in ascending order. This can produce intermediate notifications.
* **Stock edge case.** `src/kaleidoscope/layers.h` line 109 indexes the activation array at count minus one without an empty check. The temporary empty stack above has no defined layer byte. The Rust port uses zero for an empty stack. The observed descriptor cannot settle the value emitted by a particular binary.

## Transport boundaries

In `libraries` at `10edd2a`, `KeyboardioHID/src/hidDefy.cpp` lines 101 to 173 queue reports when USB is mounted or BLE is connected. A suspended USB device requests wake and skips enqueueing that triggering report. The tagged `src/mainDefy.cpp` yield loop calls `SendLastReport`, which selects BLE if connected, otherwise USB. The plugin does not check delivery. Source calls alone cannot establish successful receipt by Lens.

The nRF HID setup installs no USB output callback. In `libraries/Arduino/libraries/Adafruit_TinyUSB_Arduino` at `492de6f`, `src/class/hid/hid_device.c` lines 330 to 352 handle a control `SET_REPORT` and strip a matching ID when present. `src/arduino/hid/Adafruit_USBD_HID.cpp` lines 79 to 81 and 219 to 231 leave the callback null and return without forwarding the data. The advertised output field provides no evidence for uploading lighting overlays over USB.

For BLE, `libraries/Ble_composite_dev` at `01ea9ab` defines 200 byte input and output values in `ble_hid_service.h`. Its `ble_hid_service.c` registers raw report 5 and calls `callBackRawHID` for received raw data. The overlay plugin sends the same three payload bytes padded to 200 bytes when connected over BLE. The separate `KeyboardioHID/src/MultiReport/RawHID.cpp` stream buffers incoming text and flushes outgoing text over BLE. In the pinned Kaleidoscope tree, `src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.h` selects that stream when BLE is initialised and otherwise returns `Serial`. `src/kaleidoscope/plugin/FocusSerial.cpp` reads that selected stream. BLE behaviour remains untested.

## Rust USB delivery

The [keyboard](../crates/defy-core/src/keyboard.rs) emits three byte payloads automatically. The [gesture state](../crates/defy-core/src/keyboard/lens.rs) observes press and release edges before resolving overdue timers. A timer can request a scan when the matrix has not changed. Both physical halves retain their stock key packets. The Neuron resolves the active mapping, consumes the Lens codes and handles combos, Superkeys and macro actions.

The [Focus path](../crates/defy-core/src/focus.rs) applies each accepted layer operation in order. A move always reports, including a repeated move or a default layer write. An inactive removal and a repeated activation stay silent. A state write reports zero for both the move to zero and the temporarily empty stack, then each selected layer in ascending order. The final top drives [wired layer lighting](lighting-stock.md#asynchronous-wired-delivery). A change of effect alone sends no Lens event.

[Injected layer changes](bazecor-focus.md#injected-layer-actions) use the ordinary HID queue so a forced keyboard report cannot overtake its layer notification. Playback waits for older layer events to leave the separate Lens queue. Both routes update delivery state only after a successful write. A repeated move also queues a mode refresh for the stock halves when the layer effect is selected.

The [USB queue](../firmware/neuron-wireless/src/lens.rs) has 16 entries separate from the ordinary HID reports. The writer prioritises ordinary reports when choosing the next transfer. It never interrupts a blocked transfer just to prioritise another report. A successful write records the last layer and outstanding holds. USB acceptance cannot establish whether Bazecor processed the event.

The [in place compaction](focus-timing.md#in-place-lens-compaction) uses a fixed capacity `heapless::Deque` and a single Embassy `WakerRegistration`. The workspace already used this version of heapless through Embassy. The queue and reader run on the same executor. The reader checks for an event and registers its waker in one poll. Enqueue drops the queue borrow before waking the reader. The report already held by the writer stays outside the queue.

A full queue takes one backwards pass over the original 16 entries. A bit mask starts with the incoming group. Each previously unseen group moves to the front, ahead of entries still to visit. This restores chronological order among the survivors. The incoming event goes last. Tests cover all 16 wrap positions, repeated overflow, both hold releases followed by a tap, the final layer and cancellation after wake.

The following are Rust recovery choices.

* On overflow, keep the latest event per type in relative order, retaining a separate type 1 release so a newer tap cannot displace it. Intermediate taps and layer changes can be lost under sustained pressure.
* Report the initial layer after the four ordinary release reports. Across reset or suspend discard pending gestures, close previously sent holds on return and resend a layer if its last write was missed. An interrupted Focus reply restores only the final layer. A held Lens key that triggers permitted remote wake can be observed on the resumed scan.
* Balance Superkey taps and release macro holds on end or cancellation. Repeated macro presses of the same held Lens code coalesce. These policies need physical comparison.

The [USB tests](../firmware/neuron-wireless/tests/usb/lighting.rs) check exact 64 byte packets, strict timing, blocked writes, resume, half timeout and synthetic edges. The [socket tests](../firmware/neuron-wireless/tests/usb/sockets/lighting_wired.rs) check both wiring orders alongside lighting. Run `direnv exec . cargo test --locked -p neuron-wireless --test usb` and `direnv exec . cargo test --locked -p defy-core lens`. No live Lens session was opened. [Bazecor version gating](lighting-bazecor.md#layer-lens-over-raw-hid) still applies. Bluetooth delivery remains open.

## Bursts during colour transfers

The [staggered socket tests](../firmware/neuron-wireless/tests/usb/sockets/tables.rs) at `6e89c99` interleave four key slots per hand with each of 84 CDC upload chunks and 84 readback packets. The delayed hand alternates. Momentary layer 1, simple hold and simple tap generate eight notifications per chunk. The tests compare every delivered 64 byte report including padding and the complete `colormap.map` reply.

| HID host behaviour | Reports per drain | Reports received | Intermediate events lost |
| --- | ---: | ---: | ---: |
| Ready each burst | 8 | 1,344 | 0 |
| Block for two bursts | 16 | 1,344 | 0 |
| Block for three bursts | 10 | 560 | 784 |

In the last case, the host accepts the pending write followed by three latest events at compaction and six later edges. The release events and return to the base layer survive each drain. The [paired ARM replay](focus-timing.md#layer-lens-bursts) uses only two event types, so the same 24 event total yields nine reports there. These are deliberate overload cases. No USB polling rate or Bazecor rendering delay was measured.
