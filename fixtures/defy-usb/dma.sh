#!/usr/bin/env bash
set -euo pipefail
export DMA_POLLS=${1:-8} FIRST_SOCKET=${2:-1}
[[ $DMA_POLLS =~ ^(8|64)$ && $FIRST_SOCKET =~ ^[12]$ ]] || exit 2
cargo build --release --locked -p neuron-inspect --example focus-trace
mkdir -p target
dir=$(mktemp -d target/nrf-out.XXXXXXXX)
echo "$dir"
git archive HEAD | tar -x -C "$dir"
cp -R "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/embassy-nrf-0.11.0 "$dir/private"
printf '\n[patch.crates-io]\nembassy-nrf = { path = "private" }\n' >> "$dir/Cargo.toml"
sed -i.bak -e 's/let regs = T::regs();/let regs = probe_regs();/' \
  -e 's/regs.tasks_startepout(i).write_value(1);/& complete_packet(regs, i, buf);/' \
  "$dir/private/src/usb/mod.rs"
cat fixtures/defy-usb/nrf-out.rs >> "$dir/private/src/usb/mod.rs"
examples="$dir/firmware/neuron-wireless/examples"
sed -i.bak 's/fn main() -> ! {/fn main() -> ! { embassy_nrf::usb::probe_start();/' "$examples/focus-replay.rs"
sed -i.bak 's/buf\[\.\.n\]\.copy_from_slice(\&input\[\.\.n\]);/embassy_nrf::usb::probe_read(\&input[..n], buf).await;/' "$examples/spis-replay/usb.rs"
sed -i '/let before = traffic.replies.get();/a\            embassy_nrf::usb::schedule_pair(input.starts_with(b"superkeys.map "), step, skip);
  /fn complete_pair()/,/^}/s/inject();/inject(); if embassy_nrf::usb::delayed_pair() { return; }/' "$examples/focus-replay/typing.rs"
sed -i 's/while regs.events_endepout(i).read() == 0 {}/let mut count = 0; while regs.events_endepout(i).read() == 0 { count += 1; wait_step(regs, i, count); }/
  /fn complete_packet(/,/^}/s/r.events_endepout(i).write_value(1);/if !delayed_pair() { & }/' "$dir/private/src/usb/mod.rs"
cat fixtures/defy-usb/nrf-delay.rs >> "$dir/private/src/usb/mod.rs"
(cd "$dir" && DEFY_SUPERKEY_PHASES=1 cargo build --offline --release -p neuron-wireless \
  --target thumbv7em-none-eabihf --features device --example focus-replay)
elf="$dir/target/thumbv7em-none-eabihf/release/examples/focus-replay"
objcopy -I elf32-little -O binary --only-section=.vector_table "$elf" "$dir/vectors.bin"
timeout 300s qemu-system-arm -machine mps2-an386 -kernel "$elf" -nographic -monitor none \
  -serial none -nic none -no-reboot -device loader,file="$dir/vectors.bin",addr=0,force-raw=on \
  -accel tcg,one-insn-per-tb=on -d exec,nochain -D /dev/stdout | \
  target/release/examples/focus-trace --dma "$DMA_POLLS" "$FIRST_SOCKET" > "$dir/dma.txt"
