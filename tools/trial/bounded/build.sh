#!/usr/bin/env bash
set -euo pipefail
export CARGO_NET_OFFLINE=true
out=${1:?trial directory required}
work=$(mktemp -d "$out/clock-build.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
hal=("${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/embassy-nrf-0.11.0)
echo "54f010bed52d1d97ac0dcda90d7ef20c0189406b7e2450fd5a177d9fadc67314  $hal/src/lib.rs" | sha256sum -c -
echo "95a7ce41bb14a0b87095388c24e8ab98647090a8ebed553713c9bf261a879e7f  $hal/src/time_driver.rs" | sha256sum -c -
cp -R "$hal" "$work/hal"
cp tools/trial/bounded/clock.rs "$work/hal/src/trial_clock.rs"
if [[ ${2:-} == --rc-replay || ${RC_TRIAL:-0} == 1 ]]; then
    cp tools/trial/bounded/selector.rs "$work/hal/src/"
    sed -i '/^    if !lf_ready() {/,/^    }$/c\    select_rc();
/^    if !hf_ready() || !lf_ready() {/s/!lf_ready()/!lf_ready() || !selector::rc_ready(CLOCK) || RTC1.prescaler().read().0 != 0/
' "$work/hal/src/trial_clock.rs"
    cat tools/trial/bounded/rc_prepare.rs >>"$work/hal/src/trial_clock.rs"
fi
sed -i '795i pub mod trial_clock;
1158,1258c\    trial_clock::verify();
' "$work/hal/src/lib.rs"
sed -i '211c\            crate::trial_clock::wait(crate::trial_clock::Fault::RtcClear, || r.counter().read().0 == 0);\n            crate::trial_clock::wait(crate::trial_clock::Fault::RtcProgress, || r.counter().read().0 != 0);\n            crate::trial_clock::verify();
' "$work/hal/src/time_driver.rs"
cp -R Cargo.toml Cargo.lock firmware crates fixtures qemu "$work/"
mkdir "$work/tools"
cp -R tools/neuron-inspect tools/xtask tools/qemu-trace "$work/tools/"
printf '\n[patch.crates-io]\nembassy-nrf = { path = "hal" }\n' >>"$work/Cargo.toml"
sed -i '/let p = embassy_nrf::init(config);/i\    embassy_nrf::trial_clock::prepare();' "$work/firmware/neuron-wireless/src/main.rs"
target=thumbv7em-none-eabihf
sed -i '/^name = "embassy-nrf"$/,/^dependencies =/ { /^source =/d; /^checksum =/d; }' "$work/Cargo.lock"
features=neuron-wireless/device
if [[ ${SPI_DIAGNOSTICS:-0} == 1 ]]; then features+=,neuron-wireless/spi-diagnostics; fi
if [[ ${SETTINGS_DIAGNOSTICS:-0} == 1 ]]; then features+=,neuron-wireless/settings-diagnostics; fi
if [[ ${FIRST_SAVE:-0} == 1 ]]; then
    : "${DEFY_SETTINGS_PIN:?First save requires an independent profile pin}"
    features+=,neuron-wireless/first-save
fi
if [[ ${N2_REBOOT:-0} == 1 ]]; then features+=,neuron-wireless/n2-reboot; fi
cargo build --locked --offline --manifest-path "$work/Cargo.toml" --target-dir "$work/target" --release --target "$target" -p neuron-wireless --features "$features" -p focus-protocol
elf="$work/target/$target/release/neuron-wireless"
cp "$elf" "$out/candidate.elf"
objcopy -I elf32-little -O binary "$elf" "$out/bounded.bin"
nm "$elf" | awk '$3 ~ /^(main|neuron_clock_fault|__sdata|__edata|__sidata|__sbss|__ebss)$/ {
    sub(/^__/, "", $3)
    print "const " toupper($3) ":usize=0x" $1 ";"
}' >"$out/bounded.rs"
