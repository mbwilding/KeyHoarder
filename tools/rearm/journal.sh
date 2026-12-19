#!/usr/bin/env bash
set -euo pipefail
target=thumbv7em-none-eabihf
elf="target/$target/release/examples/focus-replay"
out=target/rearm/journal
mkdir -p "$out"
features=settings-replay
if [[ ${N2:-0} == 1 ]]; then features+=,n2-reboot; fi
export DEFY_SETTINGS_MEMORY=1 DEFY_SETTINGS_JOURNAL=1 DEFY_SETTINGS_USB=1
guest=(qemu-system-arm -machine mps2-an386 -nographic -monitor none -serial none -nic none -no-reboot
    -kernel "$elf" -device loader,file="$out/vectors",addr=0,force-raw=on
    -semihosting-config enable=on,target=native)

build_guest() {
    cargo build --offline --locked --release -p neuron-wireless --features "$features" \
        --target "$target" --example focus-replay
    objcopy -I elf32-little -O binary --only-section=.vector_table "$elf" "$out/vectors"
}

trace_stack() {
    local floor
    floor=$(nm "$elf" | sed -n 's/ .* _stack_end$//p')
    timeout 360s "${guest[@]}" -accel tcg,one-insn-per-tb=on -D /dev/stdout -d cpu,exec,nochain |
        target/release/examples/focus-trace --settings-stack "$floor"
}

unset DEFY_SETTINGS_VOLUME
unset DEFY_VOLUME_TRACE DEFY_VOLUME_BYTES DEFY_VOLUME_STAGGER
if [[ ${VOLUME:-0} == 1 ]]; then
    export DEFY_SETTINGS_VOLUME=1
    volume_mode=--settings-volume
    if [[ ${STAGGER:-0} == 1 ]]; then
        [[ ${COMPARE:-0} == 0 ]] || { echo "Choose either STAGGER or COMPARE" >&2; exit 2; }
        export DEFY_VOLUME_STAGGER=1
        volume_mode=--stagger-volume
        TRACE=1
    fi
    if [[ ${TRACE:-0} == 1 ]]; then export DEFY_VOLUME_TRACE=1; fi
    if [[ ${COMPARE:-0} == 1 ]]; then
        export DEFY_VOLUME_TRACE=1
        cargo build --offline --locked --release -p neuron-inspect --example focus-trace
        for comparison in bytes blocks; do
            if [[ $comparison == bytes ]]; then export DEFY_VOLUME_BYTES=1; else unset DEFY_VOLUME_BYTES; fi
            build_guest
            timeout 240s "${guest[@]}" -accel tcg,one-insn-per-tb=on -D /dev/stdout -d exec,nochain
        done | target/release/examples/focus-trace --compare-volume
        exit
    fi
    build_guest
    timeout 15s "${guest[@]}" 2>"$out/volume.log"
    cat "$out/volume.log"
    if [[ ${TRACE:-0} == 1 ]]; then
        grep -Eq "^matched (staggered )?volume timing " "$out/volume.log"
        cargo build --offline --locked --release -p neuron-inspect --example focus-trace
        timeout 240s "${guest[@]}" -accel tcg,one-insn-per-tb=on -D /dev/stdout -d exec,nochain |
            target/release/examples/focus-trace "$volume_mode"
    else
        grep -qx "first save and pinned cold read passed" "$out/volume.log"
        grep -qx "volume cold read complete" "$out/volume.log"
    fi
    if [[ ${STACK:-0} == 1 ]]; then
        cargo build --offline --locked --release -p neuron-inspect --example focus-trace
        trace_stack
    fi
    exit
fi

unset DEFY_SETTINGS_PARTS
if [[ ${PARTS:-0} == 1 ]]; then
    export DEFY_SETTINGS_PARTS=1
    build_guest
    cargo build --offline --locked --release -p neuron-inspect --example focus-trace
    trace_stack
    exit
fi

