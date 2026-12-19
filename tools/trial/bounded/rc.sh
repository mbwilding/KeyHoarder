#!/usr/bin/env bash
set -euo pipefail
ulimit -c 0
export CARGO_NET_OFFLINE=true
mkdir -p target
out=$(mktemp -d target/rc-replay.XXXXXXXX)
trap 'rm -rf "$out"' EXIT
source tools/trial/historical.sh
hex="official/Firmware-release/Defy/Wireless Neuron/2.6.0/Wireless_neuron.hex"
echo "786e733734d1680d2929b780a0007c140bf91345a5ca5a790627b90125c19678  $hex" | sha256sum -c -
objcopy -I ihex -O binary "$hex" "$out/release.bin"
head -c $((0x2e000-0x27000)) "$out/release.bin" >"$out/rf.bin"
SPI_DIAGNOSTICS=1 N2_REBOOT=1 bash tools/trial/bounded/build.sh "$out" --rc-replay
TRIAL_SYMBOLS="$PWD/$out/bounded.rs" rustc --edition 2024 --target thumbv7em-none-eabihf --cfg historical --cfg bounded --cfg rc_replay -C panic=abort -O \
    -C link-arg=-Ttools/connection/link.x tools/trial/startup.rs -o "$out/rc.elf"
for scenario in {4..12}; do
    for clocks in {25..39}; do
        if (( (scenario - 4) % 3 != 0 )); then
            expected="blocked watchdog"
        else
            case "$clocks" in
                25|26|27|33|35) expected="reached USB power check" ;;
                28|36|37|38|39) expected="blocked LF source" ;;
                29|30|31) expected="timeout LF" ;;
                32|34) expected="lost clock" ;;
            esac
        fi
        trace="$out/rc.trace"
        if ! run_startup "$scenario" "$clocks" "$trace" rc bounded 2>"$out/rc.log" ||
           ! grep -Fxq "$expected" "$out/rc.log" ||
           grep -Eiq 'invalid (read|write)|bad offset|unimplemented|^0x000(78650|78680|7ca50):' "$trace"; then
            cat "$out/rc.log" >&2
            tail -15 "$trace" >&2
            echo "RC replay failed for boot $scenario input $clocks, expected $expected" >&2
            exit 1
        fi
        for pc in 7b698 7c482 7c49a 25fe0 2600a 287f4 2e100; do
            grep -qi "^0x000$pc:" "$trace"
        done
    done
done
echo "135 RC startup cases passed. 15 reached USB setup, 30 stopped on LF or RTC faults and 90 refused inherited watchdogs."
