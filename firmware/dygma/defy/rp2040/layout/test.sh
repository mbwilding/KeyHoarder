#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../../../../.."
layout=firmware/dygma/defy/rp2040/layout
elf=target/thumbv6m-none-eabi/release/half-layout
release='official/Firmware-release/Defy/Wireless Neuron/2.6.0/keyscanner.bin'
mkdir -p target/half
work=$(mktemp -d "$PWD/target/half/replay.XXXXXX")
trap 'rm -f "$work/rf.hex" "$work/loader.uf2" "$work/wired.bin" "$work/keys.elf" "$work/keys.bin" "$work/strip.bin" "$work/bright.bin"; rmdir "$work"' EXIT
history=official/boot-audit/firmware-history.git
revision=acab66fdeed2367979a9b135a3bbebcca73bcc74
git --git-dir="$history" show "$revision:Defy/ks_bootloader_1.0.0.uf2" >"$work/loader.uf2"
git --git-dir="$history" show "$revision:Defy/rf_bootloader_1.0.0.hex" >"$work/rf.hex"
uv run "$layout/rf_boot.py" "$work/rf.hex" "$release"
uv run "$layout/rf_replies.py" "$release"
RUSTC_BOOTSTRAP=1 RUSTFLAGS="-Zemit-stack-sizes" cargo build -Zbuild-std=core \
    --locked --release -p defy-half --features keys-only --bin half-layout --target thumbv6m-none-eabi
cp "$elf" "$work/keys.elf"
RUSTC_BOOTSTRAP=1 RUSTFLAGS="-Zemit-stack-sizes" cargo build -Zbuild-std=core \
    --locked --release -p defy-half --features layout --bin half-layout --target thumbv6m-none-eabi
cargo build --locked --release -p defy-half --example half-peer
uv run "$layout/replay.py" "$elf" "$work/loader.uf2" "$release" "$work/wired.bin" target/release/examples/half-peer "$work/keys.elf" "$work/keys.bin" "$work/strip.bin" "$work/bright.bin"
DEFY_HALF_CANDIDATE="$work/wired.bin" cargo test --locked --release -p defy-half -p defy-half-loader -- --include-ignored --skip board::tests::usb::arm::paired_arm_scanners --skip board::tests::usb::arm::sync_timeout_on_arm_scanners --nocapture
cargo test --locked -p dygma-neuron-wireless --test usb rf::scanners::
DEFY_HALF_CANDIDATE="$work/keys.bin" cargo test --locked --release -p defy-half-loader --test recovery rollback_to_stock -- --ignored --nocapture
DEFY_HALF_CANDIDATE="$work/strip.bin" cargo test --locked --release -p defy-half-loader --test recovery rollback_to_stock -- --ignored --nocapture
DEFY_HALF_CANDIDATE="$work/bright.bin" cargo test --locked --release -p defy-half-loader --test recovery rollback_to_stock -- --ignored --nocapture
mv "$work/bright.bin" target/half/defy-bright-lab.bin
mv "$work/strip.bin" target/half/defy-strip-lab.bin
mv "$work/keys.bin" target/half/defy-keys-lab.bin
mv "$work/wired.bin" target/half/defy-wired-lab.bin
