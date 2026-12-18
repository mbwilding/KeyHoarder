# SPI rearming during Focus table transfers

On 18 December 2026 the largest observed delay to rearm socket two fell from **248,014 to 6,052 guest instructions** across the table cases. The longest wait moved from the first macro read packet to a macro write. The [ARM replay](../firmware/neuron-wireless/examples/focus-replay.rs) compares firmware at `5c91450` and `7b5b7f7` with the same final replay source. Two runs for each revision gave identical counts. No keyboard was accessed.

## Results

Each cell gives the maximum for socket 1 / socket 2 across all executor turns for one request. Ready means CDC IN accepted every packet immediately. Paused means the first IN attempt returned pending once, including when that packet was the acknowledgement of a write.

| Operation | Original ready | Updated ready | Updated paused |
| --- | ---: | ---: | ---: |
| version read | 2476 / 2817 | 2338 / 2679 | 2225 / 2566 |
| macros write | 25744 / 26085 | 5711 / 6052 | 5573 / 5914 |
| macros read | 247673 / 248014 | 3691 / 4032 | 3661 / 4002 |
| keymap write | 7983 / 8324 | 5378 / 5719 | 5378 / 5719 |
| keymap read | 128535 / 128876 | 3633 / 3974 | 3603 / 3944 |
| colormap write | 21118 / 21459 | 5461 / 5802 | 5461 / 5802 |
| colormap read | 189044 / 189385 | 4273 / 4614 | 4243 / 4584 |
| superkeys write | 21204 / 21545 | 5372 / 5713 | 5372 / 5713 |
| superkeys read | 124470 / 124811 | 3630 / 3971 | 3600 / 3941 |
| theme write | 9055 / 9396 | 5320 / 5661 | 5320 / 5661 |
| theme read | 65370 / 65711 | 3634 / 3975 | 3604 / 3945 |
| combos write | 6215 / 6556 | 5328 / 5669 | 5328 / 5669 |
| combos read | 27942 / 28283 | 4766 / 5107 | 4736 / 5077 |
| palette write | 6317 / 6658 | 5446 / 5787 | 5446 / 5787 |
| palette read | 9302 / 9643 | 3512 / 3853 | 3482 / 3823 |
| populated write | 15259 / 15600 | 5520 / 5861 | 5382 / 5723 |
| populated read | 31030 / 31371 | 4270 / 4611 | 4240 / 4581 |

The control is `hardware.version`. Synthetic uploads use 2,048 macro bytes at 255, 800 custom keys at 65,535, 1,780 colour indices at 15, 774 Superkey words at 65,534, 534 theme and 64 palette bytes at 255 and 289 zero combo fields. The populated case repeats one enabled six position combo in all 32 slots to exercise membership construction. The inputs stress the parser and table sizes. They are unsuitable for restoring to a keyboard.

## What changed

* The [Focus parser](../crates/defy-core/src/focus.rs) formats enough numeric fields for each CDC packet on demand. A number spanning a packet boundary is formatted once. The synchronous client still receives a complete frame. The 8,197 byte macro response still takes 129 IN packets. Its first ready packet took 4,032 instructions to rearm socket two, down from 248,014. Later packets cost up to 3,066, up from 1,044. The work is distributed across the response.
* Byte tables are range checked and packed during receipt. Only a valid complete line changes settings. The [CDC task](../firmware/neuron-wireless/src/cdc.rs) yields before processing a bulk terminator following other bytes in a packet and again before acknowledging the parsed edit. A bulk line has at least 32 completed arguments. The measured uploads each take two additional executor turns. USB reset can interrupt an acknowledgement after a completed edit. Always check readback.
* Role timings and the Superkey map update independently. [Combo loading](../crates/defy-core/src/combos.rs) detects repeated positions while building the membership bits and removes any partial membership for invalid records.
* The [host tests](../firmware/neuron-wireless/tests/usb/sockets/tables.rs) compare all seven writable tables byte for byte, check a zero length terminating packet, reject invalid final fields, interrupt uploads and readback, and interleave Ctrl+P transitions across both sockets with blocked CDC and HID.

## Measurement limits

The replay establishes two wired peers and starts the real Embassy USB and bridge futures. Each measured turn begins at the injection marker, pends TWISPI1 and GPIOTE, polls USB once and polls the bridge once. IRQ 6 substitutes for SPI2 as in the [configuration replay](spis-timing.md). The sockets complete two byte idle polls. Rearming is the start of the next simulated exchange. Counts include injection and mock driver overhead. There were 1,715 paired completions before and 1,747 after, each with both interrupt entries and both rearm markers. The trace counts execution records only.

These are Cortex M4 guest instructions. No conversion to nRF52833 cycles, real time or guaranteed timing margin is established. The timed run excludes simultaneous matrix processing, real DMA and bus arbitration, and sustained stalls. The host tests exercise typing and blocked endpoints separately. Next combine dense transitions and active macros with long transfers in the timing replay. The [default image](memory.md#focus-candidate) now occupies 15 flash pages. Confirm recovery and the supported erase range before any hardware trial.

## Reproduce offline

Use Bash, QEMU and LLVM as in the [existing instruction replay](spis-timing.md#repeat-the-instruction-count). Keep the replay ELF off physical hardware. The [Rust analyser](../tools/neuron-inspect/examples/focus-trace.rs) streams the trace and rejects missing or misordered markers, incomplete cases and a missing success marker.

```sh
set -eo pipefail
cargo build --locked --release -p neuron-inspect --example focus-trace
cargo build --locked --release --target thumbv7em-none-eabihf \
  -p neuron-wireless --features device --example focus-replay
elf=target/thumbv7em-none-eabihf/release/examples/focus-replay
mkdir -p target/tables
llvm-objcopy -O binary --only-section=.vector_table "$elf" target/tables/vectors.bin
timeout 75s qemu-system-arm -machine mps2-an386 -kernel "$elf" -nographic -monitor none -serial none -nic none -no-reboot \
  -device loader,file=target/tables/vectors.bin,addr=0,force-raw=on \
  -accel tcg,one-insn-per-tb=on -d exec,nochain -D /dev/stdout | target/release/examples/focus-trace
```

Cases 1 through 15 are ready. Cases 16 through 30 repeat with a pause. Cases 31 through 34 cover populated combos in both modes. The output gives poll count, first IN poll, IN packet count, maximum wait per socket and maximum wait for socket two after the first IN packet. For the original firmware comparison extract `git archive 5c91450` to a temporary directory, copy only the final `firmware/neuron-wireless/examples/focus-replay.rs` into the same relative location there and build the ARM example in that directory. Use the current analyser on both traces. Keep the same Rust toolchain, target settings and emulator.
