#!/usr/bin/env bash
set -euo pipefail
ulimit -c 0
out=target/connection
mkdir -p "$out"
hex="official/Firmware-release/Defy/Wireless Neuron/2.6.0/Wireless_neuron.hex"
echo "786e733734d1680d2929b780a0007c140bf91345a5ca5a790627b90125c19678  $hex" | sha256sum -c -
objcopy -I ihex -O binary "$hex" "$out/stock.bin"
target=thumbv7em-none-eabihf
CARGO_PROFILE_RELEASE_LTO=false cargo build --offline --locked --release --target "$target" \
    --target-dir "$out/build" -p focus-protocol -p dygma-protocol -p keyboard-engine -p dygma-split-link -p hid-reports -p dygma-device --features focus-protocol/settings-replay,focus-protocol/compact-focus
libs="$out/build/$target/release"
deps=(-L "dependency=$libs/deps" --extern focus_protocol="$libs/libfocus_protocol.rlib" --extern dygma_protocol="$libs/libdygma_protocol.rlib" --extern keyboard_engine="$libs/libkeyboard_engine.rlib" --extern dygma_split_link="$libs/libdygma_split_link.rlib" --extern hid_reports="$libs/libhid_reports.rlib" --extern dygma_device="$libs/libdygma_device.rlib")
for dir in "$libs"/build/*/*/out; do
    if [[ -d "$dir" ]]; then deps+=(-L "dependency=$dir"); fi
done
options=()
pairs=9060
if [[ ${TEMPLATE:-0} == 1 ]]; then
    cargo run --locked --offline -p neuron-inspect --features recovery --example bazecor-template
    cargo test --locked --offline -p neuron-wireless --test usb -- --ignored --exact sockets::journal::profile::bundled_wireless_template_after_each_acknowledgement
    options+=(--cfg bazecor_template)
    pairs=9296
fi
rustc --edition 2024 --target thumbv7em-none-eabihf "${options[@]}" -C panic=abort -O "${deps[@]}" -C link-arg=-Ttools/connection/link.x tools/connection/guest.rs -o "$out/guest.elf"
timeout 45s qemu-system-arm -machine mps2-an386 -nographic -monitor none -serial none -nic none -no-reboot \
    -kernel "$out/guest.elf" -device loader,file="$out/stock.bin",addr=0x27000,force-raw=on \
    -semihosting-config enable=on,target=native 2>"$out/result" || { cat "$out/result"; exit 1; }
head -c 28672 "$out/stock.bin" >"$out/rf.bin"
rustc --edition 2024 --target thumbv7em-none-eabihf --cfg irq_replay -C panic=abort -O "${deps[@]}" -C link-arg=-Ttools/connection/interrupts.x tools/connection/guest.rs -o "$out/interrupts.elf"
timeout 20s qemu-system-arm -machine mps2-an511 -nographic -monitor none -serial none -nic none -no-reboot \
    -kernel "$out/interrupts.elf" -device loader,file="$out/rf.bin",addr=0x27000,force-raw=on \
    -semihosting-config enable=on,target=native 2>>"$out/result" || { cat "$out/result"; exit 1; }
grep -qx "wired startup matched 16 stock CONNECTED schedules" "$out/result"
grep -qx "eeprom matched two release MBR layouts" "$out/result"
grep -qx "seal compared 2049 partial images and 4102 journal boundaries" "$out/result"
grep -qx "eeprom matched 128 BLE timer schedules" "$out/result"
grep -qx "eeprom matched 2048 schedules and 56320 stock yields" "$out/result"
grep -q "^callbacks matched" "$out/result"
grep -q "^interrupts matched 7296" "$out/result"
grep -q "^interrupts matched 4096" "$out/result"
grep -qx "seal matched 48 incomplete short retries and 48 full repairs" "$out/result"
grep -qx "seal matched 256 packet boundary stalls with 96 stock shifts" "$out/result"
grep -qx "seal matched 160 table stalls with 48 stock shifts" "$out/result"
grep -qx "seal matched 416 decimal input stalls with 144 stock divergences" "$out/result"
grep -qx "seal matched 514 numeric modes and 22 direction changes" "$out/result"
grep -qx "seal checked 148 malformed and partial restores with 42 consumed commands and 94 differences" "$out/result"
grep -qx "seal checked 54 numeric separators, 24 untrimmed suffixes and 2 palette formats" "$out/result"
grep -qx "first save matched stock pages and cold reads" "$out/result"
grep -qx "seal matched async volume after 34 requests and 42 cold reads" "$out/result"
grep -qx "seal confirmed 42 mode commands consumed around the client timeout" "$out/result"
grep -qx "seal confirmed 16 readbacks consumed across 8 stalled setters" "$out/result"
grep -qx "seal matched 86 profile edits and 172 readbacks" "$out/result"
if [[ ${TEMPLATE:-0} == 1 ]]; then
    grep -qx "seal matched 60 template edits and 172 readbacks" "$out/result"
