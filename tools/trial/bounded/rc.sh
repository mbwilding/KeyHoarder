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
source tools/trial/bounded/rc_cases.sh
