#!/usr/bin/env bash
set -euo pipefail
out=${1:?Run via tools/trial/run.sh}
source tools/trial/historical.sh
export TRIAL_DIR="$PWD/$out"
: >"$out/prior.bin"
profile=()
if [[ ${SETTINGS_DIAGNOSTICS:-0} == 1 ]]; then
    prior=90aece281d7a576d709973e804066bf604333a6b9c7b98e6b4e4e8f2e4d25ac5
    if [[ ${FIRST_SAVE:-0} == 1 ]]; then
        prior=b9bce5ef9bad43994af219579c1c36bb537d182ae637f3558d19bfa0d7420a8a
        umask 077
        pins=$(mktemp -d /dev/shm/defy-trial.XXXXXXXX)
        trap 'rm -rf "$pins"' EXIT
        cargo run --offline --locked -p neuron-inspect --features recovery --example settings-pin -- --qemu "$DYGMA_BACKUP" "$pins/profile.pin"
        cmp "$pins/profile.pin" "$DEFY_SETTINGS_PIN"
        head -c 8192 "$pins/profile.fixture" >"$pins/pages.bin"
        test "$(wc -c <"$pins/pages.bin")" -eq 8192
        profile=(-device loader,file="$pins/pages.bin",addr=0x3e0000,force-raw=on)
    fi
    objcopy -I elf32-little -O binary "target/trial-candidate/$prior/neuron-wireless.elf" "$out/prior.bin"
    echo "$prior  $out/prior.bin" | sha256sum -c -
fi
cargo test --locked -p neuron-wireless --lib -- --ignored --exact bootloader::tests::capture_historical_request
test "$(wc -c <"$out/request.bin")" -eq 4096
cargo test --locked -p neuron-inspect --features flash --bin neuron-flash -- --ignored --exact flash_tests::capture_application_streams
core_target=target/trial-core
CARGO_PROFILE_RELEASE_LTO=false cargo build --locked --offline --release --target thumbv7em-none-eabihf \
    --target-dir "$core_target" -p focus-protocol -p dygma-protocol -p keyboard-engine -p dygma-split-link -p hid-reports -p dygma-device --features focus-protocol/compact-focus
libs="$core_target/thumbv7em-none-eabihf/release"
search=(-L "dependency=$libs")
for dir in "$libs"/build/*/*/out; do
    if [[ -d "$dir" ]]; then search+=(-L "dependency=$dir"); fi
done
rustc --edition 2024 --target thumbv7em-none-eabihf -C panic=abort -O \
    "${search[@]}" --extern focus_protocol="$libs/libfocus_protocol.rlib" --extern dygma_protocol="$libs/libdygma_protocol.rlib" --extern keyboard_engine="$libs/libkeyboard_engine.rlib" --extern dygma_split_link="$libs/libdygma_split_link.rlib" --extern hid_reports="$libs/libhid_reports.rlib" --extern dygma_device="$libs/libdygma_device.rlib" \
    -C link-arg=-Ttools/connection/link.x tools/trial/settings.rs -o "$out/settings.elf"
SETTINGS_ELF="$PWD/$out/settings.elf" cargo test --locked -p neuron-inspect --features flash --bin neuron-flash -- --ignored --exact settings::tests::qemu::verified_restore | tee "$out/settings.log"
grep -q "^test result: ok. 1 passed;" "$out/settings.log"
TRIAL_SYMBOLS="$PWD/$out/symbols.rs" rustc --edition 2024 --target thumbv7em-none-eabihf --cfg historical -C panic=abort -O \
    "${search[@]}" --extern focus_protocol="$libs/libfocus_protocol.rlib" --extern dygma_protocol="$libs/libdygma_protocol.rlib" --extern keyboard_engine="$libs/libkeyboard_engine.rlib" --extern dygma_split_link="$libs/libdygma_split_link.rlib" --extern hid_reports="$libs/libhid_reports.rlib" --extern dygma_device="$libs/libdygma_device.rlib" \
    -C link-arg=-Ttools/connection/link.x tools/trial/startup.rs -o "$out/loader.elf"
test "$(wc -c <"$out/stock.bin")" -eq $((0x52758-0x27000))
timeout 10s qemu-system-arm -machine mps2-an386 -nographic -monitor none -serial none -nic none -no-reboot \
    -d in_asm -D "$out/identity.trace" -kernel "$out/loader.elf" \
    -device loader,file="$out/stock.bin",addr=0x27000,force-raw=on \
    -device loader,file="$out/n2.bin",addr=0x77000,force-raw=on \
    -device loader,addr=0x20040000,data=1,data-len=4 \
    -semihosting-config enable=on,target=native
