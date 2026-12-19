use super::*;
use hid_reports::{KEYBOARD_REPORT_BYTES, KEYBOARD_REPORT_ID};

const STALL_MS: usize = 10_000;
const HIGH: u8 = 1;
const LOW: u8 = 2;
const BOTH: [u8; 2] = [HIGH; 2];
const UP: [u8; 2] = [0; 2];

fn report(bits: [u8; 2]) -> [u8; KEYBOARD_REPORT_BYTES] {
    let mut data = [0; KEYBOARD_REPORT_BYTES];
    data[0] = KEYBOARD_REPORT_ID;
    for (side, keys) in [
        [Key::KpDecimal, Key::Esc],
        [Key::KpHexadecimal, Key::Backspace],
    ]
    .into_iter()
    .enumerate()
    {
        for (bit, key) in keys.into_iter().enumerate() {
            if bits[side] & (1 << bit) != 0 {
                let code = key as usize;
                data[2 + code / 8] |= 1 << (code % 8);
            }
        }
    }
    data
}

fn time(ms: usize) {
    put(RTC, ((ms + 2) * 32768).div_ceil(1000) as u32);
}

#[derive(Debug)]
enum Recovery {
    None,
    SecondRelease,
    FirstRelease,
    Held,
    Fresh,
    Timed,
    Tracked,
}

#[inline(never)]
pub(super) fn measure(
    case: usize,
    traffic: &Traffic,
    service: &mut impl FnMut(),
    usb: &mut impl FnMut(),
) {
    use Recovery::*;
    let first = case % 2;
    let order = [first, 1 - first];
    let (short, wide, recovery, arrival) = [
        (51, 100, None, 2),
        (52, 100, SecondRelease, 2),
        (51, 101, FirstRelease, 2),
        (52, 101, Held, 2),
        (51, 100, Fresh, 0),
        (51, 100, Fresh, 1),
        (50, 100, None, 0),
    ]
    .into_iter()
    .nth(case / 2)
    .unwrap();

    let recovery = if cfg!(feature = "rearm-tracked") {
        Tracked
    } else if cfg!(feature = "rearm-recovery") {
        Timed
    } else {
        recovery
    };
    let mut held = UP;
    for side in 0..2 {
        time(side);
        held[side] = HIGH;
        input(side, HIGH, service);
        usb();
        assert_eq!(traffic.keyboard.get(), report(held));
    }
    let baseline = traffic.reports.get();
    traffic.blocked.set(true);
    let mut expected = heapless::Vec::<[u8; 2], 320>::new();
    let mut ms = 0;
    let mut send = |side: usize, bits: u8| {
        ms += 10;
        time(ms);
        input(side, bits, service);
        usb();
        held[side] = bits;
        expected.push(held).unwrap();
    };
    for side in order {
        send(side, 0);
    }
    for (taps, base) in [(short, 0), (wide, HIGH)] {
        if base == HIGH {
            send(0, HIGH);
            send(1, HIGH);
        }
        for tap in 0..taps {
            send(tap % 2, base | LOW);
            send(tap % 2, base);
        }
    }
    for turn in (ms + 200..8000).step_by(200) {
        time(turn);
        for side in 0..2 {
            input(side, HIGH, service);
        }
        usb();
    }
    for (offset, side) in order.into_iter().enumerate() {
        time(8000 + offset * 10);
        input(side, 0, service);
        usb();
        held[side] = 0;
        expected.push(held).unwrap();
    }
    for turn in (8200..STALL_MS).step_by(200) {
        time(turn);
        for side in 0..2 {
            input(side, 0, service);
        }
        usb();
    }
    assert_eq!(traffic.reports.get(), baseline);
    assert!(traffic.blocked_polls.get() > 0);
    let blocked = expected.len();
    let remaining = expected[blocked - 2];
    if !matches!(recovery, None) {
        let pending = expected[0];
        expected.clear();
        if matches!(recovery, Fresh) && arrival == 1 {
            expected.push(pending).unwrap();
        }
        if matches!(recovery, Timed | Tracked) {
            expected.push(remaining).unwrap();
        }
        expected.push(UP).unwrap();
        if matches!(recovery, Held) {
            expected.push(BOTH).unwrap();
        }
        if matches!(recovery, FirstRelease | Held) {
            expected.extend_from_slice(&[remaining, UP]).unwrap();
        }
    }
    let backlog = expected.len();
    expected.extend_from_slice(&[[LOW, 0], UP]).unwrap();
    traffic.blocked.set(false);
    let other_reports = if matches!(recovery, None) { 0 } else { 3 };
    let cancellation = usize::from(matches!(recovery, Fresh) && arrival == 0);
    let neutral = if matches!(recovery, Timed | Tracked) {
        1
    } else if matches!(recovery, Fresh) {
        arrival
    } else {
        0
    };
    let mut keys = 0;
    let mut live = 0;
    for turn in 0..expected.len() + 8 {
        time(1 + STALL_MS + turn);
        if turn == arrival {
            input(0, LOW, service);
        } else if turn == arrival + 1 {
            input(0, 0, service);
        } else {
            service();
        }
        let before = traffic.keyboard_reports.get();
        usb();
        if traffic.keyboard_reports.get() != before {
            assert_eq!(traffic.keyboard_reports.get(), before + 1);
            let prior = if keys <= neutral { 0 } else { other_reports };
            assert_eq!(turn, cancellation + keys + prior);
            assert_eq!(traffic.keyboard.get(), report(expected[keys]), "key {keys}");
            if keys == backlog {
                live = turn.checked_sub(arrival).unwrap();
            }
            keys += 1;
        }
    }
    assert_eq!(keys, expected.len());
    assert_eq!(live + arrival, cancellation + backlog + other_reports);
    assert_eq!(traffic.reports.get() - baseline, keys + other_reports);
    assert!(!traffic.keys_down.get());
    assert!(traffic::take_event(&traffic.event).is_none());
    // Only layer resynchronisation after recovery may follow the initial layer event.
    assert_eq!(traffic::events().1, Some(Event::Layer(0)));
    print(format_args!(
        "stall ms={STALL_MS} first={first} short={short} wide={wide} blocked={blocked} recovery={recovery:?} snapshots={backlog} arrival={arrival} live_wait={live}"
    ));
}
