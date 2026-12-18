use super::*;
use core::task::Poll;

const PREFIX: &[u8] = b"keymap.custom 41 4 5 6 7 8 9 0 0 15 14 13 12 11 10 42";
pub(super) static MAP: [u8; PREFIX.len() + 784 * 2 + 1] = traffic::line(PREFIX, b" 0");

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
    let (entries, budget) = [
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
    ][index];
    let separate = index >= 9;
    let inject = index == 11;
    let fallback = entries > 512 || inject;
    let mut held = [0; 2];
    for i in 0..2 {
        time(i);
        input(i, 1, service);
        held[i] = 1;
        usb();
        assert_eq!(traffic.keyboard.get(), packet(held));
    }
    let mut expected = heapless::Vec::<[u8; 2], 180>::new();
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
    assert_eq!(traffic.reports.get(), before);
    assert_eq!(events.release_log(), (entries.min(512), entries > 512));
    for ms in [400, 700, 1000] {
        time(ms);
        for i in 0..2 {
            input(i, 0, service);
        }
        usb();
    }
    traffic.input.set(b"colormap.map\n");
    traffic.output_len.set(0);
    traffic.replies.set(0);
    for _ in 0..4 {
        usb();
    }
    assert!(traffic.output_len.get() > 0);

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

    let mut batches = pin!(events.replay_batched_expiry(budget, separate));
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
        pair([&[2, 2]; 2]);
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
        usb();
        service();
        expiry_end();
        for base in BASE {
            assert_eq!(get(base + RELEASE), 1);
        }
        assert_eq!(traffic.output_len.get(), bytes + 64);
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
            entries.div_ceil(budget) + usize::from(separate)
        }
    );
    assert_eq!(traffic.reports.get(), before);
    if !fallback {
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
        usb();
        if prior != traffic.keyboard_reports.get() {
            assert_eq!(traffic.keyboard.get(), packet(expected[keys]));
            keys += 1;
            if fallback {
                assert_eq!(events.release_log().1, keys < expected.len());
            }
        }
    }
    assert_eq!(keys, expected.len());
    assert_eq!(events.release_log(), (0, false));
    assert_eq!(traffic.output_len.get(), TABLE);
    assert_eq!(traffic.replies.get(), TABLE.div_ceil(64));
    assert!(!traffic.keys_down.get());
    print(format_args!(
        "expiry entries={entries} budget={budget} separate={separate} inject={inject} turns={turns} keys={keys} focus={TABLE}"
    ));
}