for pc in 79b02 7c094 79dee 79e0c 79eb4 79ed4; do
    grep -qi "^0x000$pc:" "$out/identity.trace"
done
if grep -Eiq '^0x000(78640|78650|78680|79c22|79c3c|79c4a|79c64|79c7a|79e1e|7c074|7c0b6):' "$out/identity.trace"; then
    echo "Unexpected flash or start path during loader identification" >&2
    exit 1
fi
echo "Guarded install and rollback CRC prefixes passed with the expected source, damaged application, damaged RF and mismatched loader controls."
if [[ -s "$out/reinstall.guard" ]]; then
    echo "Reinstall and verified start prefix passed with the persistence build installed, occupied settings pages, damaged application and damaged RF."
fi
echo "Five Rust CRC identification streams passed with matching snapshots and no observed NVMC calls. These simulations do not identify the installed device."
timeout 30s qemu-system-arm -machine mps2-an386 -nographic -monitor none -serial none -nic none -no-reboot \
    -d in_asm,guest_errors -D "$out/entry.trace" -kernel "$out/loader.elf" \
    -device loader,file="$out/vectors.bin",addr=8,force-raw=on \
    -device loader,file="$out/n2.bin",addr=0x77000,force-raw=on \
    -device loader,file="$out/stock.bin",addr=0x27000,force-raw=on \
    -device loader,file="$out/request.bin",addr=0x300000,force-raw=on \
    -device loader,addr=0x20040000,data=2,data-len=4 \
    -semihosting-config enable=on,target=native
for pc in 41754 486d4 414b8 414f4 4151e 41614 416f0 41710 41846 3f446 3f6ae 4350c 43554 43586 41742 00a80 00416 004cc 005b4 004f0 004bc 00a84 7ca8c 7b584 7b6d6 7ba90 7b726 7b758 78662 786ae 7c1f2 00aa4 002d4 7c226 25fe0 02fca 25fd8 287f4; do
    grep -qi "^0x000$pc:" "$out/entry.trace"
done
if grep -Eiq 'invalid (read|write)|^0x000(005d8|79c00|7c094):' "$out/entry.trace"; then
    echo "Unexpected access or programming command during historical boot" >&2
    exit 1
fi
echo "Captured stock and Rust entry streams passed. Stock Focus gating, two page EEPROM erase requests and button free N2 entry matched. Rust record entry preserved both configuration pages."
echo "12 MBR parameter cases, 198 N2 entry pairs and both S140 exits matched flash expectations."
for scenario in 13 14 {4..12}; do
    trace="$out/watchdog-$scenario.trace"
    run_startup "$scenario" 0 "$trace"
    if (( scenario >= 13 )); then continue; fi
    pcs=(00a80 7ca8c 7b5c0 7b5c8 7b5d4 7b5fe 7b698 78958 7bba4 7c1dc 7c1ea 775c2 002d4 25fe0 25fd8 287f4 28598 2e100)
    if (( (scenario - 4) % 3 == 0 )); then
        pcs+=(7bac8)
    else
        pcs+=(78960)
    fi
    if (( scenario >= 7 )); then pcs+=(794fc 78f60); fi
    if (( scenario >= 10 )); then pcs+=(7c1ce 79e1e); fi
    for pc in "${pcs[@]}"; do
        grep -qi "^0x000$pc:" "$trace"
    done
    if grep -Eiq 'invalid (read|write)|bad offset|unimplemented|^0x000(78650|78680|7ca50):' "$trace"; then
        echo "Unexpected peripheral access, flash routine or timeout handler in watchdog case $scenario" >&2
        exit 1
    fi
