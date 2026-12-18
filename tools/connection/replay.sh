#!/usr/bin/env bash
set -euo pipefail
ulimit -c 0
out=target/connection
mkdir -p "$out"
target=thumbv7em-none-eabihf
elf="target/$target/release/examples/rf-replay"
features=rf-replay
if [[ ${JOURNAL:-0} == 1 ]]; then features+=,settings-replay; fi
cargo build --locked --offline --release --target "$target" -p neuron-wireless --example rf-replay --features "$features"
objcopy -I elf32-little -O binary --only-section=.vector_table "$elf" "$out/replay.bin"
timeout 10s qemu-system-arm -machine mps2-an386 -nographic -monitor none -serial none -nic none -no-reboot \
    -kernel "$elf" -device loader,file="$out/replay.bin",addr=0,force-raw=on \
    -device loader,addr=0x20001000,data=1,data-len=4 \
    -icount shift=3,align=off,sleep=off -semihosting-config enable=on,target=native 2>"$out/replay.log"
cat "$out/replay.log"
grep -qx 'replay passed' "$out/replay.log"
if [[ ${JOURNAL:-0} == 1 ]]; then grep -qx "journal recovered 68 interrupted uploads" "$out/replay.log"; fi
if [[ ${TRACE_STACK:-0} != 0 ]]; then
    cuts=0
    if [[ ${TRACE_STACK} == all ]]; then cuts=1; fi
    cargo build --offline --locked --release -p neuron-inspect --example focus-trace
    floor=$(nm "$elf" | sed -n 's/ .* _stack_end$//p')
    timeout 600s qemu-system-arm -machine mps2-an386 -nographic -monitor none -serial none -nic none -no-reboot \
        -kernel "$elf" -device loader,file="$out/replay.bin",addr=0,force-raw=on \
        -device loader,addr=0x20001000,data="$cuts",data-len=4 \
        -semihosting-config enable=on,target=native -d cpu,exec,nochain -D /dev/stdout 2>"$out/replay-stack.log" | \
        target/release/examples/focus-trace --rf-stack "$floor"
    grep -qx 'replay passed' "$out/replay-stack.log"
    if [[ ${JOURNAL:-0} == 1 && $cuts == 1 ]]; then grep -qx "journal recovered 68 interrupted uploads" "$out/replay-stack.log"; fi
fi
