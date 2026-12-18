#!/usr/bin/env bash
set -euo pipefail
ulimit -c 0
out=target/connection
mkdir -p "$out"
target=thumbv7em-none-eabihf
elf="target/$target/release/examples/rf-samples"
cargo build --locked --offline --release --target "$target" -p neuron-wireless --example rf-samples --features device
objcopy -I elf32-little -O binary --only-section=.vector_table "$elf" "$out/samples.bin"
timeout 10s qemu-system-arm -machine mps2-an386 -nographic -monitor none -serial none -nic none -no-reboot \
    -kernel "$elf" -device loader,file="$out/samples.bin",addr=0,force-raw=on \
    -icount shift=3,align=off,sleep=off -semihosting-config enable=on,target=native 2>"$out/samples.log"
cat "$out/samples.log"
grep -qx 'samples passed' "$out/samples.log"
