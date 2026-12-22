# Defy Wireless Neuron 2.6.0 evidence

## Device observations

On 17 December 2026 the connected keyboard enumerated as `DYGMA DEFY`, USB `35ef:0012`. Focus over CDC ACM at 115200 baud returned the following values.

| Query | Response |
| --- | --- |
| `version` | `v2.6.0` |
| `hardware.firmware` | `v2.2.1`, the Neuron version defined in the tagged Makefile |
| `hardware.version` | `Defy-wireless` |
| `hardware.chip_info` | nRF52833, 512 KiB flash, 128 KiB RAM. Unique ID omitted. |

The Linux USB [device and configuration descriptors](../fixtures/defy-usb/descriptors.bin) contain CDC control and data interfaces plus HID interface 2. HID IN uses endpoint `0x83`, 64 bytes, 1 ms. The [HID report descriptor](../fixtures/defy-usb/report_descriptor.bin) is 236 bytes. Report IDs 1 through 5 cover keyboard, mouse, consumer, system and raw HID. No serial string, keystrokes or settings were captured.

Focus `help` exposes settings and upgrade commands. There is no advertised Neuron flash dump command. [Dygma's flasher](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/nRF-flasher.js) describes a CRC check and update commands. It does not document reading back the image. No SWD probe was visible. A separate read through SWD depends on physical access and the chip's debug protection. Stop if access is protected.

## Source revisions

The [tagged application](https://github.com/Dygmalab/NeuronWireless_defy/tree/Defy_v2.6.0) uses Kaleidoscope, the Nordic SDK, TinyUSB and a precompiled RF host. Inspect these Git objects under `official/NeuronWireless_defy`. The Kaleidoscope repository moved after the release.

| Local repository | Revision for 2.6.0 |
| --- | --- |
| `.` | `2fa34ead601bb6f257e3a9cb644f1125f73ba323` |
| `libraries` | `10edd2a74eda112bb76fdafa1a11aa5d4a3a0136` |
| `libraries/NeuronLedLibrary` | `d81eb705d01ffc0c7f3b3b85b0cc1453850c79cb` |
| `libraries/NeuronLedLibrary/LedModeSerializable` | `2ba2c6c81a0a50a2db357aa0a0cb92d96dce9cef` |
| `libraries/Communications` | `bd2d9b0f94764b793dd5e9f46671c403ccbdec02` |
| `libraries/kaleidoscope_adapter/kaleidoscope` | `9b1fc45010916327337cd3275094ed904bab3cbd` |
| `libraries/rf_host_device/rf_host_device` | `983721e1e6842bf4b51d4a8786db109f493c2fa5` |

```sh
src=official/NeuronWireless_defy
git -C "$src" show Defy_v2.6.0:src/mainDefy.cpp
git -C "$src/libraries" show 10edd2a:Spi_slave/link/spi_link_slave.c
git -C "$src/libraries/Communications" show bd2d9b0:src/device/neuron/common/Communications_side.cpp
git -C "$src/libraries/kaleidoscope_adapter/kaleidoscope" show 9b1fc45:src/kaleidoscope/device/dygma/keyboardManager/universalModules/Hand.cpp
```

## Repeat the release check

Only [Wireless_neuron.hex](https://github.com/Dygmalab/Firmware-release/blob/5c1481774b8b17c68daf6d7106c6aa80e4e7adca/Defy/Wireless%20Neuron/2.6.0/Wireless_neuron.hex) is needed from the release. Its SHA256 is `786e733734d1680d2929b780a0007c140bf91345a5ca5a790627b90125c19678`. The local RF HEX matches the copy at the tagged revision. Its SHA256 is `1a9b8c07926a14e1cec39ec3fff27792c893f36adb46f2675b9692b9d1d44171`.

```sh
release='official/Firmware-release/Defy/Wireless Neuron/2.6.0/Wireless_neuron.hex'
radio=official/NeuronWireless_defy/libraries/rf_host_device/rf_host_device/bin/rf_host_device.hex
cargo inspect-neuron "$release" "$radio"
```

The tool reads files only. An optional third argument accepts a private 512 KiB flash dump starting at address zero and compares the released bytes. It also reads the MBR bootloader pointer at `0xFF8` to model tagged storage and flags an overlap with the sized erase. An erased pointer leaves the layout unresolved because UICR lies outside the dump. Keep any dump outside Git. The RF image uses extended segment addresses and the release uses extended linear addresses. Compare decoded bytes at their addresses.

The release spans `0x27000..0x52758` (178,008 bytes). Its RF prefix matches all 23,760 bytes of the RF component followed by 4,912 bytes of `0xFF`. RF vectors give SP `0x20009400` and reset `0x287F5`. Application vectors give SP `0x20020000` and reset `0x4C935`.

The release contains both version strings. In `src/hid_report_descriptor.cpp` the USB builder replaces the BLE descriptor's raw HID tail. Concatenating the 200 bytes at `0x500E8` and the 36 bytes at `0x500C4` reproduced all 236 bytes captured from the keyboard. This verifies the advertised report layout. The installed flash contents remain unverified.

## Memory and startup

Ranges exclude the end address. The first four flash rows follow the tagged README and `build/init/device/nRF52833_QIAA/flash.ld`.

| Range | Owner |
| --- | --- |
| `0x00000..0x01000` | Nordic MBR |
| `0x01000..0x27000` | S140. The tagged entry point names 7.2.0 and the [installed CRC matched](neuron-flash.md#s140-comparison). |
| `0x27000..0x2E000` | RF host and padding |
| `0x2E000..0x72000` | Tagged application link range |
| `0x20009400..0x20020000` | Application RAM |

**The storage boundary is unverified.** The tag reserves two EEPROM pages and three FDS pages below the bootloader. The linker implies a bootloader at `0x77000`. A comment in `libraries/EEPROM/EEPROM.cpp` says `0x75000`. Actual storage placement depends on the bootloader address. The newer checkout at `c6ee25a` uses four EEPROM pages and ends the application at `0x70000`. The [current Rust memory map](memory.md#bluetooth-and-settings-pages) stops the application at `0x6B000`. The owner’s unit matched the historical loader and upper MBR pointer. Confirm storage and erase ranges on any other unit.

The RF host README reserves RADIO, TIMER3 and SWI5. Its API table starts at `0x27200`. The tagged `rf_host_device_api.c` supplies high frequency clock start and stop, PPI allocation and millisecond callbacks. Registration precedes radio mode selection. The RF gateway and an enabled S140 stack are mutually exclusive. The RF gateway requires a reset to switch to BLE.

## Half protocol

* The tagged `src/common.h` selects board v1.1. Verify the PCB before driving pins. In `Spi_slave/SpiPort.h`, SPIS1 uses P0.00, P0.20, P0.17, P0.03 and SPIS2 uses P1.09, P0.11, P0.01, P0.02 in MISO, MOSI, SCK, CS order. Side resets are P0.28 and P0.29, active low.
* `Spi_slave/SpiPort.cpp` and `Spi_slave.cpp` configure mode 1, MSB first. The halves clock transfers. Link messages have total length and type bytes, then up to four 32 byte slots. Each completed transfer refreshes the 1000 ms SPI disconnect timer.
* `Communications_protocol.h` defines command, device, length with more flag in bit 7, then CRC. The payload holds up to 28 bytes. `CRC/CRC_wrapper.cpp` uses polynomial `0x07`, initial zero, MSB first. Cover the header with CRC zeroed and only the declared payload. RF pipe data starts with `44 50` and omits slot padding. These are RF gateway bytes, not the physical radio protocol.
* `CommunicationsN2.cpp` assigns sides dynamically. Device IDs for left and right are 1 and 2 over wire, 3 and 4 over RF, 9 and 10 for BLE routing. The matching Neuron sender IDs are 5, 6 and 8. A BLE routing peer can relay the other half over SPI.
* `Communications_side.cpp` sends `IS_ALIVE` (1), waits up to 100 ms for `CONNECTED` (2), then replies with `CONNECTED`. On connection, request `CONFIGURATION` (51) with one zero byte and send `HOST_CONNECTION` (52). Its bytes are host connected, BLE initialised, both halves wired and zero. The newer checkout inverts the third byte.
* Tagged `Hand.cpp` copies five bytes for `HAS_KEYS` (10). `KeyboardManager.cpp` maps bit `i` to column `i` on the left and `15 − i` on the right. The [released half binary](stock-half.md) declares exactly five bytes, matching the Rust decoder. The newer checkout uses five 16 bit rows.

## Host replay

`cargo test --locked --test replay` uses synthetic frames. The link prepares a reply one transaction ahead. The controller test simplifies the exchange. The [socket replay](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets.rs) includes the stock `FF FF` preflight poll, `02 01` request, grant poll, `22 03` with one slot and confirmation poll. A read request `02 02` prepares DATA for the following transfer. The Rust model rejects partial slots and coalesces repeated pending requests. Test these choices against real captures.

The connection acknowledgement goes to the initiating half. Configuration and status go to all connected halves. The third status byte comes from the conjunction of the two reset pin levels in tagged `KeyboardManager.cpp`, independent of handshake state.

The maps follow `KEYMAPS` in `src/mainDefy.cpp` and the thumb permutations in `PER_KEY_DATA_STACKED` in `src/keyboard_config.h`. Keyboard report 1 has a modifier byte and 28 bitmap bytes after the ID. The four leading padding bits give ordinary usages their own bit index. Tagged `KeyboardioHID/src/MultiReport/Keyboard.cpp` releases ordinary keys before changing modifiers and adding newly pressed keys. Report 3 carries four little endian 16 bit consumer usages. The Rust model rebuilds these from held positions. Exact behaviour for duplicate usages and simultaneous consumer changes still needs comparison with stock.

## Embassy USB comparison

Run `cargo test --locked -p dygma-neuron-wireless --test usb` to exercise the application with a simulated USB controller. These results describe host tests. Physical enumeration, timing and compatibility with Bazecor remain unverified.

| Field | Stock capture | Embassy USB 0.6 |
| --- | --- | --- |
| Device descriptor | 18 bytes | Exact match |
| Configuration | 100 bytes | 108 bytes including an extra HID interface association |
| HID version | 1.11 | 1.10 |
| HID report descriptor | 236 bytes | Exact match using the captured bytes |
| CDC notification | IN 0x81, 8 bytes, 16 ms | Matches |
| CDC data | OUT 0x01, IN 0x82, 64 bytes | Matches |
| HID input | IN 0x83, 64 bytes, 1 ms | Matches |

Embassy emits an association for each function when composite associations are enabled. Keeping these enabled groups the CDC interfaces. Its HID writer advertises 1.10. The test checks every configuration byte with those two differences accounted for. The custom CDC function preserves the stock functional descriptors and notification interval. The serial test uses synthetic device ID words.

The simulated host receives a Ctrl+P chord from two synthetic SPI peers. Losing the left peer releases Ctrl while P stays down. Reconfiguration and resume clear queued input and send released keyboard, consumer, mouse and system reports. A full queue can lose intermediate events. The next matrix scan prioritises clearing held state and resending current keys.

The prototype advertises [77 stock Focus commands](history/bazecor-focus.md#coverage-and-remaining-work) with factory information present. Configuration changes are volatile. It identifies its own firmware version. CDC line changes never invoke the bootloader. LED bits and one pending raw output are available to firmware consumers. [Wired input and host authorised remote wake](spis.md#wired-lifecycle-and-wake) pass synthetic tests. [Physical lighting](lighting-stock.md) and automatic [Layer Lens notifications](history/lighting-hid.md) remain incomplete. Before hardware use, review recovery and startup as described in [stage 3](../PLAN.md#3-establish-safe-startup-and-recovery).