unset DEFY_SETTINGS_SPLIT
trace_mode=--settings-wired
runs=1
if [[ ${SPLIT:-0} == 1 ]]; then
    export DEFY_SETTINGS_SPLIT=1
    trace_mode=--settings-split
    runs=3
fi
unset DEFY_SETTINGS_MODE DEFY_SETTINGS_REPLIES
if [[ ${MODE:-0} == 1 ]]; then
    export DEFY_SETTINGS_MODE=1
    LATER=1
fi
unset DEFY_SETTINGS_LATER DEFY_SETTINGS_CUTS DEFY_SETTINGS_REPEAT DEFY_SETTINGS_EDIT
trace_args=("$trace_mode")
if [[ ${LATER:-0} == 1 || ${CUTS:-0} != 0 ]]; then
    export DEFY_SETTINGS_LATER=1
    trace_args+=(--later)
fi
export DEFY_SETTINGS_AUDIT=1
for mode in open blocked; do
    unset DEFY_SETTINGS_UNBLOCKED
    if [[ $mode == open ]]; then export DEFY_SETTINGS_UNBLOCKED=1; fi
    build_guest
    timeout 10s "${guest[@]}" 2>"$out/$mode.log"
    if grep -q '^failed' "$out/$mode.log"; then tail "$out/$mode.log" >&2; exit 1; fi
    grep '^keyboard ' "$out/$mode.log" >"$out/$mode.keys"
    [[ $(wc -l <"$out/$mode.keys") == $((runs * 452)) ]]
    if [[ $runs == 3 ]]; then
        head -n 452 "$out/$mode.keys" >"$out/$mode.reference"
        cmp "$out/$mode.reference" <(sed -n '453,904p' "$out/$mode.keys")
        cmp "$out/$mode.reference" <(tail -n 452 "$out/$mode.keys")
    fi
    [[ $(grep -c '^drain=.* held=false$' "$out/$mode.log") == "$runs" ]]
    grep '^drain=' "$out/$mode.log"
    if [[ -n ${DEFY_SETTINGS_LATER:-} ]]; then
        [[ $(grep -c '^later edit accepted' "$out/$mode.log") == "$runs" ]]
        grep '^later edit accepted' "$out/$mode.log"
        grep '^queued reply' "$out/$mode.log" >"$out/$mode.replies"
    fi
done
cmp "$out/open.keys" "$out/blocked.keys"
if [[ -n ${DEFY_SETTINGS_LATER:-} ]]; then
    cmp "$out/open.replies" "$out/blocked.replies"
    DEFY_SETTINGS_REPLIES=$(sed -n 's/^queued reply turn=\([0-9]*\) .*/\1/p' "$out/blocked.replies" | sort -nu)
    export DEFY_SETTINGS_REPLIES
fi

unset DEFY_SETTINGS_AUDIT
if [[ ${CUTS:-0} != 0 ]]; then
    export DEFY_SETTINGS_CUTS=1
    case "$CUTS" in
        1) expected=1704 ;;
        edit) expected=1752; export DEFY_SETTINGS_EDIT=1 ;;
        repeat) expected=2604; export DEFY_SETTINGS_REPEAT=1 ;;
        *) exit 2 ;;
    esac
    build_guest
    timeout 120s "${guest[@]}" 2>"$out/cuts.log"
    grep -x "wired recovered $expected interrupted saves" "$out/cuts.log"
    unset DEFY_SETTINGS_CUTS DEFY_SETTINGS_REPEAT DEFY_SETTINGS_EDIT
fi

if [[ ${TRACE:-0} == 1 || ${TRACE_STACK:-0} == 1 ]]; then
    build_guest
    cargo build --offline --locked --release -p neuron-inspect --example focus-trace
    if [[ ${TRACE:-0} == 1 ]]; then
        timeout 200s "${guest[@]}" -accel tcg,one-insn-per-tb=on -D /dev/stdout -d exec,nochain | target/release/examples/focus-trace "${trace_args[@]}"
    fi
    if [[ ${TRACE_STACK:-0} == 1 ]]; then
        trace_stack
    fi
fi
