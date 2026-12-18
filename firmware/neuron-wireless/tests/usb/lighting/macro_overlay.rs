use super::{Events, Io, Key, keyboard_reports, lens, map_keys, request, scan, session};

const START: u32 = 500;
const SMART: u8 = 4;

fn run(program: &str, test: impl Fn(&Io, &Events, &mut dyn FnMut(), bool)) {
    for focus in [false, true] {
        session(|io, events, poll| {
            map_keys(io, poll, &[53852, 53853, 54112]);
            request(io, poll, &format!("macros.map {program} 0 0\n"));
            test(io, events, poll, focus);
        });
    }
}

fn start(io: &Io, events: &Events, poll: &mut dyn FnMut(), focus: bool, now: u32, id: u8) -> u8 {
    scan(events, now, 0);
    if focus {
        request(io, poll, &format!("macros.trigger {id}\n"));
        0
    } else {
        1 << id
    }
}

fn advance(events: &Events, now: u32, bits: u8) {
    for _ in 0..16 {
        scan(events, now, bits);
    }
}

fn gestures(io: &Io, poll: &mut dyn FnMut(), expected: &[(u8, u8)]) {
    poll();
    for &(kind, value) in expected {
        lens(io, kind, value);
        poll();
    }
    assert_eq!(io.recv(0x83), None);
}

#[test]
fn waits_between_smart_down_and_up_cannot_produce_a_hold() {
    for program in [
        "3 211 96 2 1 44 4 211 96",
        "9 3 211 96 3 210 93 4 211 96 0 2 1 44",
        "5 210 93 0 3 211 96 2 1 44 4 211 96",
    ] {
        run(program, |io, events, poll, focus| {
            let bits = start(io, events, poll, focus, START, 0);
            for delta in [0, 100, 201, 299] {
                advance(events, START + delta, bits);
                gestures(io, poll, &[]);
            }
            advance(events, START + 300, bits);
            advance(events, START + 301, 0);
            gestures(io, poll, &[(1, 1)]);
            advance(events, START + 600, 0);
            gestures(io, poll, &[]);
        });
    }
}

#[test]
fn child_and_parent_taps_share_one_double_tap_even_across_long_waits() {
    for program in [
        "5 211 96 2 1 44 5 210 93 0 5 211 96",
        "3 210 93 2 1 44 5 211 96 0 5 211 96",
        "12 211 96 210 93 0 0 0 2 1 44 5 211 96",
    ] {
        run(program, |io, events, poll, focus| {
            let bits = start(io, events, poll, focus, START, 0);
            for delta in [0, 101, 299] {
                advance(events, START + delta, bits);
                gestures(io, poll, &[]);
            }
            advance(events, START + 300, bits);
            gestures(io, poll, &[(1, 3), (1, 0)]);
            advance(events, START + 600, 0);
            gestures(io, poll, &[]);
        });
    }
}

#[test]
fn strict_tap_deadline_uses_outer_start_even_if_the_child_starts_later() {
    for now in [START, u32::MAX - 50] {
        run("2 0 60 3 210 93 0 5 211 96", |io, events, poll, focus| {
            let bits = start(io, events, poll, focus, now, 0);
            for delta in [0, 60, 100] {
                advance(events, now.wrapping_add(delta), bits);
                gestures(io, poll, &[]);
            }
            advance(events, now.wrapping_add(101), 0);
            gestures(io, poll, &[(1, 1)]);
        });
    }
}

#[test]
fn normal_end_leaves_smart_down_for_a_later_macro_release() {
    for now in [START, u32::MAX - 150] {
        run("2 0 60 3 211 96 0 4 211 96", |io, events, poll, focus| {
            let bits = start(io, events, poll, focus, now, 0);
            advance(events, now, bits);
            advance(events, now.wrapping_add(60), bits);
            advance(events, now.wrapping_add(200), 0);
            gestures(io, poll, &[]);
            advance(events, now.wrapping_add(201), 0);
            gestures(io, poll, &[(1, 2)]);
            let later = now.wrapping_add(220);
            let bits = start(io, events, poll, focus, later, 1);
            advance(events, later, bits);
            gestures(io, poll, &[(1, 0)]);
        });
    }
}

