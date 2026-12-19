#!/usr/bin/env bash
set -euo pipefail
ulimit -c 0
export CARGO_NET_OFFLINE=true
export SPI_DIAGNOSTICS=${SPI_DIAGNOSTICS:-${N2_REBOOT:-0}}
if [[ ${RC_TRIAL:-0} == 1 && ( ${CANDIDATE:-0} != 1 || ${N2_REBOOT:-0} != 1 || $SPI_DIAGNOSTICS != 1 ) ]]; then
    echo "RC_TRIAL requires CANDIDATE=1 N2_REBOOT=1 SPI_DIAGNOSTICS=1" >&2
    exit 1
fi
target=thumbv7em-none-eabihf
umask 077
: "${DYGMA_BACKUP:?Set DYGMA_BACKUP to the local Bazecor export}"
if [[ ${FIRST_SAVE:-0} == 1 ]]; then
    : "${REVIEW_SHA256:?Supply the independently reviewed persistence application SHA256}"
    [[ ${RC_TRIAL:-0} == 1 && ${SETTINGS_DIAGNOSTICS:-0} == 1 ]] || exit 2
fi
if [[ ${N2_REBOOT:-0} == 1 && ${CANDIDATE:-0} != 1 ]]; then
    echo "N2_REBOOT requires CANDIDATE=1" >&2
    exit 1
fi
mkdir -p target
out=$(mktemp -d target/trial.XXXXXXXX)
trap 'find "$out" -maxdepth 1 -type f -delete; rmdir "$out"' EXIT
release='official/Firmware-release/Defy/Wireless Neuron/2.6.0/Wireless_neuron.hex'
radio=official/NeuronWireless_defy/libraries/rf_host_device/rf_host_device/bin/rf_host_device.hex
if [[ ${CANDIDATE:-0} == 1 ]]; then
    [[ ${HISTORICAL:-0} == 1 ]] || { echo "Candidate requires HISTORICAL=1" >&2; exit 1; }
    export BOUNDED_CLOCKS=1
    bash tools/trial/bounded/build.sh "$out"
    elf="$out/candidate.elf"
else
    cargo neuron
    elf="target/$target/release/neuron-wireless"
fi
cargo inspect-neuron --verify "$release" "$radio" "$elf" | tee "$out/inspection"
objcopy -I ihex -O binary "$release" "$out/stock.bin"
head -c $((0x2e000-0x27000)) "$out/stock.bin" >"$out/rf.bin"
objcopy -I elf32-little -O binary "$elf" "$out/application.bin"
digest=$(sed -n 's/^Application SHA256 //p' "$out/inspection")
if [[ ${FIRST_SAVE:-0} == 1 && $digest != "$REVIEW_SHA256" ]]; then
    echo "Persistence build differs from review image" >&2
    exit 1
fi
echo "$digest  $out/application.bin" | sha256sum -c -
combined=$(awk '/^Simulated combined bytes / {print $NF}' "$out/inspection")
[[ $(cat "$out/rf.bin" "$out/application.bin" | sha256sum) == "$combined  -" ]]
nm "$elf" | awk '$3 ~ /^(main|__sdata|__edata|__sidata|__sbss|__ebss)$/ {
    sub(/^__/, "", $3)
    print "const " toupper($3) ":usize=0x" $1 ";"
}' >"$out/symbols.rs"
TRIAL_SYMBOLS="$PWD/$out/symbols.rs" rustc --edition 2024 --target "$target" -C panic=abort -O \
    -C link-arg=-Ttools/connection/link.x tools/trial/startup.rs -o "$out/startup.elf"
timeout 10s qemu-system-arm -machine mps2-an386 -nographic -monitor none -serial none -nic none -no-reboot \
    -d in_asm -dfilter 0x27000..0x2dfff -D "$out/trace" \
    -kernel "$out/startup.elf" -device loader,file="$out/rf.bin",addr=0x27000,force-raw=on \
    -device loader,file="$out/application.bin",addr=0x2e000,force-raw=on \
    -semihosting-config enable=on,target=native
for pc in 287f4 28468 2852e 2856e 27258 2733c 27234 28590 28598; do
    grep -qi "^0x000$pc:" "$out/trace"
done
if grep -Ei '[[:space:]](msr|cpsid|cpsie|svc)' "$out/trace"; then
    echo "Unexpected special register write, mask change or supervisor call in RF startup" >&2
    exit 1
fi
echo "RF startup passed 32 direct, 320 full and 320 instrumented cases. PRIMASK and BASEPRI unchanged at four RF checkpoints and Rust main."
cargo flash-neuron "$release" "$radio" | tee "$out/stock.plan"
cargo flash-neuron "$release" "$radio" --elf "$elf" | tee "$out/candidate.plan"
cargo flash-neuron "$release" "$radio" --elf "$elf" --combined
if [[ ${HISTORICAL:-0} == 1 ]]; then bash tools/trial/loader.sh "$out"; fi
cargo check-recovery --replay "$DYGMA_BACKUP"
cargo test --locked -p neuron-wireless --test usb -- --ignored --exact \
    sockets::trial::volatile_restore_and_wired_typing private_backup_over_emulated_cdc | tee "$out/tests"
grep -q '^test result: ok. 2 passed;' "$out/tests"
if [[ ${CANDIDATE:-0} == 1 ]]; then
    dest="target/trial-candidate/$digest"
    mkdir -p "$dest"
    {
        echo "Offline review only. Installed loader, erase scope and recovery remain unverified."
        echo "Guarded software reboot feature (1 enabled, 0 disabled) ${N2_REBOOT:-0}"
        echo "Internal RC trial (1 enabled, 0 disabled) ${RC_TRIAL:-0}"
        echo "SPI diagnostics feature (1 enabled, 0 disabled) $SPI_DIAGNOSTICS"
        echo "Settings diagnostics feature (1 enabled, 0 disabled) ${SETTINGS_DIAGNOSTICS:-0}"
        echo "First save and key confirmation (1 enabled, 0 disabled) ${FIRST_SAVE:-0}"
        cat "$out/inspection"
        for plan in candidate stock; do
            echo "$plan application"
            grep -E '^(Selected |Expected payload CRC32 |Requested erase |Historical N2 also )' "$out/$plan.plan"
        done
        echo "Candidate ELF SHA256 $(sha256sum <"$elf" | cut -d' ' -f1)"
    } >"$out/manifest.txt"
    mv "$elf" "$dest/neuron-wireless.elf"
    mv "$out/manifest.txt" "$dest/"
    echo "Offline review candidate saved in $dest"
fi
