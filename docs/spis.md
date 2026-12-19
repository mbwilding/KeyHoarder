# Wired halves on the Wireless Neuron

This is a source trace for Defy 2.6.0. The PCB revision, electrical levels, clock rate and first transactions remain unmeasured. Keep the [startup](startup.md) and [recovery](recovery.md) requirements in force.

## Pins and line settings

[The production selection](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/common.h#L37-L88) is Neuron 2 v1.1. [SpiPort.h](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Spi_slave/SpiPort.h#L43-L83) supplies the pins. The generic `APP_SPIS_*` values in `sdk_config.h` do not select this wiring. The halves supply the clock, active low chip select and MOSI. The Neuron returns MISO.

| Interface | SCK | CSn | MOSI | MISO |
| --- | --- | --- | --- | --- |
| SPIS1 | P0.17 | P0.03 | P0.20 | P0.00 |
| SPIS2 | P0.01 | P0.02 | P0.11 | P1.09 |

Keep P0.00 and P0.01 available for SPI. An external low frequency crystal would conflict with those pins. The v1.0 map differs, including reset outputs on pins used for these clocks on v1.1.

* [SpiPort.cpp](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Spi_slave/SpiPort.cpp#L38-L55) selects mode 1 on both instances. SCK idles low and data is sampled on falling edges.
* [Spi_slave.cpp](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Spi_slave/Spi_slave.cpp#L145-L185) selects MSB first, specifies 4 MHz and disables the optional interrupt pin. The [slave HAL](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/NRf_platform/hal/mcu/nrf52/hal_ll_nrf528xx_spi.c#L393-L452) applies mode and bit order. The [released half](stock-half.md) requests 2 MHz. The master controls the actual frequency.
* [SDK configuration](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/sdk_config.h#L2451-L2504) enables SPIS1 and SPIS2 with IRQ priority 6 and both DEF and ORC set to `0xFF`. In Nordic SDK `17.1.0_ddde560`, `modules/nrfx/drivers/include/nrfx_spis.h` defines the chip select pull and MISO drive defaults. `modules/nrfx/drivers/src/nrfx_spis.c` lines 194 to 239 configure all four pins without pulls, using standard drive `S0S1`. The [Rust adapter](../keyboards/dygma/defy/neuron-wireless/src/spis.rs) matches these settings with the pin configuration in `embassy-nrf` 0.11.0 `Spis::new_inner`.

## Reset and startup order

See the [release disassembly and timing replay](spis-timing.md). Buffer submission and hardware readiness are separate steps.

1. [Stock setup](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/mainDefy.cpp#L391-L416) initialises the RF host API, checks the voltage and configures GPIO. [The voltage routine](https://github.com/Dygmalab/NeuronWireless_defy/blob/2fa34ead601bb6f257e3a9cb644f1125f73ba323/src/mainDefy.cpp#L456-L486) attempts to write UICR REGOUT0 for 3.3 V and reset the MCU if the field differs. Leave UICR untouched. Verify actual supplies and logic levels independently.
2. The application enables pull ups for the active low Neuron reset and boot buttons on P0.18 and P0.15. It drives both half resets low, `SIDE_NRESET_1` on P0.28 and `SIDE_NRESET_2` on P0.29. It then calls the [watchdog wrapper](startup.md#watchdog-and-clock-handoff), disabled in the tagged configuration, and starts [communications](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/CommunicationsN2.cpp#L279-L308), including [both SPI ports](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/CommunicationsN2.cpp#L156-L163).
3. [KeyboardNrf::setup](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.cpp#L792-L817) releases both resets by switching to inputs without pulls. Never drive these lines high. [Side power control](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.cpp#L137-L155) controls reset. This code provides no evidence of a separate switched supply.

The [explicit reset helpers](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.cpp#L850-L878) assert low for 10 ms and wait 50 ms after release. Startup uses the initialisation sequence above without those fixed delays. The right reset helper uses line 1, while the right wired presence check reads line 2. Keep the lines numbered until measured. Identify the logical hand from packets.

## First traffic

Arm independent RX and TX buffers in RAM on both ports before releasing either reset. The [stock link](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Spi_slave/link/spi_link_slave.c#L178-L265) starts with READY. Each transfer clocks the response prepared in advance. Allow two header bytes and four 32 byte slots, 130 bytes total. Preserve the actual received length. [Completion handling](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Spi_slave/link/spi_link_slave.c#L1036-L1075) finishes TX before interpreting RX. Rearm promptly without waiting for USB.

The [port assignment](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/CommunicationsN2.cpp#L180-L239) uses the first packet's device ID. The [side handshake](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/common/Communications_side.cpp#L143-L251) sends IS_ALIVE, retries after 100 ms awaiting CONNECTED and replies with CONNECTED. The callback requests configuration and reports host status. Each completed transfer marks activity for the [link timeout](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Spi_slave/link/spi_link_slave.c#L1135-L1192) of 1000 ms, independent of packet CRC. See the [synthetic replay](defy-2.6.0.md#host-replay).

## Checks before relying on this path

* Confirm the PCB, external pulls and line to connector mapping. Check reset levels with one half absent and with battery power. Verify both reset inputs for the wired status byte.
* On an approved spare, capture reset release, first chip select, clock edges, transfer lengths and minimum gaps for each half. Compare traffic with replay, including BUSY, partial transfers and reconnection.
* Check simultaneous traffic under USB load. Measure rearm latency and distinguish missed transfers from overreads. Confirm independent timeouts release held keys even while the other port remains busy.

## Embassy integration

[Main](../keyboards/dygma/defy/neuron-wireless/src/main.rs) joins a pair of [socket loops](../keyboards/dygma/defy/neuron-wireless/src/bridge.rs), housekeeping and USB on the same executor. The [interrupt handoff](spis-comparison.md#sustained-staggered-traffic) uses two static 130 byte RX banks and one 34 byte TX buffer per socket. Three predictable headers and one completed bank can wait for the async task while the interrupt handler rearms the socket. Only the prepared reply is exposed to EasyDMA. Extra clocks return `0xFF`. RX overflow discards the transfer. Short frames use the received byte count so bytes left from a previous frame cannot complete them. The bridge gives both sockets a chance to rearm before decoding slots. It alternates hands when both have data and checks both buses between slots, during dense scans and at the end of a full batch. [Housekeeping](history/focus-timing.md#arrivals-during-housekeeping-scans) snapshots the matrix, releases the controller borrow and polls the sockets every eight processed positions until both have completed. It [polls both sockets again](history/focus-timing.md#servicing-both-sockets-before-usb) after housekeeping and before USB. A completion wakes the executor for deferred slot dispatch. See the [staggered replay](spis-timing.md#staggered-arrivals-and-usb-contention) for USB limits. Each valid slot can produce a USB report before the next slot changes the matrix. Idle scans skip unchanged keys and USB resume forces a fresh scan.

RTC1 uses interrupt priority 6. The default build requests the internal RC clock. The [trial build](spis-timing.md#clock-and-reset-follow-up) can inherit a running RC or crystal source. Housekeeping samples both reset inputs with no pulls and requests a 1 ms delay between checks. Only two high inputs indicate both halves wired. Unlike stock startup, this build never asserts either reset. A half could begin clocking before both ports are ready. Confirm the board revision and startup sequence before adding reset control.

After 1000 ms of silence the controller releases the affected keys and resets the link, including a partially started handshake. **An already armed transfer retains its previous reply** until the half clocks it out. Do not cancel an active exchange or mutate DMA buffers. Resuming a cancelled exchange is unsupported. The [fresh presence poll](stock-half.md#reconnect-limits) consumes only the header. The [lost grant retry](stock-half.md#lost-grant-recovery) is verified only in simulation. The interrupt wakes the executor to process the received data and prepare any deferred reply. Measure the gap required under simultaneous traffic and USB load before relying on this scheduling.

Run `cargo test --locked -p dygma-neuron-wireless --test usb`. [Socket tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets.rs) exercise both asynchronous loops with synthetic completions across timer wrap, including a stalled exchange, short input and overflow. [Typing tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/typing.rs) inject completed frames into the same bridge with a simulated Embassy USB host. These tests do not model electrical signalling, DMA timing or interrupt delivery.

## Wired lifecycle and wake

The [lifecycle replay](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/lifecycle.rs) exercises either hand first with both socket assignments. In each case one half completes the handshake and sends 32 rapid taps. The other joins a held chord and keeps polling during a one second timeout. Only the absent key releases. Reconnection, suspend, a tap during sleep, resume and final release are checked against expected 30 byte HID reports. The fixtures capture descriptors. The input sequences are synthetic.

In pinned `10edd2a:KeyboardioHID/src/hidDefy.cpp` the nRF report path calls TinyUSB remote wake while suspended. The [Rust USB task](../crates/usb-composite/src/lib.rs) requests wake on a new press only with current configuration and host permission. Matrix history survives a forced rescan. A held key cannot wake twice across immediate resuspension. Resume sends neutral reports first and the next scan restores held keys. Taps released before that scan can be lost.

The [wake replay](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/wake.rs) covers either hand, disabled or withdrawn permission, deconfiguration, reset, power loss while polling resume, unsupported wake and a pending wake across a power pulse. Bus events have priority. A second removal check runs before initiating wake. Only Embassy's cancel safe resume wait races key input. A started remote wake runs to completion. In locked `embassy-nrf` 0.11.0 `usb/mod.rs` lines 368 to 400 the low power path waits for reset, resume or USBWUALLOWED between paired erratum calls. VBUS loss alone may leave it waiting indefinitely. The sockets still ran in the simulated pending case. Electrical wake, host policy, sleep current and actual stock half behaviour remain unverified.

## Hardware acceptance record

Keep all rows open until stage 3 recovery evidence and explicit trial approval. Record board revision, image SHA256, cold or warm entry, host and each failure with the result.

| Trial | Required observations |
| --- | --- |
| Neither half | Clock and watchdog handoff, USB enumeration, Focus, reboot and recovery |
| Each socket alone with either hand | Reset levels, presence, handshake, held key on connection, rapid taps and release |
| Both socket assignments | Simultaneous and staggered traffic under USB load, minimum rearm slack per socket and missed CS counts |
| Hotplug and power | Independent timeout releases, reconnection, lost grant retry, power interruption and fresh configuration |
| Sleep | Host resume and permitted key wake, denied wake, resuspension, no stuck reports |

Stop on reset, enumeration, recovery, power or input failure. Use only the reviewed rollback path.
