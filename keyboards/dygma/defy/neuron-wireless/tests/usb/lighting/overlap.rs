use super::{Events, Io, Key, keyboard_reports, map_keys, request, scan, session};

const A: u8 = 1 << Key::A as u8;
const B: u8 = 1 << Key::B as u8;
const C: u8 = 1 << Key::C as u8;
const SHIFT: u8 = 2;
const QUKEY: u8 = 1;
const PLAIN: u8 = 2;

fn configure(io: &Io, poll: &mut dyn FnMut(), plain: Key) {
    request(io, poll, "superkeys.map 2052 736 1 1 1 1\n");
    map_keys(io, poll, &[53980, plain as u16, Key::C as u16]);
}

fn prime_tap(io: &Io, events: &Events, poll: &mut dyn FnMut()) {
    scan(events, 90, 4);
    scan(events, 92, 0);
    scan(events, 94, 0);
    keyboard_reports(io, poll, &[(0, C), (0, 0)]);
}

fn release(io: &Io, events: &Events, poll: &mut dyn FnMut(), bits: u8) {
    scan(events, 140, bits);
    keyboard_reports(io, poll, &[]);
    scan(events, 141, bits);
}

fn finish(events: &Events) {
    scan(events, 160, 0);
    scan(events, 161, 0);
    scan(events, 162, 0);
}

#[test]
fn plain_press_masks_a_flagged_qukey_tap_even_after_the_plain_key_lifts() {
    for remaining in [PLAIN, QUKEY] {
        session(|io, events, poll| {
            configure(io, poll, Key::B);
            prime_tap(io, events, poll);
            scan(events, 100, QUKEY);
            scan(events, 110, QUKEY);
            keyboard_reports(io, poll, &[(SHIFT, 0), (SHIFT, A)]);
            scan(events, 120, QUKEY | PLAIN);
            keyboard_reports(io, poll, &[(0, A), (0, A | B)]);
            release(io, events, poll, remaining);
            keyboard_reports(io, poll, &[(0, if remaining == QUKEY { A } else { B })]);
            finish(events);
            keyboard_reports(io, poll, &[(0, 0)]);
        });
    }
}

#[test]
fn flagged_tap_after_a_plain_press_keeps_shift_until_the_tap_lifts() {
    for remaining in [PLAIN, QUKEY] {
        session(|io, events, poll| {
            configure(io, poll, Key::B);
            scan(events, 100, PLAIN);
            scan(events, 120, QUKEY | PLAIN);
            keyboard_reports(io, poll, &[(0, B), (SHIFT, B), (SHIFT, A | B)]);
            release(io, events, poll, remaining);
            if remaining == QUKEY {
                keyboard_reports(io, poll, &[(SHIFT, A)]);
                finish(events);
                keyboard_reports(io, poll, &[(SHIFT, 0), (0, 0)]);
            } else {
                keyboard_reports(io, poll, &[(SHIFT, B), (0, B)]);
                finish(events);
                keyboard_reports(io, poll, &[(0, 0)]);
            }
        });
    }
}

#[test]
fn queued_rollover_drops_shift_before_the_next_letter_even_during_release_restoration() {
    session(|io, events, poll| {
        configure(io, poll, Key::B);
        scan(events, 100, QUKEY);
        scan(events, 120, QUKEY | PLAIN);
        scan(events, 140, PLAIN);
        scan(events, 145, PLAIN);
        keyboard_reports(io, poll, &[]);
        scan(events, 146, PLAIN);
        keyboard_reports(io, poll, &[(SHIFT, 0), (SHIFT, A)]);
        scan(events, 147, PLAIN);
        keyboard_reports(io, poll, &[(0, A), (0, A | B)]);
        scan(events, 148, PLAIN);
        keyboard_reports(io, poll, &[]);
        scan(events, 149, PLAIN);
        keyboard_reports(io, poll, &[(0, B)]);
        finish(events);
        keyboard_reports(io, poll, &[(0, 0)]);
    });
}

#[test]
fn flags_on_a_qukey_modifier_hold_survive_a_plain_press() {
    for remaining in [PLAIN, QUKEY] {
        session(|io, events, poll| {
            configure(io, poll, Key::B);
            scan(events, 100, QUKEY);
            scan(events, 351, QUKEY);
            scan(events, 360, QUKEY | PLAIN);
            keyboard_reports(io, poll, &[(5, 0), (5, B)]);
            scan(events, 370, remaining);
            scan(events, 371, remaining);
            keyboard_reports(
                io,
                poll,
                &[(
                    if remaining == QUKEY { 5 } else { 0 },
                    if remaining == QUKEY { 0 } else { B },
                )],
            );
            scan(events, 380, 0);
            scan(events, 381, 0);
            keyboard_reports(io, poll, &[(0, 0)]);
        });
    }
}

#[test]
fn matching_usage_retriggers_before_switching_between_plain_and_flagged_a() {
    for first in [PLAIN, QUKEY] {
        for remaining in [PLAIN, QUKEY] {
            session(|io, events, poll| {
                configure(io, poll, Key::A);
                prime_tap(io, events, poll);
                scan(events, 100, first);
                scan(events, 120, QUKEY | PLAIN);
                if first == QUKEY {
                    keyboard_reports(
                        io,
                        poll,
                        &[(SHIFT, 0), (SHIFT, A), (SHIFT, 0), (0, 0), (0, A)],
                    );
                } else {
                    keyboard_reports(io, poll, &[(0, A), (0, 0), (SHIFT, 0), (SHIFT, A)]);
                }
                release(io, events, poll, remaining);
                if first == PLAIN && remaining == PLAIN {
                    keyboard_reports(io, poll, &[(0, A)]);
                } else {
                    keyboard_reports(io, poll, &[]);
                }
                finish(events);
                if first == PLAIN && remaining == QUKEY {
                    keyboard_reports(io, poll, &[(SHIFT, 0), (0, 0)]);
                } else {
                    keyboard_reports(io, poll, &[(0, 0)]);
                }
            });
        }
    }
}
