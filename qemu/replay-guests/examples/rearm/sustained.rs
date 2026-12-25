use super::*;
use dygma_protocol::{MAX_PAYLOAD, Side};
use dygma_split_link::half_lighting::HalfLighting;
use keyboard_engine::delivery::Display;
use keyboard_engine::lighting::{Lighting, RETRY_LAYERS, Update};
use usb::Traffic;

const RTC_COUNTER: usize = 0x20004504;
const POLL: &[u8] = &[0xff; 2];

#[inline(never)]
#[unsafe(no_mangle)]
fn hid_edge() {
    core::hint::black_box(112);
}

#[inline(never)]
#[unsafe(no_mangle)]
fn drained() {
    core::hint::black_box(113);
}

fn send(i: usize, bytes: &[u8]) {
    put(RTC_COUNTER, get(RTC_COUNTER) + 33);
    transfer(i, bytes);
}

pub(super) fn transfer(i: usize, bytes: &[u8]) {
    let regs = [embassy_nrf::pac::SPIS1, embassy_nrf::pac::SPIS2][i];
    assert!(regs.intenset().read().end());
    regs.intenset().write_value(Default::default());
    handoff::receive(i, bytes, false);
    put(PEND, MASK[i]);
}

fn saturate(keys: usize, frame: &[u8], service: &mut impl FnMut()) {
    let base = BASE[keys];
    let regs = [embassy_nrf::pac::SPIS1, embassy_nrf::pac::SPIS2][keys];
    // The RAM model needs an explicit END mask and a pend on re-enable.
    send(keys, frame);
    check(base, 0x80);
    assert!(!regs.intenset().read().end());
    handoff::receive(keys, POLL, false);
    assert_eq!(get(base + RELEASE), 0);
    assert_eq!(get(base + END), 1);
    service();
    assert!(regs.intenset().read().end());
    put(PEND, MASK[keys]);
    service();
    check(base, 0x82);
}

fn confirm(i: usize, service: &mut impl FnMut()) {
    check(BASE[i], 0x80);
    send(i, POLL);
    service();
}

fn write(i: usize, command: u8, payload: &[u8], service: &mut impl FnMut()) {
    let frame = frames::frame(i as u8 + 1, command, payload, 1);
    send(i, POLL);
    service();
    send(i, &[2, 1]);
    check(BASE[i], 0x80);
    send(i, POLL);
    check(BASE[i], 0x80);
    service();
    send(i, &frame[..2 + SLOT_SIZE]);
    service();
    confirm(i, service);
}

fn verify_light(i: usize, index: u8, lights: &Lighting) {
    let update = match index {
        0..=9 => Update::Keys(index),
        10..=12 => Update::Palette(index - 10),
        13..=22 => Update::Underglow(index - 13),
        23 => Update::Brightness,
        24 => Update::Mode,
        _ => unreachable!(),
    };
    let expected = lights
        .packet(
            [Side::Left, Side::Right][i],
            update,
            true,
            true,
            index != 24,
            &mut [0; MAX_PAYLOAD],
        )
        .unwrap()
        .to_spi_slot()
        .unwrap();
    let base = BASE[i];
    assert_eq!(get(base + RELEASE), 1);
    assert_eq!(get(base + 0x548) as usize, 2 + SLOT_SIZE);
    let tx = get(base + 0x544) as *const u8;
    let reply = unsafe { core::slice::from_raw_parts(tx, 2 + SLOT_SIZE) };
    assert_eq!(&reply[..2], &[34, 3]);
    assert_eq!(&reply[2..], &expected);
}

fn resume(traffic: &Traffic, usb: &mut impl FnMut(), port: usize, held: bool) -> usize {
    traffic.blocked.set(false);
    let mut edges = 0;
    let mut down = traffic.keys_down.get();
    for _ in 0..100 {
        let before = traffic.keyboard_reports.get();
        usb();
        let now = traffic.keys_down.get();
        if before != traffic.keyboard_reports.get() {
            assert_ne!(now, down);
            let mut expected = [0; 30];
            expected[0] = 1;
            if now {
                let code = [Key::Esc, Key::Backspace][port] as usize;
                expected[2 + code / 8] = 1 << (code % 8);
            }
            assert_eq!(traffic.keyboard.get(), expected);
            hid_edge();
            edges += 1;
            down = now;
        }
    }
    drained();
    assert_eq!(down, held);
    edges
}

#[inline(never)]
fn factory() -> Lighting {
    let mut display = Display::default();
    keyboard_settings::Configuration::new().apply_lighting(&mut display);
    display.state
}

pub(super) fn run(traffic: &Traffic, service: &mut impl FnMut(), usb: &mut impl FnMut()) -> ! {
    let lights = factory();
    for (keys, base) in BASE.into_iter().enumerate() {
        let led = keys ^ 1;
        write(led, RETRY_LAYERS, &[], service);
        let output = traffic.output_len.get();
        traffic::load(traffic::Script::colors());
        let mut reports = traffic.reports.get();
        let mut blocked = traffic.blocked_polls.get();
        traffic.blocked.set(true);
        for index in 0..25 {
            if index == 5 {
                write(led, RETRY_LAYERS, &[], service);
            }
            check(BASE[led], 0x85);
            for _ in 0..index % 4 {
                check(base, 0x82);
                send(keys, POLL);
                service();
            }
            check(base, 0x82);
            let full = index % 5 == 0;
            send(led, POLL);
            if full {
                service();
            }
            send(keys, POLL);
            if !full || index <= 5 {
                service();
            }
            check(base, 0x82);
            let count = if index == 24 { 3 } else { 4 };
            let frame = frames::frame(keys as u8 + 1, HAS_KEYS, &[1, 0, 0, 0, 0], count);
            send(keys, &[2, 1]);
            send(led, &[2, 2]);
            usb();
            check(base, 0x80);
            send(keys, POLL);
            if full {
                check(base, 0x80);
                saturate(keys, &frame[..2 + count * SLOT_SIZE], service);
            } else {
                service();
            }
            verify_light(led, index, &lights);
            send(led, &[0xff; 2 + SLOT_SIZE]);
            usb();
            if full {
                service();
            } else {
                check(base, 0x80);
                send(keys, &frame[..2 + count * SLOT_SIZE]);
                service();
                confirm(keys, service);
            }
            usb();
            assert_eq!(traffic.reports.get(), reports);
            if index == 1 {
                assert!(traffic.blocked_polls.get() > blocked);
                assert_eq!(resume(traffic, usb, keys, false), 8);
                reports = traffic.reports.get();
                blocked = traffic.blocked_polls.get();
                traffic.blocked.set(true);
            }
        }
        check(BASE[led], 0x82);
        assert!(traffic.blocked_polls.get() > blocked);
        assert!(traffic.input.get().is_empty());
        assert!(traffic::finished(traffic.replies.get()));
        assert_eq!(
            traffic.output_len.get() - output,
            traffic::Script::colors().output()
        );
        let retained = resume(traffic, usb, keys, true);
        assert_eq!(retained, 91);
        write(keys, HAS_KEYS, &[0; 5], service);
        assert_eq!(resume(traffic, usb, keys, false), 1);
    }
    passed()
}
