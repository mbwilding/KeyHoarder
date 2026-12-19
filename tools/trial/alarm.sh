#!/usr/bin/env bash
set -euo pipefail
export CARGO_NET_OFFLINE=true
out="$PWD/target/alarm"
mkdir -p "$out/tools/trial/bounded"
cp tools/trial/bounded/selector.rs "$out/tools/trial/bounded/"
hal=("${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/embassy-nrf-0.11.0)
pac=("${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/nrf-pac-0.4.0)
echo "54f010bed52d1d97ac0dcda90d7ef20c0189406b7e2450fd5a177d9fadc67314  $hal/src/lib.rs" | sha256sum -c -
echo "95a7ce41bb14a0b87095388c24e8ab98647090a8ebed553713c9bf261a879e7f  $hal/src/time_driver.rs" | sha256sum -c -
cp -R --remove-destination Cargo.toml Cargo.lock firmware crates fixtures qemu "$hal" "$pac" "$out/"
cp -R tools/neuron-inspect tools/xtask tools/qemu-trace "$out/tools/"
echo '#[doc(hidden)] pub fn alarm_init() { time_driver::init(interrupt::Priority::P6); }' >>"$out/embassy-nrf-0.11.0/src/lib.rs"
sed -i '/pub const RTC1:/s/4001_1000/2000_4000/; /pub const P[01]:/s/5000_/2010_/; /pub const SPIS1:/s/4000_4000/2000_2000/; /pub const SPIS2:/s/4002_3000/2000_3000/; /pub const CLOCK:/s/4000_0000/2000_6000/; /pub const POWER:/s/4000_0000/2000_7000/' "$out/nrf-pac-0.4.0/src/chips/nrf52833/pac.rs"
sed -i '/pub const UICR:/s/1000_1000/2000_8000/' "$out/nrf-pac-0.4.0/src/chips/nrf52833/pac.rs"
src="$out/firmware/neuron-wireless"
sed -i '/^#!\[no_main\]/a mod alarm;
 /registration::run(config);/c\        if config < 0x4140 { alarm::run(thread, config \& 0x3fff); } registration::run(config);
' "$src/examples/rearm.rs"
sed -n '/^    let bridge = Bridge::new/,/^    join(/ { /^    join(/!p; }' "$src/src/main.rs" >"$out/housekeeping"
sed '/^    include_housekeeping!();/ {
 r '"$out"'/housekeeping
 d
}' tools/trial/alarm.rs >"$src/examples/alarm.rs"
sed -i 's/^mod usb;/pub(super) mod usb;/;s/^mod traffic;/pub(super) mod traffic;/' "$src/examples/rearm/burst.rs"
sed -i '/^ *#\[cfg(any(feature = "rf-replay", feature = "settings-replay"))\]/d' "$src/examples/spis-replay/usb.rs"
target=thumbv7em-none-eabihf
features=registration-replay,spi-diagnostics,settings-diagnostics
cases=({0..41})
devices=()
if [[ ${FIRST_SAVE:-0} == 1 || -n ${ENTRY:-} ]]; then
    source tools/trial/historical.sh
    devices=(-device loader,file="$out/n2.bin",addr=0x77000,force-raw=on)
    sed -i '/pub const WDT:/s/4001_0000/2000_b000/; /pub const NVMC:/s/4001_e000/2000_c000/; /pub const USBD:/s/4002_7000/2000_d000/' "$out/nrf-pac-0.4.0/src/chips/nrf52833/pac.rs"
fi
if [[ -n ${ENTRY:-} ]]; then
    case "$ENTRY" in
        legacy) features+=,n2-reboot; cases=(56 57) ;;
        key) features+=,key-confirm; cases=({58..79}) ;;
        *) exit 2 ;;
    esac
    TRIAL_DIR="$out" cargo test --locked --offline -p neuron-wireless --lib -- --ignored --exact bootloader::tests::capture_historical_request
    devices+=(-device loader,file="$out/request.bin",addr=0x150000,force-raw=on)
    echo 'pub static RESET_SEEN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);' >>"$src/src/lib.rs"
    sed -i 's/cortex_m::peripheral::SCB::sys_reset();/crate::RESET_SEEN.store(true, core::sync::atomic::Ordering::SeqCst);/' "$src/src/cdc.rs"
    sed -i "s/future::pending, //;s/pending().await/core::future::poll_fn(|_| crate::alarm::poll_reset()).await/" "$src/examples/spis-replay/usb.rs"
    cat tools/trial/entry.rs >>"$src/examples/alarm.rs"
elif [[ ${FIRST_SAVE:-0} == 1 ]]; then
    features+=,first-save
    cases=({42..55})
    umask 077
    pins=$(mktemp -d /dev/shm/defy-pin.XXXXXXXX)
    trap 'rm -f "$pins/test.pin" "$pins/test.fixture"; rmdir "$pins"' EXIT
    export DEFY_SETTINGS_PIN="$pins/test.pin"
    cargo run --offline --locked -p neuron-inspect --features recovery --example settings-pin -- --qemu "${DYGMA_BACKUP:---fixture}" "$DEFY_SETTINGS_PIN"
    devices+=(-device loader,file="$pins/test.fixture",addr=0x150000,force-raw=on)
    cat tools/trial/save.rs >>"$src/examples/alarm.rs"
fi
RUSTFLAGS="-L $PWD/qemu/rearm" cargo build --manifest-path "$out/Cargo.toml" --offline --locked --release --target "$target" --target-dir "$out/build" \
    --config "paths=['$out/nrf-pac-0.4.0','$out/embassy-nrf-0.11.0']" -p neuron-wireless --example rearm --features "$features"
elf="$out/build/$target/release/examples/rearm"
objcopy -I elf32-little -O binary --only-section=.vector_table "$elf" "$out/vectors.bin"
for case_id in "${cases[@]}"; do
    log="$out/$case_id.log"
    timeout 8s qemu-system-arm -machine mps2-an386 -nographic -monitor none -serial none -nic none -no-reboot \
        -kernel "$elf" "${devices[@]}" -device loader,file="$out/vectors.bin",addr=0,force-raw=on \
        -device loader,addr=0x20001000,data="$((0x4000 + 4 * case_id + 1))",data-len=4 \
        -semihosting-config enable=on,target=native 2>"$log" || { cat "$log"; exit 1; }
    grep "^alarm $case_id passed" "$log" || { cat "$log"; exit 1; }
done
echo "${#cases[@]} cases passed."
