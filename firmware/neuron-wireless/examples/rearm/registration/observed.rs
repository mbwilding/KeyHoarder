use super::{ACQUIRED, BASE, END, MASK, P0, PEND, Port, check, get, handoff, put};
use defy_core::diagnostics;
use embassy_time::Instant;

const RTC1: usize = 0x20004000;
const FREQ: u64 = 32768;
const RECORDED: u32 = 28;
const DIVIDE_46: u32 = 29;
const FROZEN: u32 = 35;
const DIVIDE_64_GAP: u32 = 36;
const DIVIDE_46_GAP: u32 = 37;
const NO_HOUSEKEEPING: u32 = 38;

pub(super) fn advance(ms: u32, prescaler: u32) -> u32 {
    put(RTC1 + 0x508, prescaler);
    let ticks = (u64::from(ms) * FREQ).div_ceil(1000) / u64::from(prescaler + 1);
    put(RTC1 + 0x504, ticks as u32);
    Instant::now().as_millis() as u32
}

fn recorded(n: u32, socket: usize) -> u32 {
    let mut last = (0, 260);
    for point in [
        (5, 347),
        (8, 411),
        (16, 586),
        (20, 672),
        (29, 871 + socket as u32),
        (32, 931),
        (33, 946),
    ] {
        if n <= point.0 {
            return last.1 + (point.1 - last.1) * (n - last.0) / (point.0 - last.0);
        }
        last = point;
    }
    unreachable!()
}

pub(super) fn replay(
    group: u32,
    first: usize,
    time: &core::cell::Cell<u32>,
    mut poll: impl FnMut(),
    known: impl Fn() -> [bool; 2],
) {
    let measured = matches!(group, RECORDED | FROZEN..=NO_HOUSEKEEPING);
    let divider = if group == DIVIDE_46 { 45 } else { 0 };
    let trace = |port| diagnostics::port(port).snapshot();
    let mut response = [0x82; 2];
    let mut previous = 0;
    for n in 1..=33 {
        let order = if measured && recorded(n, 0) != recorded(n, 1) {
            [0, 1]
        } else {
            [first, 1 - first]
        };
        for i in order {
            if n == 33 && i == 1 {
                continue;
            }
            let ms = if measured { recorded(n, i) } else { n * 1000 };
            let now = advance(ms, divider);
            assert!(now >= previous);
            previous = now;
            time.set(now);
            poll();
            check(BASE[i], response[i]);
            put(BASE[i] + 0x400, 1);
            handoff::receive(i, if i == 0 { &[255, 255] } else { &[] }, false);
            put(PEND, MASK[i]);
            poll();
            response[i] = if i == 1 {
                0x81
            } else if n == 3 && (measured || divider != 0) {
                0x84
            } else {
                0x82
            };
            check(BASE[i], response[i]);
            put(BASE[i] + 0x400, 0);
            let port = [Port::One, Port::Two][i];
            let state = get(BASE[i] + 0x400)
                | get(BASE[i] + ACQUIRED) << 2
                | get(BASE[i] + END) << 3
                | ((get(P0 + 0x510) >> (28 + i)) & 1) << 4;
            diagnostics::port(port).sample(state as u16);
            let snapshot = trace(port);
            assert_eq!(snapshot[1], n as u16);
            assert_eq!(snapshot[9], now as u16);
            assert_eq!(known(), [false; 2]);
        }
    }
    let one = trace(Port::One);
    let two = trace(Port::Two);
    assert_eq!(&one[..8], &[1, 33, 2, 2, 0, 0, 0, 0]);
    assert_eq!(&two[..8], &[1, 32, 0, 0, 0, 0, 0, 0]);
    if measured {
        assert_eq!([one[8], two[8], one[9], two[9]], [0, 0, 946, 931]);
        assert_eq!([one[10], two[10]], [16, 16]);
        for second in 1..=48 {
            let elapsed = match group {
                FROZEN => 0,
                DIVIDE_46_GAP => second * 1000 / 46,
                DIVIDE_64_GAP => second * 1000 / 64,
                _ => second * 1000,
            };
            time.set(advance(946 + elapsed, 0));
            if group != NO_HOUSEKEEPING {
                poll();
            }
        }
        if matches!(group, RECORDED | DIVIDE_46_GAP) {
            assert_eq!([trace(Port::One)[8], trace(Port::Two)[8]], [1, 1]);
        } else {
            assert_eq!(trace(Port::One), one);
            assert_eq!(trace(Port::Two), two);
            if group == NO_HOUSEKEEPING {
                poll();
                assert_eq!([trace(Port::One)[8], trace(Port::Two)[8]], [1, 1]);
            }
        }
    } else if divider == 45 {
        assert_eq!([one[9], two[9]], [717, 695]);
    } else {
        assert_eq!([one[9], two[9]], [33_000, 32_000]);
    }
}
