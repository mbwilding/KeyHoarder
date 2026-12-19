TRIAL_SYMBOLS="$PWD/$out/bounded.rs" rustc --edition 2024 --target thumbv7em-none-eabihf --cfg historical --cfg bounded --cfg rc_replay -C panic=abort -O \
    -C link-arg=-Ttools/connection/link.x tools/trial/startup.rs -o "$out/rc.elf"
for scenario in {4..12}; do
    for clocks in {25..56}; do
        if (( clocks == 56 )); then
            expected="stall N2 LFCLKSTAT"
        elif (( (scenario - 4) % 3 != 0 )); then
            expected="blocked watchdog"
        else
            case "$clocks" in
                25|26|27|33|35|55) expected="reached USB power check" ;;
                28|36|37|38|39|4?|50) expected="blocked LF source" ;;
                29|30|31) expected="timeout LF" ;;
                32|34|52) expected="lost clock" ;;
                51) expected="timeout HF" ;;
                53) expected="timeout RTC clear" ;;
                54) expected="timeout RTC progress" ;;
            esac
        fi
        trace="$out/rc.trace"
        if ! run_startup "$scenario" "$clocks" "$trace" rc bounded 2>"$out/rc.log" ||
           ! grep -Fxq "$expected" "$out/rc.log" ||
           grep -Eiq 'invalid (read|write)|bad offset|unimplemented|^0x000(78650|78680|7ca50):' "$trace"; then
            cat "$out/rc.log" >&2
            tail -15 "$trace" >&2
            echo "RC replay failed for boot $scenario input $clocks, expected $expected" >&2
            exit 1
        fi
        if (( clocks == 56 )); then continue; fi
        for pc in 7b698 7c482 7c49a 25fe0 2600a 287f4 2e100; do
            grep -qi "^0x000$pc:" "$trace"
        done
    done
done
echo "288 RC startup cases passed. 18 reached USB setup, 75 stopped on injected conflicts or faults, 186 refused inherited watchdogs and 9 stalled in N2."
