#!/usr/bin/env bash
set -euo pipefail
out="$PWD/target/rearm"
mkdir -p "$out"
hex="official/Firmware-release/Defy/Wireless Neuron/2.6.0/Wireless_neuron.hex"
echo "786e733734d1680d2929b780a0007c140bf91345a5ca5a790627b90125c19678  $hex" | sha256sum -c - >&2
objcopy -I ihex -O binary "$hex" "$out/stock.bin"
printf '\x20' | dd of="$out/stock.bin" bs=1 seek=$((0x3c05c-0x27000)) conv=notrunc status=none
printf '\x00\x30\x00\x20' | dd of="$out/stock.bin" bs=1 seek=$((0x3c074-0x27000)) conv=notrunc status=none
pac=nrf-pac-0.4.0
cp -R "${CARGO_HOME:-$HOME/.cargo}"/registry/src/index.crates.io-*/"$pac" "$out/"
sed -i '/pub const RTC1:/s/4001_1000/2000_4000/; /pub const P[01]:/s/5000_/2010_/; /pub const SPIS1:/s/4000_4000/2000_2000/; /pub const SPIS2:/s/4002_3000/2000_3000/' "$out/$pac/src/chips/nrf52833/pac.rs"
target=thumbv7em-none-eabihf
rustc --edition 2024 -O tools/rearm/count.rs -o "$out/count"
elf="$out/$target/release/examples/rearm"
if [[ ${REGISTRATION:-0} == 1 ]]; then
    features=registration-replay
    cases=(0 {1..1661..4})
    if [[ ${SPI_DIAGNOSTICS:-0} == 1 ]]; then
        sed -i '/pub const CLOCK:/s/4000_0000/2000_6000/' "$out/$pac/src/chips/nrf52833/pac.rs"
        features+=,spi-diagnostics
        cases+=({1665..2493..4} 2497)
    fi
    half="${hex%/*}/keyscanner.bin"
    echo "ce6512eb2eea0f8669357e074ebb335ee3dc1698445ce0db55a467012924f25d  $half" | sha256sum -c -
    RUSTFLAGS="-L $PWD/tools/rearm" cargo build --offline --locked --release --target "$target" --target-dir "$out" \
        --config "paths=['$out/$pac']" -p neuron-wireless --example rearm --features "$features"
    objcopy -I elf32-little -O binary --only-section=.vector_table "$elf" "$out/vectors.bin"
    for case_id in "${cases[@]}"; do
        timeout 8s qemu-system-arm -machine mps2-an386 -nographic -monitor none -serial none -nic none -no-reboot \
            -kernel "$elf" -device loader,file="$out/vectors.bin",addr=0,force-raw=on \
            -device loader,file="$out/stock.bin",addr=0x27000,force-raw=on \
            -device loader,file="$half",addr=0x180000,force-raw=on \
            -device loader,addr=0x20001000,data="$((0x4000 + case_id))",data-len=4 \
            -semihosting-config enable=on,target=native 2>"$out/startup-$case_id.log" || {
                cat "$out/startup-$case_id.log" >&2
                exit 1
            }
        cat "$out/startup-$case_id.log"
        grep -q "^registration $case_id passed" "$out/startup-$case_id.log"
    done
    if [[ ${SPI_DIAGNOSTICS:-0} == 1 ]]; then
        SPI_CAPTURE="$out/startup-2497.log" cargo test --offline --locked -p neuron-inspect --features flash --bin neuron-flash -- --ignored --exact flash_tests::qemu_spi_diagnostics --nocapture
    fi
    exit
