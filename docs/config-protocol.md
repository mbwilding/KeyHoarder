# Configuration protocol

Desktop tools use HID. The browser prefers WebHID and uses WebUSB when WebHID is unavailable. Both transports carry the same requests, replies and events. Focus and its CDC interface were removed on 20 December 2026.

## Interface

The device has three interfaces. Interface 0 is the keyboard HID with the stock report descriptor minus vendor report 5, on IN `0x81`. Interface 1 is the configuration HID with no subclass, usage page `0xFF60`, usage `0x61`. It has 64 byte input and output reports without report IDs, carried on interrupt endpoints `0x82` IN and `0x01` OUT at 1 ms. Configuration traffic therefore never shares an endpoint with keyboard, mouse or consumer reports. The [descriptor test](../firmware/dygma/defy/neuron-wireless/tests/usb/main.rs) checks the full configuration descriptor and the new report descriptor byte for byte.

Interface 2 uses vendor class `0xff`, subclass `0x60` and protocol `0x61`. The [browser adapter](../apps/configurator/src/device/web/bulk.rs) checks the keyboard identity and looks for a single matching interface with one 64 byte bulk endpoint in each direction. It reads endpoint addresses from the descriptors and claims only that interface. The Configurator requires firmware with compact reads on every transport.

Use one configuration client at a time. The first frame on a different transport discards any partial request, clears live subscriptions and cancels pending confirmation. Responses and events follow the selected transport. The [USB tests](../firmware/dygma/defy/neuron-wireless/tests/usb/webusb.rs) exercise keyboard input alongside bulk transfers and reject requests split between interfaces.

## Frames and messages

The [`config-protocol`](../crates/config-protocol/src/lib.rs) crate is shared by the firmware and every client. Each report is one frame. Its header holds flags (first, last, event), a 16 bit request ID, a sequence number and the payload length, followed by up to 59 payload bytes. A message is a postcard encoding of a request, response or event, split across frames. Messages are limited to 512 bytes and table slices to 448 bytes. A frame out of sequence, from another request or past the limit drops the partial message, and the next first frame starts cleanly.

