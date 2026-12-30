# Configuration protocol

Desktop, Android and web clients share one protocol across HID and Bluetooth GATT.

| Client | Live editing |
| --- | --- |
| [Desktop app](../crates/config-client/src/hid.rs) | Native HID through `hidraw` on Linux and `hidapi` on Windows and macOS |
| [Browser](../apps/configurator/src/device/web/transport.rs) | WebHID for USB and paired HID devices, Web Bluetooth for the configuration service. **Connect** appears when either API is available. |
| [Android](../apps/android/kotlin) | USB host access to the configuration interface or Bluetooth GATT on a paired device |

The browser has no WebUSB fallback for live editing. [STM32 DFU](../installers/src/dfu/web.rs) uses WebUSB to access the bootloader. The [Defy installer](../installers/src/dygma/web.rs) uses Web Serial for stock firmware and loader operations. The [browser test](../apps/configurator/tests/web.cjs) checks that discovery never requests WebUSB, even when WebHID is unavailable.

USB vendor and product IDs narrow the [catalogue](keyboards.md#registry) to candidate keyboards. The [connection check](../apps/configurator/src/app/session.rs) uses `Describe` to identify the model and [validate its settings layout](../crates/config-client/src/model.rs) before loading settings. An unknown or incompatible device stops the connection.

## Interface

The device has two USB interfaces. Interface 0 is the keyboard HID with the stock report descriptor minus vendor report 5, on IN `0x81`. Interface 1 is the configuration HID with no subclass, usage page `0xFF60`, usage `0x61`. It has 64 byte input and output reports without report IDs, carried on interrupt endpoints `0x82` IN and `0x01` OUT at 1 ms. Configuration traffic therefore never shares an endpoint with keyboard, mouse or consumer reports. The [descriptor test](../firmware/targets/defy-wireless/tests/usb/main.rs) checks the full configuration descriptor and the new report descriptor byte for byte.

Use one configuration client per keyboard at a time. The [configuration service](../crates/config-protocol/src/gatt.rs) uses UUID `43f5d816-1b02-47cc-807e-26474781a72c`, advertised in the scan response. On a paired, encrypted link, subscribe to notifications on characteristic `43f5d817-1b02-47cc-807e-26474781a72c`, then write each 20 byte frame with response. Replies and events use notifications on that characteristic. The existing Bluetooth HID path uses report ID 5. Both paths carry the same frames. The [Bluetooth adapter](../crates/usb-composite/src/bluetooth/configuration.rs) restricts loader and maintenance operations to USB.

## Frames and messages

The [`config-protocol`](../crates/config-protocol/src/lib.rs) crate is shared by the firmware and every client. Each report is one frame. The five header bytes hold flags (first, last, event), a 16 bit request ID, a sequence number and the payload length. USB carries up to 59 payload bytes per frame. [Bluetooth](../crates/config-protocol/src/bluetooth.rs) carries up to 15 payload bytes per 20 byte frame. GATT transfers the frame without a report ID.

A message is a postcard encoding of a request, response or event, split across frames. Messages are limited to 512 bytes and table slices to 448 bytes. A frame out of sequence, from another request or past the limit drops the partial message, and the next first frame starts cleanly.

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
| `WatchKeys` | Starts or stops the `Keys` and `Overlay` events. Off at the start of every session |
| `ReadScreenStatus` | Current Bluetooth slot and signal, lock indicators, right link signal and screen synchronisation state |
| `WriteScreen` | Replace one live screen layout after validating component types, bounds and any artwork |
| `WatchTelemetry` | Subscribe to changes in each side’s link, battery, voltage and optional firmware version |
| `WatchBattery` | Subscribe to or stop the `Battery` event on builds with a battery. Off at session start |
| `Telemetry`, `RefreshBattery`, `State` | Side connection, battery and engine state readbacks |
| `Diagnostics` | SPI and settings page snapshots in builds with those features |
| `Save`, `SaveStatus` | The settings store state; a save replies once it has verified or failed |
| `Loader(Status \| Arm \| Confirm)` | N2 entry; in key confirmed builds, arm, press the top left key, then confirm |
| `Maintenance(RestartController)` | Acknowledge, detach HID and restart the Neuron. Unsaved changes are lost. |
| `Maintenance(RestartHalves)` | Acknowledge and pulse both scanner reset lines. The controller stays on USB. |
| `Maintenance(RightRecovery(step))` | Arm, press the top left key, check status and confirm to open the right scanner service. A loader confirmation cannot be reused. |
| `Maintenance(LeftRecovery(step))` | Arm, press the top right key, check status and confirm to open the left scanner service. The confirmation works with the left scanner offline. |
| `Maintenance(UpdateHalves(step))` | Arm, tap the top left key, check status and confirm to open an [update of both halves](devices/dygma/defy.md#update-keyhoarder). If the left half is not connected, the top right key confirms. The session updates the scanners only. |

Maintenance is appended to the request list. Unsupported builds reject it. A reply acknowledges a request and does not confirm a successful restart. Verify the new HID session or the two wired links afterwards. None of the maintenance requests writes flash.

The colour table uses one byte per LED over HID. Offsets and lengths must be even. Each byte is a palette index from 0 to 15. An invalid index rejects the entire write. The [stored representation](settings-store.md#record) packs two indices per byte.

The [settings schema](../crates/keyboard-settings/src/settings.rs) supplies names such as `caps_word.idle_timeout_ms` and `lighting.wired.key_brightness`. Match the firmware and Configurator builds. Read the advertised fields on connection and use their indices only for that session. A board without strips omits both underglow fields. A board without animations omits the speed control and rejects those effects.

Events are frames with the event flag and ID 0. The firmware queues up to eight layer changes for the editor and drops the oldest on overflow. Event 1 is reserved. Layer, save, held keys and battery retain IDs 0, 2, 3 and 4. Telemetry uses ID 5, voltage uses ID 6 and Overlay uses ID 7. Controllers without voltage reporting still reserve ID 6. The queue clears when the host configures the device again, and the current layer follows as a fresh event.

The `Overlay { toggle, held }` event reports a resolved action to a `WatchKeys` subscriber. The desktop app toggles all views together when `toggle` is true or `held` changes from false to true. A single event toggles at most once. Releasing the key resets hold detection for that keyboard. Pending taps combine by parity and the most recent held state wins. The browser ignores this event.

The desktop app derives typing speed and keystroke labels from `Keys` changes, the current layer and the connected keyboard’s layout. The event reports physical positions. It does not contain the text an application receives.

While subscribed with `WatchKeys`, a client receives `Keys` as 16 bytes. Each matrix row occupies a little endian `u16`. Column zero is the low bit. Ignore unused columns and rows. Use [key_bit](../crates/config-protocol/src/lib.rs) to map a keymap position to its byte and mask. The first switch in the second row uses bit zero of byte 2 on both the Voyager Classic and Defy, even though their keymap indices are 12 and 16 respectively.

A change marks the bitmap pending and the next send carries the state at that moment, so a slow reader sees the latest state and never fills the queue. KeyHoarder subscribes after loading settings and keeps the subscription across page changes. It starts the editor on the layer returned by `Layers`. A new `Layer` event updates the editor without sending a command back. Repeated reports of the same layer leave a manual selection alone.

### Loading a keyboard

After `Describe`, the Configurator requests a snapshot of live settings, including unsaved edits. One `ReadRecord` request returns consecutive messages with the same request ID. Each message starts its own frame sequence. The client checks offsets, a constant total and the 8192 byte protocol limit. It checks the length and CRC32 against the snapshot before decoding. A partial or changed record cannot populate the cache.

The Neuron encodes and checksums the record in 64 byte pieces, servicing other tasks between pieces. A Defy scanner abandons its cable after 16 blank retries. Keep uninterrupted Neuron work well under 2 ms. The [scanner simulation](../firmware/boards/defy-half/tests.rs) checks that short repeated delays preserve typing and lighting. A 2.7 ms stall can interrupt the simulated link. Actual timing depends on hardware and load.

The Configurator keeps up to four records in memory. A matching device description, chip ID, length and checksum skip the stream on reload. Layer state, save status, battery telemetry and event subscriptions still refresh. USB HID and paired Bluetooth use the same requests.

### Screens

[Section 14](settings-store.md#record) in the live record advertises the nice!view editor. A client reads both screen layouts from that record. Devices without the section reject the screen requests. The editor uses normal layer and battery events and requests additional status once per second while open.

`WriteScreen` carries the side and up to 505 bytes for that half. The first byte holds the display flags and identifies which optional pages and artwork follow the main page. Each page has an occupancy bitmap followed by the components in drawing order, including any custom sizes and text. Unchanged secondary pages use the firmware defaults. The configurator still sends the original 49 or 493 byte messages when connected to version 1 firmware.

The controller applies the edit only after reassembly. It compares live and saved CRC32 values reported by the right half and transfers changed layouts in authenticated chunks. The right keeps displaying its previous layout until the complete replacement is valid. A matching live copy only needs a commit request. `Save` confirms the left flash write. The right confirms its own write by reporting the verified saved checksum.

### Battery and link events

A battery capable keyboard receives `WatchTelemetry` and an initial `Telemetry` request. Subsequent changes to link, level and status arrive as events. Pending changes coalesce into the latest snapshot. Subscription does not increase the physical sampling rate. Reconnect to establish a new subscription.

Boards built with the `usb-composite/voltage` feature send `Voltage` (event 6) to a `WatchTelemetry` subscriber. The two unsigned 16 bit values are the latest left and right readings in millivolts. Zero means unavailable. A single battery uses the first value. The controller sends available values on subscription, then coalesces changes. Voltage changes alone do not trigger a percentage event.

The Defy scanner reports the percentage and two bytes of voltage in little endian order in its battery level packet on cable, RF and docked Bluetooth. A missing sample clears the voltage. The Configurator displays volts to three decimal places.

On the Defy, starting either battery subscription schedules a level request for each active RF half using the KeyHoarder session protocol. An incoming level cancels the request. A missing reply allows one retry after a second. The initial snapshot can still contain the cached level. A corrected percentage arrives as an event. `RefreshBattery` requests charging status separately.

Older firmware can reject `WatchTelemetry`. The Configurator then uses `WatchBattery`, which omits the link type. It requests a fresh `Telemetry` snapshot after a battery event, on opening the keyboard menu or the Battery tab, or when the user chooses **Refresh status**. If another event arrives during a read, the Configurator drops the outdated reply and requests one more snapshot. A link change alone can go unnoticed until the next read.

A split board reports left and right independently. A single battery uses the first slot. The client treats missing percentages as unknown. Boards without battery support omit the battery controls.

## Firmware

The [handler](../crates/usb-composite/src/config.rs) owns the configuration in one task. It waits on configuration frames and queued events. Each request goes through the typed `Model` setters, then the keyscan interval, alias rebuild and engine update, and only then is the reply sent, so a stalled host never delays an edit. Saves reply once they have verified or failed, and loader entry follows its reply. The frame assembler resets with each USB session, so a request cut by a reset never completes.