#[test]
fn simple_operands_forward_every_edge_and_do_not_infer_an_up_at_end() {
    for (low, kind, value) in [(97, 3, 1), (98, 4, 2)] {
        let program = format!("9 4 211 {low} 3 211 {low} 3 210 93 0 9 3 211 {low} 2 1 44");
        run(&program, |io, events, poll, focus| {
            let bits = start(io, events, poll, focus, START, 0);
            advance(events, START, bits);
            gestures(io, poll, &[(kind, 0), (kind, value), (kind, value)]);
            advance(events, START + 300, bits);
            advance(events, START + 600, 0);
            gestures(io, poll, &[]);
        });
    }
}

#[test]
fn a_pending_physical_tap_can_be_completed_by_a_delayed_child() {
    run("3 210 93 0 2 1 44 5 211 96", |io, events, poll, focus| {
        scan(events, START - 50, SMART);
        scan(events, START - 40, 0);
        let bits = start(io, events, poll, focus, START, 0);
        advance(events, START, bits);
        advance(events, START + 299, bits);
        gestures(io, poll, &[]);
        advance(events, START + 300, bits);
        gestures(io, poll, &[(1, 3), (1, 0)]);
    });
}

#[test]
fn child_overlay_press_precedes_the_keyboard_group_that_it_publishes() {
    run(
        "9 6 5 3 210 93 7 5 11 0 5 211 98",
        |io, events, poll, focus| {
            let bits = start(io, events, poll, focus, START, 0);
            advance(events, START, bits);
            poll();
            lens(io, 4, 2);
            poll();
            let mut expected = [0; 30];
            expected[0] = 1;
            expected[2] = 1 << Key::B as u8;
            assert_eq!(io.recv(0x83).unwrap(), expected);
            poll();
            lens(io, 4, 0);
            keyboard_reports(io, poll, &[(0, 0)]);
        },
    );
}

#[test]
fn the_first_scan_after_end_handles_physical_edges_before_overdue_timers() {
    for second in [true, false] {
        run("5 211 96 2 1 44", |io, events, poll, focus| {
            let bits = start(io, events, poll, focus, START, 0);
            advance(events, START, bits);
            scan(events, START + 300, bits);
            gestures(io, poll, &[]);
            if second {
                scan(events, START + 301, bits | SMART);
                gestures(io, poll, &[(1, 3)]);
                scan(events, START + 302, bits);
                gestures(io, poll, &[(1, 0)]);
            } else {
                scan(events, START + 301, bits);
                gestures(io, poll, &[(1, 1)]);
            }
        });
    }
}

#[test]
fn expiry_on_the_trigger_cycle_precedes_the_first_macro_tap() {
    for age in [100, 101] {
        run("5 211 96", |io, events, poll, focus| {
            scan(events, START - age - 1, SMART);
            scan(events, START - age, 0);
            let bits = if focus {
                events.tick(START);
                request(io, poll, "macros.trigger 0\n");
                0
            } else {
                1
            };
            advance(events, START, bits);
            if age == 100 {
                gestures(io, poll, &[(1, 3), (1, 0)]);
            } else {
                gestures(io, poll, &[(1, 1)]);
            }
            advance(events, START + 101, 0);
            gestures(io, poll, if age == 100 { &[] } else { &[(1, 1)] });
        });
    }
}

#[test]
fn an_interval_inside_a_sequence_does_not_resolve_the_first_tap() {
    run("1 0 150 12 211 96 211 96 0 0", |io, events, poll, focus| {
        let bits = start(io, events, poll, focus, START, 0);
        for delta in [0, 150, 251, 299] {
            advance(events, START + delta, bits);
            gestures(io, poll, &[]);
        }
        advance(events, START + 300, bits);
        gestures(io, poll, &[(1, 3), (1, 0)]);
        advance(events, START + 450, bits);
        advance(events, START + 750, bits);
        advance(events, START + 1000, 0);
        gestures(io, poll, &[]);
    });
}

#[test]
fn a_child_can_release_a_physical_smart_press_on_either_side_of_the_hold_deadline() {
    for age in [200, 201] {
        run("3 210 93 0 4 211 96", |io, events, poll, focus| {
            scan(events, START - age, SMART);
            let bits = if focus {
                events.tick(START);
                request(io, poll, "macros.trigger 0\n");
                SMART
            } else {
                SMART | 1
            };
            advance(events, START, bits);
            if age == 201 {
                poll();
                advance(events, START, bits);
                gestures(io, poll, &[(1, 2), (1, 0)]);
            } else {
                gestures(io, poll, &[]);
            }
            advance(events, START + 101, 0);
            gestures(io, poll, if age == 200 { &[(1, 1)] } else { &[] });
        });
    }
}