fi
grep -qx "seal matched $pairs queued command pairs" "$out/result"
grep -qx "seal confirmed 38 interrupted command names" "$out/result"
grep -qx "seal covered 43 backup commands in both directions" "$out/result"
grep -qx "seal matched 400 other serial preference edits" "$out/result"
grep -qx "seal matched 320 serial timing edits" "$out/result"
grep -qx "seal confirmed 44 single decimal truncations" "$out/result"
grep -qx "seal matched 49224 journal boundaries and 12 unchanged retries" "$out/result"
grep -qx "seal matched 72 warm and 72 cold repeated uploads" "$out/result"
grep -qx "seal matched 12 release saves and 72 timed uploads" "$out/result"
grep -qx "seal matched 12 save orders and 72 complete buffers" "$out/result"
grep -qx "seal matched 40 serial table transfers and 80 readbacks" "$out/result"
grep -qx "seal matched 1034 decimal edits and 3102 readbacks" "$out/result"
grep -qx "seal matched 624 serial replies" "$out/result"
grep -qx "seal matched 196608 header cases" "$out/result"
grep -qx "layout matched 8184 live mode switches" "$out/result"
grep -qx "layout matched 160 factory words and 10240 layer stacks" "$out/result"
grep -qx "layout matched 222 double edits and cold rebuilds" "$out/result"
grep -qx "header confirmed 2 invalid stock layer transitions" "$out/result"
grep -qx "header matched 6144 layer edits and 30 mode switches" "$out/result"
grep -qx "idle matched 2052 timer and sleep edits" "$out/result"
grep -qx "colour matched 16 palette prefixes" "$out/result"
grep -qx "colour matched 890 packed prefixes" "$out/result"
grep -qx "shift matched 1558 Auto Shift and Caps Word edits" "$out/result"
grep -qx "shift matched 1024 paired starts" "$out/result"
grep -qx "combos matched 4096 stock starts" "$out/result"
grep -qx "combos matched 289 uploads and 22 timing edits" "$out/result"
grep -qx "keymaps matched 192 cold role rebuilds" "$out/result"
grep -qx "keymaps matched 160 live role replacements" "$out/result"
grep -qx "keymaps matched 32 role tables" "$out/result"
grep -qx "keymaps matched 800 uploads and readbacks" "$out/result"
grep -qx "macros matched 2303 uploads and readbacks" "$out/result"
grep -qx "macros checked 120 shortened tables and 14640 playback comparisons" "$out/result"
grep -q "^poll matched" "$out/result"
grep -q '^selector passed' "$out/result"
grep -qx "peers matched 1089 name responses and 528 retained tails" "$out/result"
grep -qx "peers matched 820 connection and name saves" "$out/result"
grep -qx "channels matched 480 delayed metadata switches" "$out/result"
grep -q '^channels passed' "$out/result"
grep -q "^pipe drained 5632" "$out/result"
grep -q '^pipe passed' "$out/result"
grep -q '^gateway passed' "$out/result"
grep -q '^hands passed' "$out/result"
grep -q '^broadcast passed' "$out/result"
grep -q '^brightness matched' "$out/result"
grep -q '^battery passed' "$out/result"
grep -q '^battery matched' "$out/result"
grep -q '^hardware matched both' "$out/result"
grep -q '^hardware matched 262144' "$out/result"
grep -q '^timings matched 131072' "$out/result"
grep -q '^timings matched 786432' "$out/result"
grep -q '^timings matched 393216' "$out/result"
grep -q '^timings matched 458752' "$out/result"
grep -q '^brightness matched 327680' "$out/result"
grep -q '^link passed' "$out/result"
grep -E '^(seal|layout|header|idle|colour|shift|combos|keymaps|macros|eeprom|poll|interrupts|callbacks|selector|radio|peers|channels|pipe|gateway|link|hands|broadcast|battery|hardware|timings|brightness) ' "$out/result"
