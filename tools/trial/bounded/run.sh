# Sourced by loader.sh with the pinned historical images and run_startup.
if [[ ${CANDIDATE:-0} == 1 ]]; then
    cmp "$out/application.bin" "$out/bounded.bin"
else
    bash tools/trial/bounded/build.sh "$out"
fi
if [[ ${RC_TRIAL:-0} == 1 ]]; then
    source tools/trial/bounded/rc_cases.sh
    return
fi
TRIAL_SYMBOLS="$PWD/$out/bounded.rs" rustc --edition 2024 --target thumbv7em-none-eabihf --cfg historical --cfg bounded -C panic=abort -O \
    -C link-arg=-Ttools/connection/link.x tools/trial/startup.rs -o "$out/bounded.elf"

for scenario in {4..12}; do
    for clocks in {1..24}; do
        if (( clocks == 3 )); then
            expected="stall N2 LFCLKSTAT"
        elif (( (scenario - 4) % 3 != 0 )); then
            expected="blocked watchdog"
        else
            case "$clocks" in
                1|2|4|5|7|8|9|10|11|13|18|19) expected="reached USB power check" ;;
                6|23) expected="timeout RTC clear" ;;
                12|22) expected="timeout LF" ;;
                14|20) expected="timeout HF" ;;
                15) expected="blocked LF source" ;;
                16|21) expected="lost clock" ;;
                17|24) expected="timeout RTC progress" ;;
                *) exit 1 ;;
            esac
        fi
        trace="$out/bounded.trace"
        if ! run_startup "$scenario" "$clocks" "$trace" bounded bounded 2>"$out/bounded.log" ||
           ! grep -Fxq "$expected" "$out/bounded.log" ||
           grep -Eiq 'invalid (read|write)|bad offset|unimplemented|^0x000(78650|78680|7ca50):' "$trace"; then
            cat "$out/bounded.log" >&2
            echo "Bounded clock replay failed for boot $scenario input $clocks, expected $expected" >&2
            exit 1
        fi
        if (( clocks != 3 )); then
            for pc in 25fe0 287f4 2e100; do
                grep -qi "^0x000$pc:" "$trace"
            done
        fi
    done
done
echo "216 bounded clock cases matched. 36 reached USB setup, 33 stopped on clock or RTC faults, 138 refused inherited watchdogs and 9 stalled inside N2."
