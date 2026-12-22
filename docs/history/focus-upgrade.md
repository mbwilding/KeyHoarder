# Defy 2.6.0 Focus upgrade commands

The [captured help](../../fixtures/defy-usb/focus-help.txt) lists twelve upgrade commands. The [tagged Makefile][make] builds `Upgrade.cpp` and `KeyScannerFlasher.cpp`. [mainDefy.cpp][main] registers the plugin. This audit uses the pinned plugin revision `c6af0e8`, Bazecor 1.13.0 and dygma-focus 0.5.1. All findings come from source inspection. No hardware operation was attempted.

**Do not replay these commands on a keyboard.** The stock upgrade process can reset both halves, erase configuration or write firmware. Use the [documented Bazecor recovery sequence](../../README.md#return-to-stock) to return to stock. The [guarded Rust reboot](../n2-reboot.md) has separate activation and confirmation checks.

## Stock behaviour

[FocusSerial][focus] terminates a returned handler's response with `\r\n.\r\n` even when the handler reports an error. [Boolean fields][bool] are `true ` or `false `. An empty frame says nothing about success. A reboot may prevent a reply.

The [side enum][enum], [Bazecor implementation][side] and [Rust client enum][clientenum] agree on **0 for right and 1 for left**. Comments next to the [help strings][help] reverse those values. Side arguments select keyboard halves. They never identify the Neuron bootloader.

| Command | Stock result and effects |
| --- | --- |
| [`upgrade.start`][start] | Releases keyboard input, resets both halves, makes up to three attempts to contact both bootloaders and caches connection and validation results. Checks the left half and resets both again. Empty reply. |
| [`upgrade.neuron`][control] | Returns an error without a value unless the flashing flag is set. Otherwise requests the [EEPROM erase and reboot](../recovery.md#software-entry-can-erase-settings). |
| [`upgrade.end`][control] | Resets both halves even before activation. Code that would clear the flashing and activation flags is commented out. Empty reply. |
| [`upgrade.keyscanner.isConnected`][status] | Reads the selected side's cached bootloader handshake result. It starts false, independent of ordinary SPI typing. Missing or invalid side gives an empty reply. |
| [`upgrade.keyscanner.isBootloader`][status] | Returns the inverse of the cached program validation flag. Missing or invalid side gives an empty reply. [Initial values][defaults] make this true even for an absent or untested half. |
| [`upgrade.keyscanner.begin`][begin] | Requires flashing and a valid side. Selects that side, resets both halves and tries the selected bootloader up to three times. Returns a boolean after the attempt. Gate rejection gives an empty reply. |
| [`upgrade.keyscanner.isReady`][help] | Listed without an implementation. Empty reply. The [actual readiness query][control] is `upgrade.isReady`, which returns the flashing flag and is absent from help. |
| [`upgrade.keyscanner.getInfo`][info] | Requires flashing. Reads and caches the selected half's metadata and reads its seal. On success sends hardware version, flash start, program version, program CRC and true. Sends false on detected read failure. |
| [`upgrade.keyscanner.sendWrite`][write] | Requires flashing. Reads a binary packet, checks CRC, erases at an aligned boundary, writes to the selected half and compares the returned CRC. Returns a boolean after processing. |
| [`upgrade.keyscanner.validate`][finish] | Requests program validation from the half and returns a boolean. No flashing guard. |
| [`upgrade.keyscanner.finish`][finish] | Sends the finish command and returns a boolean. Resets both halves on success. No flashing guard. |
| [`upgrade.keyscanner.sendStart`][finish] | Requests validation and then a jump to the cached program start. Returns a boolean. No flashing guard. |

[Reset preparation][reset] initialises the bus and [drives both reset lines low][pins] for 10 ms before releasing them and waiting 50 ms. The [flasher][bus] uses Wire transactions. Keep these actions separate from ordinary SPIS handshakes.

The [start handler][start] can enable flashing automatically if the left program is invalid, the half is missing, no live left wired traffic appears within the [one second check][reset] or the reported version is zero. The [key hook][esc] can also enable flashing after a physical top left key press. Never assume an Escape confirmation is mandatory.

## Rust replies

The [Rust updater handlers](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/focus-protocol/src/upgrade.rs) leave the stock update path disabled. Only `upgrade.keyscanner.isConnected` appears in help among these twelve names. [Parser tests](../../crates/keyboard-settings/src/tests.rs) cover the following cases.

* For either valid side, `upgrade.keyscanner.isConnected` returns false even when both SPI peers are typing. No upgrade handshake has succeeded. `upgrade.keyscanner.isBootloader` returns an empty frame for unknown status. This deliberately avoids reporting the stock default true for an unprobed side.
* `upgrade.isReady` returns false. `upgrade.keyscanner.isReady`, `getInfo` and the extra `getWriteSize` probe return empty frames.
* Start, end, Neuron reboot and side selection return empty frames without changing state. Validate, finish and sendStart return false without any bus transactions. A binary sendWrite request receives a negative response as described below.

## Host behaviour

* [Bazecor setup][checks] calls `upgrade.start` and queries both sides using [uncached requests][nocache]. Hiding actions from help alone cannot prevent those requests. Its backup step writes 41 into the first custom key position. Even [disconnected results][checkflow] can reach that backup step. Normal progression requires both connection flags and a backup.
* A true left bootloader flag can [skip the Escape wait][skip]. Never report an upgrade connection from a typing connection. Keep the Rust updater unavailable. Treat the stock initial true bootloader result as a cache artefact, never as evidence that a half or the Neuron is in recovery.
* [Bazecor's side flasher][side] checks for a true connection and a true begin response before parsing five information fields. [Write handling][chunks] checks acknowledgement text, allows three retries and logs validation before proceeding to finish. [Neuron reset][neuron] checks for USB bootloader enumeration. A synthetic success reply cannot prove reset or recovery.
* [dygma-focus][client] sends start and Neuron requests without waiting. Its `upgrade_end()` sends **`upgrade.start` again**. It maps an empty keyscanner readiness reply to `DeviceNotReadyError`, reads info and finish as strings and leaves validate and sendStart unimplemented. Test this client only with [the in-memory loopback](bazecor-focus.md#legacy-rust-client).

## Binary framing

The [client method][client] sends only the command and a space. [Bazecor][chunks] follows that space with raw bytes and no line terminator. The [stock packet][write] has two [32 bit fields][packet], a 256 byte data array and a 32 bit CRC. The [reader][reader] expects all 268 bytes with a five second timeout. Bazecor also probes [`upgrade.keyscanner.getWriteSize`][size], absent from the pinned plugin. It falls back to 256 data bytes and can send a shorter final chunk. Never use LF inside that payload as a Focus command boundary.

The [Rust parser](../../crates/keyboard-settings/src/lib.rs) switches to binary discard mode at the space. For a declared length of 256 it consumes the eight byte header, 256 data bytes and four CRC bytes, replies false and resumes text parsing. For every other length it replies false immediately after the header and ignores subsequent input until the parser resets. This prevents padding from a fixed size sender being interpreted as text commands after a short chunk. No data goes to either half. A truncated packet can keep the parser waiting. A fresh USB session clears partial input. Check [emulated CDC behaviour](../../firmware/dygma/defy/neuron-wireless/tests/usb/main.rs) before changing these boundaries.

[make]: https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/build/Makefile#L307-L308
[main]: https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/mainDefy.cpp#L360-L375
[focus]: https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/plugin/FocusSerial.cpp#L35-L79
[bool]: https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/plugin/FocusSerial.h#L38-L46
[pins]: https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.cpp#L850-L883
[enum]: https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/KeyScannerFlasher.h#L27-L35
[bus]: https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/KeyScannerFlasher.cpp#L26-L119
[defaults]: https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.h#L37-L46
[packet]: https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/include/ApiBootloaderKeyscanner.h#L35-L38
[clientenum]: https://github.com/mbwilding/keyboard-focus/blob/c5fe46e7977a522d292b0e022c5195c177f890dc/crates/focus/src/enums.rs#L49-L52
[client]: https://github.com/mbwilding/keyboard-focus/blob/c5fe46e7977a522d292b0e022c5195c177f890dc/crates/focus/src/api.rs#L419-L467
[help]: https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L53-L69
[start]: https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L76-L128
[control]: https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L130-L148
[status]: https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L153-L191
[begin]: https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L193-L220
[info]: https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L222-L243
[write]: https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L245-L283
[finish]: https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L285-L315
[reset]: https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L320-L342
[reader]: https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L344-L380
[esc]: https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp#L389-L432
[checks]: https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/renderer/controller/DeviceChecks/actions.ts#L7-L76
[nocache]: https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/comms/Device.ts#L314-L327
[checkflow]: https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/renderer/controller/DeviceChecks/machine.ts#L153-L227
[skip]: https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/renderer/controller/FlashingProcedure/machine.ts#L65-L120
[side]: https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/flash/defyFlasher/sideFlasher.ts#L157-L202
[chunks]: https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/flash/defyFlasher/sideFlasher.ts#L255-L319
[size]: https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/flash/defyFlasher/sideFlasher.ts#L217-L253
[neuron]: https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/flash/defyFlasher/flash.ts#L124-L150