done
echo "Both MPU controls and nine MBR to Rust watchdog paths passed. N2 wrote RR0 without starting WDT. No reload observed from S140 through Rust main entry."
if [[ ${CANDIDATE:-0} != 1 ]]; then
    for scenario in {4..12}; do
        for clocks in {1..9}; do
            case "$clocks" in
                1|2|8|9) expected="reached USB power check" ;;
                3) expected="stall N2 LFCLKSTAT" ;;
                4|7) expected="stall Embassy HFCLKSTARTED" ;;
                5) expected="stall Embassy LFCLKSTARTED" ;;
                6) expected="stall Embassy RTC1" ;;
            esac
            trace="$out/clocks.trace"
            run_startup "$scenario" "$clocks" "$trace" 2>"$out/clocks.log" || {
                cat "$out/clocks.log" >&2
                echo "Clock replay failed for boot $scenario input $clocks" >&2
                exit 1
            }
            grep -Fxq "$expected" "$out/clocks.log"
            grep -qi '^0x0007b978:' "$trace"
            if (( clocks != 3 )); then
                for pc in 25fe0 287f4 2e100; do
                    grep -qi "^0x000$pc:" "$trace"
                done
            fi
            if grep -Eiq 'invalid (read|write)|bad offset|unimplemented|^0x000(78650|78680|7ca50):' "$trace"; then
                echo "Unexpected access during clock replay for boot $scenario input $clocks" >&2
                exit 1
            fi
        done
    done
    echo "81 clock replays matched. 36 reached USB power setup and 45 remained in the expected wait for 4096 reads."
fi
if [[ ${BOUNDED_CLOCKS:-0} == 1 ]]; then
    source tools/trial/bounded/run.sh
fi
timeout 180s qemu-system-arm -machine mps2-an386 -nographic -monitor none -serial none -nic none -no-reboot \
    -d in_asm -D "$out/loader.trace" "${profile[@]}" \
    -kernel "$out/loader.elf" -device loader,file="$out/vectors.bin",addr=8,force-raw=on \
    -device loader,file="$out/n2.bin",addr=0x77000,force-raw=on \
    -device loader,file="$out/rf.bin",addr=0x27000,force-raw=on \
    -device loader,file="$out/stock.bin",addr=0x180000,force-raw=on \
    -device loader,file="$out/application.bin",addr=0x2e000,force-raw=on \
    -semihosting-config enable=on,target=native
for pc in 7bbce 7c1ae 7c1ce 7c1dc 7ae2c 7ae60 77ab0 780d0 79f7c 7bbba 7bf10 79a94 7c06a 7c064 78780 79eb4 79ed4 7c0b6 79c64 79c7a 79e1e 7bba8 78b5c 7ab70 7996c 78f80 79006 7a508 7c1ea 7a6bc 7a640 795ec 796b2 7a658 7a696 78c4c 79b02 7c094 79dee 79e0c 79c00 78c38 788bc 78650 7885c 78680 7c1f2 775c2 00aa4 002d4 7c236 7c23a 7c246 25fe0 25fd8 287f4 28598 2e100; do
    grep -qi "^0x000$pc:" "$out/loader.trace"
done
echo "N2 matched all 93 USB bytes with both erase limits. Unsized erase requested 80 historical pages and 78 with the simulated lower limit."
pages=$(( ($(wc -c <"$out/application.bin") + 4095) / 4096 ))
if [[ ${FIRST_SAVE:-0} != 1 ]]; then
    echo "Application only install and stock rollback passed at both limits, including CRC and $((2 * pages)) install and 74 rollback interruptions per limit."
else
    echo "Per limit, 879 upgrade states with blank settings and 1204 rollback states each with blank and saved settings. Replayed stock over all 3287 states and checked flash from address 4."
fi
echo "Historical parser accepted both application streams at each limit. All 72 split erase requests waited for completion. Empty lengths selected unsized erase."
echo "Historical CRC32 parser accepted both application and combined checks at both limits. All 108 split requests and 40 payload boundary checks passed."
echo "Historical button selection passed 27 cases. Erase and write requests matched the page model including the trailing word."
echo "517 start cases reached handoff. 256 full replies, 4 partial replies, 129 stalled transfers and 128 with DTR cleared."
echo "Historical handoff reached Rust with both masks clear in 320 SVC and 320 fallback cases."
sed 's/\.text 0x1000 /.text 0x400000 /' tools/connection/interrupts.x >"$out/routes.x"
rustc --edition 2024 --target thumbv7em-none-eabihf --cfg historical -C panic=abort -O \
    -C link-arg=-T"$out/routes.x" tools/trial/routes.rs -o "$out/routes.elf"
timeout 20s qemu-system-arm -machine mps2-an511 -nographic -monitor none -serial none -nic none -no-reboot \
    -kernel "$out/routes.elf" -device loader,file="$out/vectors.bin",addr=8,force-raw=on \
    -device loader,file="$out/rf.bin",addr=0x27000,force-raw=on \
    -semihosting-config enable=on,target=native 2>"$out/routes.log" || { cat "$out/routes.log"; exit 1; }
cat "$out/routes.log"
grep -q '^interrupts matched 4096' "$out/routes.log"
grep -q '^interrupts matched 7296' "$out/routes.log"
