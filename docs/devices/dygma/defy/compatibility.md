# Defy Wireless compatibility with Dygma 2.6.0

This reference covers the Defy with a Wireless Neuron and the Dygma 2.6.0 settings format. For installation, backups and recovery, use the [Defy guide](../defy.md).

## Device identification

| Property | Expected value on stock 2.6.0 |
| --- | --- |
| USB product and ID | `DYGMA DEFY`, `35ef:0012` |
| Hardware model | `Defy-wireless` |
| Controller | nRF52833, 512 KiB flash and 128 KiB RAM |
| Focus `version` | `v2.6.0` |
| Focus `hardware.firmware` | `v2.2.1` for the Neuron component |

The two version fields refer to different components. Check the model and loader layout before installing. A matching USB ID or version alone cannot establish whether an image fits.

The [stock USB configuration](../../../../fixtures/defy-usb/descriptors.bin) includes CDC serial and HID interface 2. The [report descriptor](../../../../fixtures/defy-usb/report_descriptor.bin) assigns reports 1 to 5 to keyboard, mouse, consumer, system and raw HID. Endpoint `0x83` delivers 64 byte input reports at 1 ms intervals.

The installer uses Focus over CDC serial for stock migration. After installation the [KeyHoarder configuration protocol](../../../config-protocol.md) uses a separate HID interface. Save a Bazecor backup before migrating. KeyHoarder and Bazecor use different backup formats.

## Memory and startup

The [flash map](memory.md) separates the application from the Nordic MBR, S140, RF host, settings and loader. Preserve the existing radio components. The supported N2 layout places the loader at `0x77000`. Other layouts can place storage at different addresses. Never assume that a matching application version makes an erase safe.

The RF host reserves RADIO, TIMER3 and SWI5. Register its clock, PPI and timer callbacks before selecting the radio mode. The RF gateway and the S140 Bluetooth stack cannot run together. Reset the controller to switch from the RF gateway to Bluetooth.

## Half connections

The [Neuron SPI adapter](../../../../firmware/dygma/defy/neuron-wireless/src/spis.rs) uses these pins on the v1.1 board. Confirm the board revision before changing pin configuration. P0.28 and P0.29 are active low reset lines.

| Socket | MISO | MOSI | SCK | CS |
| --- | --- | --- | --- | --- |
| SPIS1 | P0.00 | P0.20 | P0.17 | P0.03 |
| SPIS2 | P1.09 | P0.11 | P0.01 | P0.02 |

The Neuron assigns each side during registration. A half can use either socket. The [wired protocol](wired-protocol.md) describes transfers, timeouts and reconnects.

| Route | Left ID | Right ID | Neuron ID |
| --- | --- | --- | --- |
| Cable | 1 | 2 | 5 |
| RF | 3 | 4 | 6 |
| Bluetooth relay | 9 | 10 | 8 |

A [packet](../../../../crates/dygma/protocol/src/lib.rs) contains a command, device ID, length, CRC and up to 28 payload bytes. Bit 7 of the length indicates more data. CRC8 uses polynomial `0x07`, initial value zero and the most significant bit first. Include the header with the CRC field zeroed and the declared payload. Exclude slot padding. The RF gateway adds `44 50` before the packet and omits padding.

The 2.6.0 `HAS_KEYS` message (10) carries five row bytes. Bit `i` maps to column `i` on the left and `15 − i` on the right. The first matrix after registration includes keys already held.

## Upstream references

* Dygma [Defy 2.6.0 application](https://github.com/Dygmalab/NeuronWireless_defy/tree/Defy_v2.6.0) and [firmware release](https://github.com/Dygmalab/Firmware-release/releases/tag/Defy_v2.6.0)
* Dygma [Neuron libraries](https://github.com/Dygmalab/NeuronWirelessLibs/tree/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136) and [Defy communications](https://github.com/Dygmalab/DefyCommunications/tree/bd2d9b0f94764b793dd5e9f46671c403ccbdec02)
* Dygma [Neuron firmware updater](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/nRF-flasher.js)
