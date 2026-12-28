# Defy 2.6.0 wired protocol

Each half clocks its own SPI connection to the Wireless Neuron. Use mode 1, eight bits per word and the most significant bit first. The nominal clock is 2 MHz. See the [socket pinout and packet format](compatibility.md#half-connections) and the [KeyHoarder SPI implementation](../../../../crates/dygma/protocol/src/spi.rs).

The [Y-shaped Wired Neuron](../../../../firmware/dygma/defy/neuron-wired/src/halves/rp2040.rs) uses the same framing. Its sender ID is 7, while the Wireless Neuron uses 5 over cable. The left and right scanners use 1 and 2 respectively. The wired controller sends host status after registration and skips radio setup.

## Transactions

The Neuron prepares each reply before the next chip select assertion. Each row describes a separate transfer. Values are hexadecimal. A status poll sends `FF FF`. For a presence check, the second reply byte must be between `01` and `FE` inclusive.

| Half action | MOSI | Expected reply or next action |
| --- | --- | --- |
| Check presence | `FF FF` | A valid status establishes presence. Ignore any pending payload. |
| Check before sending | `FF FF` | `80` OK, `82` READY or `85` DATA_READY permits a send request. |
| Request send | `02 01` | Check presence, then poll for a grant. |
| Wait for grant | `FF FF` | `80` grants the write. `81` ERR or `84` BUSY returns the half to status processing. |
| Write | Length, `03`, then slots | Keep chip select asserted across the header and slots. |
| Confirm write | `FF FF` | Only `80` or `83` OK_BUSY retires the pending write. |
| Check for replies | `FF FF` | `85` requests a read. Poll again after `84`. |
| Request read | `02 02` | Check presence, then clock the reply. |
| Read | `FF` throughout | Read the two byte header. For type `03`, clock the remaining bytes under the same chip select assertion. |

The length includes the header and up to four 32 byte slots. Reject partial slots. At 2 MHz the header takes 8 µs to shift and a full transfer takes 520 µs, excluding pauses. The time available to prepare the next reply runs from the rising chip select edge to the next falling edge on that socket.

## Deadlines and handshake

The following timings apply to [Dygma 2.6.0 halves](https://github.com/Dygmalab/Firmware-release/releases/tag/Defy_v2.6.0). KeyHoarder scanners also support a faster [wired mode](../../../../crates/dygma/protocol/src/lib.rs). Keep uninterrupted Neuron work well under 2 ms to preserve scanner service during [configuration reads](../../../config-protocol.md#loading-a-keyboard).

| Interval | Purpose |
| --- | --- |
| 100 ms | Idle half status poll. Queued data and the more flag can bring this forward. |
| 400 ms | Half link timeout without valid replies. Clear pending data and registration state. |
| 1 s | Disconnected half presence check. |
| 300 ms | Half waits for `IS_ALIVE` after sending command 1. |
| 1 s | Half waits for `CONNECTED` after sending command 2. |
| 100 ms | Neuron registration retry. KeyHoarder coalesces probes and times retries from the read request. |
| 1 s | Neuron silence timeout per stock socket. KeyHoarder expires the old session before processing a transfer at the deadline. |

An online half receiving `IS_ALIVE` restarts discovery. The Neuron acknowledges `CONNECTED` on the initiating socket. It requests `CONFIGURATION` (51) with one zero byte and sends `HOST_CONNECTION` (52) to connected halves. The four status bytes indicate host connection, Bluetooth initialisation, both halves wired and a reserved zero. The stock wired flag comes from the two reset lines. The first key report restores held positions.

See Dygma's [Neuron registration](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/common/Communications_side.cpp) and [scanner communications](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/keyScanner/CommunicationsKS.cpp).

## Scanner versions

After wired registration, each KeyHoarder half sends command 6 once, after pending keys and battery readings. The Neuron forwards its four little endian bytes through [HID telemetry](../../../config-protocol.md). In the decoded word, bits 31 to 28 carry the KeyHoarder tag `0xA`, bits 27 to 24 the major version, bits 23 to 16 the minor version and bits 15 to 0 the patch number. The [shared encoder and decoder](../../../../crates/keyboards/src/lib.rs) use the version of the scanner image.

The Configurator ignores untagged values and wireless readings. When a version is missing, the [halves installer](../../../../crates/dygma/half-loader/src/update/client.rs) can still compare the installed image with the download before writing.

## Reconnect limits

A [link timeout](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Spi_slave/link/spi_link_slave.c) clears logical state. A reply already armed for DMA can survive. Leave active DMA buffers intact. A fresh presence poll consumes the stale header. Reject a write that lacks a send request in the current session, even if the half received a stale OK.

If the Neuron restarts after a send request but before granting it, a half can wait indefinitely on READY. With no queued reply, KeyHoarder replies READY to the first three consecutive startup polls and BUSY to the fourth. BUSY lets a waiting half retry without dropping its queued write. A missed BUSY can still leave the half waiting. This recovery path has been tested with scripted transfers. Physical retry timing remains unverified.

## Tests

Run `cargo test --locked --test replay --test spi --test usb` from the repository root. The [protocol tests](../../../../crates/dygma/protocol/tests/spi.rs), [controller tests](../../../../crates/dygma/split-link/tests/replay.rs) and [socket tests](../../../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/lifecycle.rs) cover stale replies, lost grants and held keys across reconnects. Use hardware measurements to establish timing margins.