fi
run_case() {
    local trace=(-accel tcg,one-insn-per-tb=on -d in_asm,exec,nochain)
    if (( $1 == 131 || $1 == 195 )); then trace=(-accel tcg -d exec,nochain); fi
    if (( ($1 & 4095) == 259 )); then trace=(-accel tcg -semihosting-config enable=on,target=native); fi
    local expiry=0
    if [[ ${TRACE_EXPIRY:-0} == 1 ]] && (( ($1 & 4095) == 259 && ($1 >> 12) >= 44 )); then
        expiry=1
        trace=(-accel tcg,one-insn-per-tb=on -d in_asm,exec,nochain -semihosting-config enable=on,target=native)
    fi
    if (( ($1 & 4095) == 259 && ($1 >> 12) >= 56 )); then trace+=(-icount shift=3,align=off,sleep=off); fi
    local guest=(qemu-system-arm -machine mps2-an386 -nographic -monitor none -serial none -nic none -no-reboot \
        -kernel "$elf" -device loader,file="$out/vectors.bin",addr=0,force-raw=on \
        -device loader,file="$out/stock.bin",addr=0x27000,force-raw=on \
        -device loader,addr=0x20001000,data="$1",data-len=4 \
        "${trace[@]}")
    if (( expiry )); then
        timeout 120s "${guest[@]}" -D /dev/stdout 2>"$out/stderr" | "$out/count" --expiry "$(($1 >> 12))" || {
            cat "$out/stderr" >&2
            exit 1
        }
    elif [[ ${TRACE_STACK:-0} == 1 ]] && (( $1 == 259 + (3 << 12) )); then
        nm -C "$elf" >"$out/symbols"
        timeout 120s "${guest[@]}" -d cpu,nochain -D /dev/stdout 2>"$out/stderr" | \
            "$out/count" --stack "$out/symbols" "$out/vectors.bin"
    else
        timeout 5s "${guest[@]}" -D "$out/log" 2>"$out/stderr" || {
            cat "$out/stderr" >&2
            exit 1
        }
    fi
    if (( ($1 & 4095) == 259 )); then
        if grep -q '^failed ' "$out/stderr" || ! grep -Eq '^(drain|stall|policy|expiry|chord|retry) ' "$out/stderr"; then
            cat "$out/stderr" >&2
            exit 1
        fi
        grep -E '^(stack|drain|stall|policy|expiry|chord|retry) ' "$out/stderr" >&2
    elif (( $1 == 195 )); then
        grep -q "^Trace .* passed$" "$out/log"
        echo "Stock HID retries, 242 reports in both release orders and partial overwrite passed" >&2
    elif (( $1 == 3 )); then
        grep -q "^Trace .* passed$" "$out/log"
        echo "DMA handoff passed" >&2
    else
        "$out/count" "$out/log" "$1"
    fi
}
echo "driver slots sockets load first second resume"
for features in device rearm-interrupt rearm-recovery rearm-tracked; do
    DEFY_MIXED_SUPERKEYS=1 RUSTFLAGS="-L $PWD/tools/rearm" cargo build --offline --locked --release --target "$target" --target-dir "$out" \
        --config "paths=['$out/$pac']" -p neuron-wireless --example rearm --features "$features"
    objcopy -I elf32-little -O binary --only-section=.vector_table "$elf" "$out/vectors.bin"
    if [[ "$features" == rearm-recovery || "$features" == rearm-tracked ]]; then
        if [[ "$features" == rearm-tracked ]]; then
            for case_id in {44..453}; do run_case "$((259 + (case_id << 12)))"; done
        fi
        for case_id in {13..43}; do run_case "$((259 + (case_id << 12)))"; done
        continue
    fi
    if [[ "$features" == device ]]; then
        for case_id in {0..43}; do run_case "$((259 + (case_id << 12)))"; done
        run_case 195
    fi
    run_case 131
    run_case 67
    run_case 3
    modes=(0 1)
    if [[ "$features" == rearm-interrupt ]]; then modes=(2); fi
    for mode in "${modes[@]}"; do
        for slots in 0 1 4; do
            for ports in 0 16 4; do
                config=$((slots << 8 | ports | mode))
                run_case "$config"
                if ((ports == 4)); then run_case "$((config | 8))"; fi
                if ((ports == 4 && mode == 0)); then run_case "$((config | 32))"; fi
            done
        done
    done
done
