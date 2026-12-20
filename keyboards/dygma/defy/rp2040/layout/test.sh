#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../../../../.."
layout=keyboards/dygma/defy/rp2040/layout
elf=target/thumbv6m-none-eabi/release/half-layout
release='official/Firmware-release/Defy/Wireless Neuron/2.6.0/keyscanner.bin'
mkdir -p target/half
work=$(mktemp -d "$PWD/target/half/replay.XXXXXX")
trap 'rm -f "$work/loader.uf2" "$work/wired.bin"; rmdir "$work"' EXIT
git --git-dir=official/boot-audit/firmware-history.git show \
    acab66fdeed2367979a9b135a3bbebcca73bcc74:Defy/ks_bootloader_1.0.0.uf2 >"$work/loader.uf2"
RUSTC_BOOTSTRAP=1 RUSTFLAGS="-Zemit-stack-sizes" cargo build -Zbuild-std=core \
    --locked --release -p defy-half --features layout --bin half-layout --target thumbv6m-none-eabi
cargo build --locked --release -p defy-half --example half-peer
uv run "$layout/replay.py" "$elf" "$work/loader.uf2" "$release" "$work/wired.bin" target/release/examples/half-peer
DEFY_HALF_CANDIDATE="$work/wired.bin" cargo test --locked --release -p defy-half -p defy-half-loader -- --include-ignored --nocapture
mv "$work/wired.bin" target/half/defy-wired-lab.bin
