#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../../.."
layout=firmware/dygma/defy/rp2040/layout
stock='official/Firmware-release/Defy/Wireless Neuron/2.6.0/keyscanner.bin'
digest=ce6512eb2eea0f8669357e074ebb335ee3dc1698445ce0db55a467012924f25d
printf '%s  %s\n' "$digest" "$stock" | sha256sum --check
for feature in shared-spi rf-budget; do
    limit=23808
    opt=s
    if [[ $feature == rf-budget ]]; then
        limit=40960
        opt=z
    fi
    CARGO_PROFILE_RELEASE_OPT_LEVEL="$opt" \
    RUSTC_BOOTSTRAP=1 RUSTFLAGS="-Zemit-stack-sizes" cargo build -Zbuild-std=core \
        --locked --release -p defy-half --features "$feature" --bin half-budget --target thumbv6m-none-eabi
    echo "$feature"
    python3 "$layout/check.py" --budget target/thumbv6m-none-eabi/release/half-budget "$limit"
done
cargo test --locked --release -p defy-half-loader --features host,rescue --test recovery paged:: -- --include-ignored --nocapture
