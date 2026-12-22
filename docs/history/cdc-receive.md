# CDC receive with both SPI sockets active

**Keep the 32 byte input budget and the readback yield.** The [mock endpoint](../../qemu/replay-guests/examples/spis-replay/usb.rs) copies each new CDC packet on the CPU. The default Neuron application gives EasyDMA the caller's buffer and polls for completion. The cost depends on when the event arrives. Neither the mock copy time nor the shortest possible DMA loop establishes physical SPI slack.

## Packet readiness and completion

The [locked dependency](../../Cargo.lock) is `embassy-nrf` 0.11.0. The following references are to its `src/usb/mod.rs`. Addresses refer to the [default application](../memory.md#focus-candidate) with SHA256 beginning `5e38967e`. These are CDC bulk OUT 1 measurements. EP0 uses a different path.

1. The USBD handler at lines 70 to 83 clears EPDATA, acknowledges EPDATASTATUS, latches the ready bits and wakes the corresponding endpoint tasks. OUT 1 uses bit 17. The [device](../../firmware/dygma/defy/neuron-wireless/src/main.rs) gives USBD priority P2 and [both SPIS interrupts](../../firmware/dygma/defy/neuron-wireless/src/spis.rs) P6.
2. `EndpointOut::read` at lines 575 to 583 calls `wait_data_ready` at lines 499 to 524. It registers the waker, checks that the endpoint is enabled and waits for its bit. Pending returns control to the executor. Once ready, an atomic operation clears the bit. The device ELF briefly masks interrupts in waker registration at `0x385DC` and restores PRIMASK at `0x38614`. The ready bit clear at `0x32ECA` can retry.
3. `read_dma` at lines 526 to 547 rejects oversized packets. It writes the [CDC receive buffer](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/usb-composite/src/cdc.rs) address directly to PTR, sets MAXCNT equal to SIZE, clears ENDEPOUT and starts STARTEPOUT. It polls ENDEPOUT synchronously without a timeout, clears it and writes zero to SIZE to rearm OUT. Compiler fences at lines 729 to 735 bracket the transfer. The bulk receive path contains no CPU payload copy.
4. The polling loop leaves interrupts enabled. A SPI interrupt can wake the task but the [joined bridge](../../firmware/dygma/defy/neuron-wireless/src/main.rs) cannot rearm either socket until the USB poll returns. A ready HID write in the same [USB turn](../../crates/usb-composite/src/lib.rs) can add another synchronous DMA wait. Never cancel a transfer while the peripheral owns the buffer.

## Instruction comparison

The default ARM disassembly from `0x32EEE` through `0x32F32` has 17 instructions through STARTEPOUT, three per ENDEPOUT check at `0x32F22` and four after success. For a fitting packet this is **24 + 3 × unsuccessful checks**. Starting at the SIZE load at `0x32EFA` instead excludes four setup instructions. This count excludes the readiness path, interrupt service, memory stalls and bus arbitration.

The [Superkey phase replay](focus-timing.md#reproduce-the-phase-comparison) ran twice with identical results. Both sockets were active throughout 3,828 paired completions per run. The 1,184 upload turns contained 592 macro transitions and 1,184 HID reports. The [analyser](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/neuron-inspect/examples/trace/superkeys.rs) matched the return address of the OUT copy and checked each occurrence against the 4,658 byte upload schedule. A deliberate substitution of a different copy address at `0x2F718` failed on the second upload poll.

| Input during the upload poll | Turns per run | Instructions in the mock copy |
| --- | ---: | ---: |
| New 64 byte packet | 576 | 223 |
| New 50 byte packet | 8 | 204 |
| Buffered input, terminator or acknowledgement | 600 | 0 |

The earlier [full suite](focus-timing.md#where-the-time-went) measured 229 for the 64 byte copy. Use the copy cost from the same ELF as the wait being analysed. The isolated replay's 223 instruction count includes the four instruction `__aeabi_memcpy` shim. The caller's branch and surrounding mock bookkeeping remain outside it.

The following sensitivity calculation changes only the copy component of each observed wait. For each new packet subtract its measured copy cost and add the device DMA block count. Keep all other turns unchanged, then take each socket's maximum across the four delays. The chosen numbers of unsuccessful polls are illustrative. The calculation retains the mock's other USB work and omits real IRQ and readiness costs.

| Scenario | Case 69 socket 1 / 2 | Case 73 socket 1 / 2 |
| --- | ---: | ---: |
| Measured mock | 4,046 / 4,703 | 4,040 / 4,697 |
| Immediate completion | 3,847 / 4,504 | 3,841 / 4,498 |
| 64 unsuccessful checks | 4,039 / 4,696 | 4,033 / 4,690 |
| 128 unsuccessful checks | 4,231 / 4,888 | 4,225 / 4,882 |

At 67 unsuccessful checks the selected DMA block first exceeds the isolated full packet copy. This is an instruction count comparison only. Real latency and the number of failed checks remain unknown.

## Reproduce the copy trace

Use the [phase comparison commands](focus-timing.md#reproduce-the-phase-comparison) for the `0896be6` firmware and `5f32262` examples with the host analyser from `e2ddabb` or later. Keep `one-insn-per-tb=on`. Replace the final analyser invocation with `target/release/examples/focus-trace --receive 0x2f456`. This adds expected packet bytes and measured copy instructions to each row. Confirm the PC after the OUT `__aeabi_memcpy` call in the exact replay ELF if rebuilding with another toolchain. In this build the call is at `0x2F452`, followed by advancing the input slice. Inspect the device code separately with `llvm-objdump -d --no-show-raw-insn --start-address=0x32eee --stop-address=0x32f34 target/thumbv7em-none-eabihf/release/dygma-neuron-wireless`. Run the analyser tests with `cargo test --locked -p neuron-inspect --example focus-trace`.

## Functional Embassy replay

The [RAM register fixture](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/xtask/patches/embassy-nrf-usb/out.rs) ran the pinned handler, `EndpointOut::read`, readiness checks and DMA setup twice in QEMU. It verified an initially pending read, a full packet, a zero length packet, overflow and disabled endpoints. Every nonempty replay input then used that path. The fixture checked direct PTR, MAXCNT, returned bytes, event clearing and SIZE rearm. Both runs matched the normal replay's case, delay, poll, turn, SPI phase, macro transition and HID columns on every upload turn.

Only the private copy below changes. The mock waits for input, then the fixture invokes the IRQ handler synchronously against RAM, emulates write one to clear status and completes the transfer in software immediately after STARTEPOUT. The pending check manually polls the future. This tests driver behaviour without measuring wake latency, a physical interrupt or EasyDMA timing. Ignore the instruction columns in this functional run.

Run from the repository root with the locked dependencies cached, Bash, GNU objcopy, QEMU and timeout available as in the [offline replay](focus-timing.md#reproduce-offline). The script creates a fresh ignored directory with its own Cargo lockfile. The private driver can warn that its original register accessor is unused. Keep the replay ELF off hardware.

```sh
set -eo pipefail
cargo build --release --locked -p neuron-inspect --example focus-trace
mkdir -p target
dir=$(mktemp -d target/nrf-out.XXXXXXXX)
echo "$dir"
git archive HEAD | tar -x -C "$dir"
cp -R "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/embassy-nrf-0.11.0 "$dir/private"
printf '\n[patch.crates-io]\nembassy-nrf = { path = "private" }\n' >> "$dir/Cargo.toml"
sed -i.bak -e 's/let regs = T::regs();/let regs = probe_regs();/' \
  -e 's/regs.tasks_startepout(i).write_value(1);/& complete_packet(regs, i, buf);/' \
  "$dir/private/src/usb/mod.rs"
cat tools/xtask/patches/embassy-nrf-usb/out.rs >> "$dir/private/src/usb/mod.rs"
examples="$dir/firmware/dygma/defy/neuron-wireless/examples"
sed -i.bak 's/fn main() -> ! {/fn main() -> ! { embassy_nrf::usb::probe_start();/' "$examples/focus-replay.rs"
sed -i.bak 's/buf\[\.\.n\]\.copy_from_slice(\&input\[\.\.n\]);/embassy_nrf::usb::probe_read(\&input[..n], buf).await;/' "$examples/spis-replay/usb.rs"
(cd "$dir" && DEFY_SUPERKEY_PHASES=1 cargo build --offline --release -p dygma-neuron-wireless \
  --target thumbv7em-none-eabihf --features device --example focus-replay)
elf="$dir/target/thumbv7em-none-eabihf/release/examples/focus-replay"
objcopy -I elf32-little -O binary --only-section=.vector_table "$elf" "$dir/vectors.bin"
timeout 120s qemu-system-arm -machine mps2-an386 -kernel "$elf" -nographic -monitor none \
  -serial none -nic none -no-reboot -device loader,file="$dir/vectors.bin",addr=0,force-raw=on \
  -accel tcg,one-insn-per-tb=off -d exec,nochain -D /dev/stdout | \
  target/release/examples/focus-trace --superkeys > "$dir/functional.txt"
```

## Staggered SPI arrivals during USB DMA

The [delayed fixture](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/xtask/patches/embassy-nrf-usb/delay.rs) extends the RAM replay above. It copies the payload once and holds ENDEPOUT clear on fresh Superkey upload packets. After failed reads 1 and 5 it pends the two simulated socket interrupts in the selected order. After failed read 8 or 64 it sets ENDEPOUT. The pinned driver then observes completion, clears the event and rearms the OUT endpoint. No active transfer is cancelled. All other turns retain the original paired injection before USB processing.

Run from the repository root in the same environment as the functional replay. [`cargo xtask dma`](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/xtask/src/dma.rs) exports the committed tree from HEAD into `target/scratch/dma-<polls>-<first>`, applies the same anchored patches to a private embassy-nrf copy and writes `dma.txt` there.

```sh
cargo xtask dma --polls 8 --first-socket 1
cargo xtask dma --polls 8 --first-socket 2
cargo xtask dma --polls 64 --first-socket 1
cargo xtask dma --polls 64 --first-socket 2
```

On 19 December 2026 the shell script and the xtask produced byte identical reports from the same commit. After the workspace crates were split, 8 of 1,185 rows in each report moved by one guest instruction against the `61efd15` run, from changed inlining. Treat the counts below as diagnostics recorded before that split.

The analyser checks each failed read, both IRQ entries in order, completion and both socket rearms. It also checks the ACK turn, macro edges, HID reports and final success. Columns 8 and 9 still start at the injection marker before USB. On delayed packets add `irq1_done` to `done_arm1` and `irq2_done` to `done_arm2` for the respective IRQ entry to rearm intervals. The four extra columns are zero on other turns.

| Failed reads | First socket | Socket 1 IRQ to completion | Socket 2 IRQ to completion | Socket 1 peak IRQ to rearm | Socket 2 peak IRQ to rearm |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 1 | 197 | 85 | 4,363 | 4,908 |
| 8 | 2 | 85 | 197 | 4,251 | 5,020 |
| 64 | 1 | 1,598 | 1,485 | 5,764 | 6,308 |
| 64 | 2 | 1,486 | 1,597 | 5,652 | 6,420 |

These are QEMU guest instruction counts with the hooks enabled. Repeating all four runs at `a716ba8` produced identical tables. Each run covered 584 delayed packets over eight uploads across cases 69 and 73. All 1,184 upload turns per run matched the original phase, macro and HID columns. Both handlers ran inside the wait on every delayed packet. Foreground rearming followed completion in socket order even when socket 2 interrupted first. Completion to rearm counts matched turn for turn across all four runs, ranging from 3,612 to 4,166 for socket 1 and 4,029 to 4,823 for socket 2.

The extra 56 failed reads added 1,400 or 1,401 instructions before completion in this instrumented loop. The hooks dominate that cost. The model tests scheduling with one completion pending per socket. It cannot measure EasyDMA duration, bus arbitration, chip select slack or missed stock transactions. Keep the existing CDC budget and verify timing on hardware once recovery is established.