| Request | Reply |
| --- | --- |
| `Describe` | Protocol version, firmware version, keyboard, rows, columns, layer limit, scalar count, table lengths and the layer name length |
| `Snapshot` | Live record length and CRC32, available field IDs, current layer and save state |
| `ReadRecord` | Stream of `Record` replies carrying offset, total length and up to 448 bytes each |
| `ReadTable`, `WriteTable` | Slices of keys, multi-action entries, chords, macros, palette or colors. Word tables are little endian and must be word aligned |
| `ScalarInfo`, `ReadScalar`, `WriteScalar` | Name, range and value of each setting supported by the current board. Out of range writes are rejected |
| `ReadLayerName`, `WriteLayerName` | Up to 12 bytes of UTF-8 per layer |
| `ReadMode`, `WriteMode` | LED mode, 0 to 10 |
| `Layers`, `MoveToLayer` | Displayed layer and active mask, or a move |
| `ReadDefaultLayer`, `WriteDefaultLayer` | The layer the keyboard starts on |
| `ReadKeyscan`, `WriteKeyscan` | Stored scan interval from the original protocol. Current KeyHoarder scanners ignore it. |
| `ActivateLayer`, `DeactivateLayer`, `SetLayers`, `StepMode`, `TriggerMacro` | Live actions |
| `WatchKeys` | Starts or stops the `Keys` event. Off at the start of every session |
| `WatchBattery` | Subscribe to or stop the `Battery` event on builds with a battery. Off at session start |
| `Telemetry`, `RefreshBattery`, `State` | Side connection, battery and engine state readbacks |
| `Diagnostics` | SPI and settings page snapshots in builds with those features |
| `Save`, `SaveStatus` | The settings store state; a save replies once it has verified or failed |
| `Loader(Status \| Arm \| Confirm)` | N2 entry; in key confirmed builds, arm, press the top left key, then confirm |
| `Maintenance(RestartController)` | Acknowledge, detach HID and restart the Neuron. Unsaved changes are lost. |
| `Maintenance(RestartHalves)` | Acknowledge and pulse both scanner reset lines. The controller stays on USB. |
| `Maintenance(RightRecovery(step))` | Arm, press the top left key, check status and confirm to open the [right scanner service](neuron-flash.md#guarded-scanner-recovery). A loader confirmation cannot be reused. |
| `Maintenance(LeftRecovery(step))` | Arm, press the top right key, check status and confirm to open the left scanner service. The confirmation works with the left scanner offline. |
| `Maintenance(UpdateDefy(step))` | Arm, tap the top left key, check status and confirm to open a [coordinated update](neuron-flash.md#coordinated-defy-update). If the left half is not connected, the top right key confirms. The session updates the scanners only. |

Maintenance is appended to the request list. Unsupported builds reject it. A reply acknowledges a request and does not confirm a successful restart. Verify the new HID session or the two wired links afterwards. None of the maintenance requests writes flash.

The colour table uses one byte per LED over HID. Offsets and lengths must be even. Each byte is a palette index from 0 to 15. An invalid index rejects the entire write. The [stored representation](settings-store.md#record) packs two indices per byte.

The [settings schema](../crates/keyboard-settings/src/settings.rs) supplies names such as `caps_word.idle_timeout_ms` and `lighting.wired.key_brightness`. Match the firmware and Configurator builds. Read the advertised fields on connection and use their indices only for that session. A board without strips omits both underglow fields. A board without animations omits the speed control and rejects those effects.

Events are frames with the event flag and ID 0. The firmware queues up to eight layer changes for the editor and drops the oldest on overflow. Event 1 is reserved. Layer, save, held keys and battery retain IDs 0, 2, 3 and 4. The queue clears when the host configures the device again, and the current layer follows as a fresh event.

While subscribed with `WatchKeys`, a client receives `Keys` as 16 bytes. Each matrix row occupies a little endian `u16`. Column zero is the low bit. Ignore unused columns and rows. Use [key_bit](../crates/config-protocol/src/lib.rs) to map a keymap position to its byte and mask. The first switch in the second row uses bit zero of byte 2 on both the Voyager and Defy, even though their keymap indices are 12 and 16 respectively.

A change marks the bitmap pending and the next send carries the state at that moment, so a slow reader sees the latest state and never fills the queue. KeyHoarder subscribes after loading settings and keeps the subscription across page changes. It starts the editor on the layer returned by `Layers`. A new `Layer` event updates the editor without sending a command back. Repeated reports of the same layer leave a manual selection alone.

### Loading a keyboard

After `Describe`, the Configurator requests a snapshot of live settings, including unsaved edits. One `ReadRecord` request returns consecutive messages with the same request ID. Each message starts its own frame sequence. The client checks offsets, a constant total and the 8192 byte protocol limit. It checks the length and CRC32 against the snapshot before decoding. A partial or changed record cannot populate the cache.

The Neuron encodes and checksums the record in 64 byte pieces and lets its other tasks run between them. A Defy half leaves its cable after 16 blank retries and goes dark until it rejoins. In the [half simulation](../firmware/dygma/defy/rp2040/src/board/tests.rs) one stall of 2.4 ms was harmless, 2.7 ms sometimes dropped the cable and 5 ms always did. Keep any uninterrupted Neuron work well under 2 ms. On hardware a single pass took about 7 ms including USB, against 2 ms for a small request, and still dropped both cables. In the emulator, scaled by that measurement, the longest piece takes about 0.35 ms.

The Configurator keeps up to four records in memory. A matching device description, chip ID, length and checksum skip the stream on reload. Layer state, save status, battery telemetry and event subscriptions still refresh. USB HID, USB bulk and authenticated Bluetooth use the same requests.

### Battery events

Set `battery = true` in the manifest’s `[features]` section for a board with battery readings. It defaults to false independently of `wireless`. The USB build includes the publisher and subscription state only for such boards. Other builds reject `WatchBattery` and `RefreshBattery` as unsupported. The shared protocol keeps the same numeric tags on both builds.

Battery models must acknowledge `WatchBattery` and return the initial `Telemetry` snapshot before KeyHoarder finishes connecting. A rejected subscription fails the connection. A change in either half’s reported percentage, status or connection sends the latest values for both halves without another request. Repeated samples stay silent and pending changes share one snapshot. USB reconfiguration clears the subscription. This does not sample a battery or make a half report more frequently.

For a split keyboard the two readings are left and right. A single keyboard reports its battery in the first slot. KeyHoarder ignores the second slot for that model in both the initial snapshot and later events.

## Firmware

The [handler](../crates/usb-composite/src/config.rs) owns the configuration in one task. It waits on configuration frames and queued events. Each request goes through the typed `Model` setters, then the keyscan interval, alias rebuild and engine update, and only then is the reply sent, so a stalled host never delays an edit. Saves reply once they have verified or failed, and loader entry follows its reply. The frame assembler resets with each USB session, so a request cut by a reset never completes.

Without Focus the ordinary image is 82,776 bytes, 19,472 smaller than with both protocols.

## Tests

- **Protocol crate.** Frames split and reassemble at every boundary length. Bad sequences, foreign IDs and overflow are rejected and the assembler recovers. Every request and response round trips through postcard.
- **USB sessions.** The [`usb-sim` sessions](../firmware/dygma/defy/neuron-wireless/tests/usb/config.rs) cover:
  - describe, and tables written and read back by offset and whole table;
  - scalar ranges and layer names;
  - malformed, misaligned and oversized requests;
  - a layer move with its pushed event;
  - save and loader replies on a host build without storage or a loader.
