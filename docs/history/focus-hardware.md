# Defy Wireless hardware and pairing commands

The [2.6.0 application](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/mainDefy.cpp#L370-L380) registers KeyboardFocus and RadioManager. The observations below come from their pinned implementations and static analysis of the published half image. No live commands were sent.

## Hardware queries

The [Focus handler](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/universalModules/Focus.cpp#L96-L135) sends a decimal value for each bare query. Each setter reads one unsigned byte and returns an empty frame. [dygma-focus 0.5.1](https://github.com/mbwilding/keyboard-focus/blob/c5fe46e7977a522d292b0e022c5195c177f890dc/crates/focus/src/api.rs#L891-L896) marks both calls as TODO. [Bazecor backup](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/backup/Backup.ts#L173-L215) excludes hardware commands.

### `hardware.side_power`

The [static flag](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.cpp#L129-L155) starts at zero. It records the last power request. A zero drives both active low reset lines low. Any nonzero byte releases both lines by configuring inputs without pulls and records one. The [separate reset routines](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.cpp#L825-L876) bypass the flag. A zero reading can coexist with working halves.

[Bazecor's virtual Defy](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/hardware-virtual/DefyWireless.ts#L143-L154) supplies one. Its [API guide](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/FOCUS_API.md#L1030-L1033) calls the command unsupported. Use the firmware semantics for the flag. Keep [P0.28 and P0.29](../../keyboards/dygma/defy/neuron-wireless/src/main.rs) as inputs until physical reset verification. Pin samples contribute to host status independently.

### `hardware.keyscanInterval`

The [manager](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.cpp#L241-L283) initialises the variable to 15 and reloads a single byte from EEPROM. On a write it broadcasts command 11 with that one byte, updates its cache and commits storage regardless of delivery. A read reports the cache. The reviewed setup code does not resend this interval on connection. No time unit or measured change of scan rate is established.

The initialisation check reserves one byte but reads a 16 bit temporary and compares it with `0x00FF`. [EEPROM.get](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/EEPROM/EEPROM.h#L62-L70) copies the full type width. Two erased bytes give `0xFFFF`, so the check can fail and the final single byte read can yield 255. Treat 15 as a Rust initial value. The actual setting on the connected keyboard is unknown.

## `wireless.rf.syncPairing`

**A bare command can change both halves.** The [radio handler](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/RF_manager/Radio_manager.cpp#L122-L136) calls `rfgw_addr_suggest()` at end of line and broadcasts command 50 with four little endian address bytes. The handler sends no response body. A nonempty argument skips the broadcast. An empty reply gives no evidence of delivery, pairing or persistence.

* [Bazecor 1.13.0](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/FOCUS_API.md#L1597-L1600) expects both sides connected by cable. The firmware handler has no such guard. [Preferences](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/renderer/views/Preferences.tsx#L696-L714) displays success when the call resolves without checking a result. [Device.command](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/comms/Device.ts#L281-L312) can return a cached value.
* Bazecor [calls selected names without arguments](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/backup/Backup.ts#L250-L257) during backup. This explains the [empty entry in the public Defy export](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/defaultBackups/Defy-wireless-backup.json#L747-L750). Omit this action from automatic discovery and restore.
* The [legacy method](https://github.com/mbwilding/keyboard-focus/blob/c5fe46e7977a522d292b0e022c5195c177f890dc/crates/focus/src/api.rs#L1200-L1205) sends the bare command and [expects a boolean](https://github.com/mbwilding/keyboard-focus/blob/c5fe46e7977a522d292b0e022c5195c177f890dc/crates/focus/src/api.rs#L247-L259). It can report `EmptyResponseError` after a real pairing request. Never retry based on this error.

## SPI and half evidence

The [command IDs](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/Communications_protocol.h#L29-L76) are decimal. [CommunicationsN2](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/CommunicationsN2.cpp#L626-L644) offers the packet to both sides. [Each connected side](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/common/Communications_side.cpp#L366-L382) routes a copy through its current transport. The [wired model](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/com_models/Communication_model_wired.cpp#L87-L102) accepts broadcast device zero and substitutes sender five. Preserve [handshake and status](../../crates/dygma-split-link/src/wired.rs) when queuing additional packets.

Use the [published half disassembly procedure](../stock-half.md#reproduce-the-trace) with hexadecimal file offsets. The reviewed callback registrations at `10D78..119C6`, `15522..157C6` and `16312..163A8` showed no command 11 handler. A successful interval readback cannot prove the half applies it.

For command 50, the comparison at `155D6` and insertion at `156B4` use `0x32`. The callback pointer at `1580C` is `0x10019C45`, mapping to `14C44` after removing the Thumb bit and image base. The callback copies four payload bytes, returns early on zero and checks the stored bytes. The changed path at `14C92..14CA2` marks the buffer dirty and copies the new value. It calls `B588` and then `13940`. Treat the address change as potentially persistent. This static trace does not establish a successful write on the installed halves.

## Rust behaviour

The [Focus parser](../../crates/keyboard-settings/src/lib.rs) exposes the initial `hardware.side_power` latch value of zero as read only. It ignores writes. Neither reset line is driven. Pairing stays absent from help and no request can queue an RF address.

The interval starts at 15 and uses the low byte of one unsigned 16 bit decimal argument. The [bridge](../../keyboards/dygma/defy/neuron-wireless/src/bridge.rs) offers the latest completed setting to connected halves on its next housekeeping tick. Each [wired peer](../../crates/dygma-split-link/src/wired.rs) sends its queued interval after any pending handshake and host status. Multiple pending values coalesce. A disconnect or restarted handshake drops pending delivery. The cache lives in RAM. It is neither an acknowledgement from the half nor a timing measurement.

The [emulated CDC test](../../keyboards/dygma/defy/neuron-wireless/tests/usb/typing.rs) checks both outgoing SPI packets, absence of additional traffic after blocked actions and continued Ctrl+P input. The [wired tests](../../crates/dygma-split-link/tests/wired.rs) cover ordering, byte limits and reconnect. Neither test depends on hardware.

## Released hardware handler

The [QEMU replay](../../qemu/connection-guest/src/hardware.rs) enters the release at 0x4374C, stubs help, end of line, numeric input and output, the packet sink and the commit callback. Both [side version getters](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.cpp#L835-L848) sent zero. Rust now returns `0 0` from `hardware.side_ver` even when the wired diagnostic cache has version packets.

For all 65,536 interval inputs the release called command 11 with the low byte, stored it in the cache and at offset 1895 in RAM, and requested one commit. Only changed bytes set dirty. The released getter at 0x44238 returned the same byte. This tests the value after numeric parsing. The [RF replay](../../keyboards/dygma/defy/neuron-wireless/tests/usb/rf.rs) checks interleaved scan and battery edits in order on both queues. Reconnection repeats only the battery setting.
