use super::*;
use core::task::Poll;
use traffic::Script;
#[path = "chord.rs"]
mod chord;
#[path = "executor.rs"]
pub(super) mod executor;
#[path = "retry.rs"]
mod retry;

/// The expiry keymap: two prefix keys around six keys per row on each side.
pub(super) fn keymap(script: Script, left: u16, right: u16) -> Script {
    let keys: [u16; 64] = [
        left, 4, 5, 6, 7, 8, 9, 0, 0, 15, 14, 13, 12, 11, 10, right, 50, 51, 52, 53, 54, 55, 0, 0,
        0, 0, 70, 69, 68, 67, 66, 65, 56, 57, 58, 59, 60, 61, 0, 0, 0, 0, 76, 75, 74, 73, 72, 71,
        62, 63, 64, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 79, 78, 77,
    ];
    script.keymap(&keys, 0)
}

#[inline(never)]
#[unsafe(no_mangle)]
fn expiry_begin() {
    core::hint::black_box(151);
}

#[inline(never)]
#[unsafe(no_mangle)]
fn expiry_end() {
    core::hint::black_box(152);
}

fn time(ms: usize) {
    put(RTC, ((ms + 2) * 32768).div_ceil(1000) as u32);
}

fn packet(bits: [u8; 2]) -> [u8; 30] {
    let mut bytes = [0; 30];
    bytes[0] = 1;
    for (side, held) in bits.into_iter().enumerate() {
        if held & 1 != 0 {
            bytes[7] |= 2 << side;
        }
        for i in 0..6 {
            if held & (2 << i) != 0 {
                let code = 4 + side * 6 + i;
                bytes[2 + code / 8] |= 1 << (code % 8);
            }
        }
    }
    bytes
}

