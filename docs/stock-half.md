# Defy 2.6.0 wired half

The [published keyscanner image](https://github.com/Dygmalab/Firmware-release/releases/download/Defy_v2.6.0/keyscanner.bin) is separate from the [Neuron release](https://github.com/Dygmalab/Firmware-release/releases/tag/Defy_v2.6.0). The observations below come from static analysis of that half image and the tagged [Neuron sources](spis.md). The installed halves were connected during the [failed Rust trial](physical-recovery.md#first-wired-rust-trial). Their binaries have not been read. The [QEMU registration replay](spis-timing.md#registration-after-the-first-hardware-trial) uses the published image.

## Reproduce the trace

Keep the download in the ignored release directory. The file has 220,928 bytes. This session used the existing LLVM tools with no changes to the Rust workspace dependencies. All offsets below are hexadecimal **file offsets**, including the package header. For the RP2040 application add `0x10005000` to a file offset for its execution address. Ignore data pools when reading the linear disassembly. Other parts of the package need their own mapping.

```sh
half='official/Firmware-release/Defy/Wireless Neuron/2.6.0/keyscanner.bin'
echo "ce6512eb2eea0f8669357e074ebb335ee3dc1698445ce0db55a467012924f25d  $half" | sha256sum -c -
mkdir -p target/half
llvm-objcopy -I binary -O elf32-littlearm -B arm \
  --rename-section .data=.text,alloc,load,readonly,code,contents "$half" target/half/half.elf
llvm-objdump --triple=thumbv6m-none-eabi -d --no-show-raw-insn target/half/half.elf >target/half/dis
```

## Startup and clock

1. The vector at `1100` has SP `20042000` and reset word `100061F7`. Follow `11F6` through `121E` to main at `14B8`. Setup at `13C4` calls clock setup via `3384` and initialises communications at `10D78`. The calls at `113C6` and `113CA` initialise wired then radio communications.
2. Distinguish the wired configuration at `1628C..162D2` from the other SPI client at `15624`. The wired path uses GPIO 21 for CS, reads 2,000,000 from `16418`, sets format bytes `02 01` and passes the configuration to `12BF4`. The path via `3164`, `31B8`, `3BBC` and `44C0` programs eight bits, phase 1 and polarity 0 using tables at `20E0C` and `20E10`. This matches Neuron mode 1. The slave's 4 MHz configuration does not set the clock.
3. Clock setup at `4DDC` requests a 60 MHz system clock. The path through `7890..78FC` selects a 48 MHz peripheral clock. The divider routine at `B450..B4F4` uses clock index 6, prescale 2 and SCR 11 for this request. This gives 48 MHz ÷ 24 = **2 MHz**. See the [Pico SDK divider implementation](https://github.com/raspberrypi/pico-sdk/blob/2.1.1/src/rp2_common/hardware_spi/spi.c) for comparison. This is a prediction for that clock path.
4. The loop at `14C4..14EA` runs the scanner before communications. Follow `1073C` to `16128`, then `12DBC` and the state table at `21764`. The runner services the link before the application handshake. There is also a dispatch path at `128AC`. The loop alone does not establish reset to first CS time. The [divider search inside each fresh open](spis-timing.md#minimum-interval-on-the-normal-half-path) gives a conditional lower bound on the interval between separate CS assertions.

At 2 MHz the shift time is 4 µs per byte. Two bytes take 8 µs, one slot with header takes 136 µs and four slots with header take 520 µs. These exclude pauses within CS, GPIO overhead and scheduling. **None of these durations is a rearm budget.** The shortest interval that matters for Embassy starts when CS rises and ends at the next falling edge on that socket.

## Transactions

Each row describes a separate CS assertion. Replies are prepared in advance. The half clocks reads with `FF` filler via `32EC`, `3BCC` and the transfer paths around `3FF4` and `4682`. All byte values below are hexadecimal.

| Half action | MOSI | What the half uses from MISO | File offsets |
| --- | --- | --- | --- |
| Initial or reconnect presence | FF FF | Successful completion with byte 1 in 01 through FE. No payload read | `1300C..13050`, `12330..12388` |
| Check before sending | FF FF | OK 80, READY 82 or DATA_READY 85 permits send | `12420..124AA` |
| Request send | 02 01 | Valid presence | `12E46..12E94` |
| Wait for grant | FF FF | 80 advances, 81 or 84 returns to status processing | `12E96..12ED8` |
| Write data | length 03 then slots | Check presence during header, continue under same CS | `126B4..1270C`, `12EE0` |
| Confirm write | FF FF | 80 or 83 retires the pending write | `12F18`, `12FDC..13008` |
| Check for replies | FF FF | 85 requests a read, 84 repeats status | `12780..128A8` |
| Request read | 02 02 | Valid presence | `12F40..12F8E` |
| Read reply | FF throughout | Read two bytes, then length minus two for DATA 03 under the same CS | `12598..125FC`, `12F96` |

## Deadlines and handshake

The wired fields at `162BC..162C6` map through `12C96..12CBC` to the link timers. The timer path `3678` → `3C04` → `4808` converts milliseconds to microseconds. Timer processing depends on when the state machine runs.

| Interval | Owner and purpose |
| --- | --- |
| 100 ms | Half idle status poll at `1239C..1241C`. Queued output and the packet more bit can cause earlier service. |
| 400 ms | Half link failure deadline when replies stop being valid. Expiry clears buffers, enters state 13 and emits event 2 at `12DEA..12E40`. |
| 1000 ms | Half disconnected recheck. Event 1 marks presence. Event 2 clears application queues and connection flags at `1610C` and `16024`. |
| 300 ms | Half waits for IS_ALIVE after sending its own empty command 1 at `15D8E..15DF2`. |
| 1000 ms | Half waits for CONNECTED after sending empty command 2 at `15D5C..15D88` and `15DF4..15E36`. Timeout is checked before the reply at `15E54..15EAC`. |
| 100 ms | [Neuron handshake retry](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/common/Communications_side.cpp#L24-L26) starts when IS_ALIVE is queued. Rust coalesces probes and times retries from the read request. A delayed read can shift this deadline. |
| 1000 ms | Neuron link silence deadline on each socket. The stock poll processes activity before expiry. Rust expires the old session before processing a transfer at the deadline. |

An online half receiving IS_ALIVE returns to discovery at `15F66` and `15FEE..16002`. It sends IS_ALIVE again. The Neuron's shorter retry gives it another chance to answer CONNECTED. On the CONNECTED reply at `15EC8..15EDC` the half marks its matrix dirty. The scan at `FE7E` and `FEC4..FEF8` prepares command 10 with **five declared bytes**, including keys already held. The wired sender at `161C4..161E2` checksums the four header bytes plus the declared payload and queues a 32 byte slot. The [shared half code](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/keyScanner/CommunicationsKS.cpp#L66-L105) also responds to configuration with a host status request.

## Reconnect limits

[Stock link expiry](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Spi_slave/link/spi_link_slave.c#L1135-L1192) changes connection flags. The [wired model](https://github.com/Dygmalab/DefyCommunications/blob/bd2d9b0f94764b793dd5e9f46671c403ccbdec02/src/device/neuron/defyN2/com_models/Communication_model_wired.cpp#L136-L144) clears the outer queues. An already armed reply can survive. Rust resets its logical link and leaves the active DMA buffers alone.

* A fresh presence poll consumes a stale header. Even DATA only costs two bytes here. The next preflight poll gets a fresh response. [Socket replay](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets.rs) checks stale OK, DATA, ERR, DATA_READY and READY through the async loop, USB release and held key resynchronisation.
* A returning half already waiting for a grant can see stale OK. Rust rejects subsequent DATA without a current send request. [Controller replay](../crates/dygma-split-link/tests/replay.rs) checks the error and a clean retry, a rapid half restart and a Neuron restart while the half is online.
* A Neuron reboot **between SEND_START and the grant** can leave the half polling a new READY indefinitely. At `12ED4` a valid unexpected status branches to `12F10`, refreshes the failure timer and leaves state 5 unchanged. The original controller test at `e669135` modelled this potential stall for 1.5 seconds using synthetic 100 ms polls. It then injected a fresh handshake explicitly. The grant poll interval is illustrative. A new presence probe cannot be assumed. Verify reset sequencing before driving the half reset pins. Do not inject speculative grants or cancel live DMA.

Run `cargo test --locked --test replay --test spi --test usb`. The fixtures exercise Rust with scripted transfers. They do not execute vendor code or measure the bus.

### Lost grant recovery

The stock half treats BUSY (`84`) or ERR (`81`) in the grant wait at `12EC2..12ECC` as a transition through `130B4..130C2` to state 9. The table at `21764` takes state 9 to `12F3A` and then `12780`. Its status table at `21714` sends READY to `127DE` and back to state 1. Queued data can then retry preflight. The grant wait did not retire the write. The confirmation path at `12FFC..13006` does that for OK or OK_BUSY.

At `7ed01c5` a [fresh Rust link](../crates/dygma-protocol/src/spi.rs) with no queued reply returns READY on its first three consecutive `FF FF` polls and BUSY once on the fourth. This covers a new link after a silence timeout too. Any intervening request leaves startup handling. There is no grant until a new SEND_START. The threshold is a Rust design choice to leave the traced presence, preflight and request sequence unchanged. The request checks a valid response at `12E70..12E78`. A normal status poll and a grant wait look identical on MOSI, so an idle peer can see one extra BUSY. If the half misses that response it can still stall.

[Protocol tests](../crates/dygma-protocol/tests/spi.rs) check queued replies and send requests at different offsets. The [socket replay](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/lifecycle.rs) scripts the retry on each port while the other half holds a key. The queued write starts discovery, then fresh input after CONNECTED restores the chord. Both releases reach USB. This tests a proposed recovery against the traced branches. Verify actual retry and idle behaviour with stock halves before relying on it.