#[inline(never)]
pub(super) fn measure(
    index: usize,
    events: &Events,
    traffic: &Traffic,
    service: &mut impl FnMut(),
    usb: &mut impl FnMut(),
) {
    const EXPIRY: &[(usize, usize)] = &[
        (511, 0),
        (511, 128),
        (511, 64),
        (511, 32),
        (511, 16),
        (512, 32),
        (513, 32),
        (511, 512),
        (511, 256),
        (511, 256),
        (512, 256),
        (511, 256),
    ];
    let retry = index.checked_sub(154 - 44);
    let chord = index.checked_sub(EXPIRY.len()).map(|i| {
        if retry.is_some() {
            let mut case = chord::Case::new(140 - 56);
            case.consecutive = retry.is_some_and(retry::consecutive);
            case.mixed = retry.is_some_and(retry::mixed);
            case
        } else {
            chord::Case::new(i)
        }
    });
    let (entries, budget) = EXPIRY.get(index).copied().unwrap_or((511, 256));
    let separate = index >= 9;
    let inject = index == 11;
    let fallback = entries > 512 || inject;
    let mut expected = heapless::Vec::<[u8; 2], 180>::new();
    let before = if let Some(case) = chord {
        case.fill(traffic, service, usb, &mut expected)
    } else {
        let mut held = [0; 2];
        for i in 0..2 {
            time(i);
            input(i, 1, service);
            held[i] = 1;
            usb();
            assert_eq!(traffic.keyboard.get(), packet(held));
        }
        let before = traffic.reports.get();
        traffic.blocked.set(true);
        let mut send = |side: usize, bits: u8| {
            time(10 + expected.len());
            input(side, bits, service);
            held[side] = bits;
            expected.push(held).unwrap();
            usb();
        };
        let mut left = entries - 2;
        for i in 0..(entries - 2usize).div_ceil(6) {
            let n = left.min(6);
            send(i % 2, (2u16 << n) as u8 - 1);
            send(i % 2, 1);
            left -= n;
        }
        send(0, 0);
        send(1, 0);
        before
    };
    assert_eq!(traffic.reports.get(), before);
    assert_eq!(events.release_log(), (entries.min(512), entries > 512));
    for ms in [400, 700, 1000] {
        time(ms);
        for i in 0..2 {
            input(i, 0, service);
        }
        usb();
    }
    let output = traffic.output_len.get();
    let replies = traffic.replies.get();
    traffic::load(Script::colors());
    for _ in 0..4 {
        usb();
    }
    assert!(traffic.output_len.get() > output);

    time(1009);
    service();
    pair([POLL; 2]);
    service();
    expiry_begin();
    pair([POLL; 2]);
    for base in BASE {
        assert_eq!(get(base + RELEASE), 1);
    }
    service();
    expiry_end();

    if let Some(case) = retry {
        return retry::measure(
            case,
            events,
            traffic,
            service,
            usb,
            &expected,
            (output, replies),
        );
    }

    let extra = chord.map_or(0, chord::Case::extra_turns);
    let mut batches =
        pin!(events.replay_batched_expiry(budget, separate, chord.map_or(0, |case| case.batch)));
    let mut turns = 0;
    loop {
        time(1009 + turns);
        service();
        if inject && turns == 2 {
            input(1, 6, service);
            input(1, 0, service);
            expected.extend_from_slice(&[[0, 6], [0, 0]]).unwrap();
            assert_eq!(events.release_log(), (512, true));
        }
        let bytes = traffic.output_len.get();
        expiry_begin();
        let final_poll = chord.is_some() && turns == 3 + extra;
        if let Some(case) = chord.filter(|_| final_poll) {
            case.schedule();
            chord::commit_begin();
        } else {
            pair([&[2, 2]; 2]);
        }
        let result = if turns == 0 {
            Poll::Pending
        } else if budget == 0 {
            events.replay_tracked_expiry();
            Poll::Ready(true)
        } else {
            batches
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
        };
        if final_poll {
            chord::commit_end();
            chord::check_arrivals();
        }
        usb();
        service();
        expiry_end();
        for base in BASE {
            assert_eq!(get(base + RELEASE), 1);
        }
        traffic::check(traffic.output_len.get() - bytes);
        if let Poll::Ready(expired) = result {
            assert_eq!(expired, !fallback);
            break;
        }
        turns += 1;
        assert!(turns <= 40);
    }
    assert_eq!(
        turns,
        if inject {
            2
        } else if budget == 0 || entries > 512 {
            1
        } else {
            entries.div_ceil(budget) + usize::from(separate) + extra
        }
    );
    assert_eq!(traffic.reports.get(), before);
    if let Some(case) = chord {
        assert_eq!(events.release_log(), (case.keys, false));
    } else if !fallback {
        assert_eq!(events.release_log(), (2, false));
        expected.clear();
        expected.extend_from_slice(&[[0, 1], [0, 0]]).unwrap();
    }
    traffic.blocked.set(false);
    let mut keys = 0;
    for turn in 0..expected.len() + 64 {
        time(1011 + turns + turn);
        service();
        let prior = traffic.keyboard_reports.get();
        let draining = chord.is_some() && keys < expected.len();
        let bytes = traffic.output_len.get();
        if draining {
            expiry_begin();
            pair([&[2, 2]; 2]);
        }
        usb();
        if draining {
            service();
            expiry_end();
            traffic::check(traffic.output_len.get() - bytes);
            for base in BASE {
                assert_eq!(get(base + RELEASE), 1);
            }
        }
        if prior != traffic.keyboard_reports.get() {
            assert_eq!(traffic.keyboard_reports.get(), prior + 1);
            let state = expected[keys];
            assert_eq!(
                traffic.keyboard.get(),
                if let Some(case) = chord {
                    chord::report(state, case.wide)
                } else {
                    packet(state)
                }
            );
            keys += 1;
            if fallback {
                assert_eq!(events.release_log().1, keys < expected.len());
            }
        }
    }
    assert_eq!(keys, expected.len());
    assert_eq!(events.release_log(), (0, false));
    assert!(traffic::finished(traffic.replies.get()));
    assert_eq!(traffic.output_len.get() - output, TABLE);
    assert_eq!(traffic.replies.get() - replies, TABLE / 64);
    assert!(!traffic.keys_down.get());
    assert!(traffic.input.get().is_empty());
    if let Some(case) = chord {
        print(format_args!("chord {case:?} reports={keys} config={TABLE}"));
        return;
    }
    print(format_args!(
        "expiry entries={entries} budget={budget} separate={separate} inject={inject} turns={turns} keys={keys} config={TABLE}"
    ));
}
