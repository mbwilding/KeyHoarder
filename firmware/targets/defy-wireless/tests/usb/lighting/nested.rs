use super::{
    Event, Key, address_and_configure, keyboard_reports, map_keys, request, scan, session,
};

const A: u8 = 1 << Key::A as u8;
const B: u8 = 1 << Key::B as u8;
const C: u8 = 1 << Key::C as u8;

fn play(program: &str, keys: &[u8]) {
    for focus in [false, true] {
        session(|io, events, poll| {
            request(io, poll, &format!("macros.map {program} 0 0\n"));
            map_keys(io, poll, &[53852]);
            if focus {
                request(io, poll, "macros.trigger 0\n");
            }
            for now in 100..=150 {
                scan(events, now, u8::from(!focus));
            }
            let reports = keys.iter().map(|&usage| (0, usage)).collect::<Vec<_>>();
            keyboard_reports(io, poll, &reports);
            for now in 151..=160 {
                scan(events, now, 0);
            }
            keyboard_reports(io, poll, &[]);
        });
    }
}

#[test]
fn injected_down_tap_and_sequence_enter_once_and_resume_the_caller() {
    for call in ["3 210 93 4 210 93 8 6", "5 210 93 8 6", "12 210 93 0 6 0 0"] {
        play(
            &format!("6 4 {call} 7 4 0 8 5"),
            &[A, A | B, A, A | C, A, 0],
        );
    }
    play("4 210 93 8 6 0 8 5", &[C, 0]);
}

#[test]
fn child_has_private_report_mode_and_shares_unsent_keys_with_parent() {
    play("9 6 4 3 210 93 6 6 7 6 7 4 0 6 5 7 5", &[A, A | B, A, 0]);
    play("9 3 210 93 7 5 0 9 6 5", &[]);
    play("3 210 93 7 5 0 9 6 5", &[B, 0]);
    play("9 5 210 93 7 5 0 9 6 5", &[B, 0]);
}

#[test]
fn only_outer_end_rebuilds_the_physical_report() {
    play(
        "6 4 3 210 93 7 4 0 6 5 3 210 94 0 8 6",
        &[A, A | B, A | B | C, A | B, B, 0],
    );
}

#[test]
fn recursion_is_skipped_but_the_same_child_can_be_called_twice() {
    play("3 210 92 8 4", &[A, 0]);
    play("3 210 93 3 210 93 8 4 0 3 210 92 8 5", &[B, 0, B, 0, A, 0]);
}

#[test]
fn nested_trigger_does_not_latch_a_flagged_tap_hold_before_child_press() {
    session(|io, events, poll| {
        request(io, poll, "multiactions.map 2052 224 1 1 1 1\n");
        request(io, poll, "macros.map 5 210 93 0 8 5 0 0\n");
        map_keys(io, poll, &[53980, Key::C as u16]);
        scan(events, 90, 2);
        scan(events, 92, 0);
        scan(events, 94, 0);
        keyboard_reports(io, poll, &[(0, C), (0, 0)]);
        scan(events, 100, 1);
        scan(events, 110, 1);
        keyboard_reports(io, poll, &[(2, 0), (2, A)]);
        request(io, poll, "macros.trigger 0\n");
        for now in 120..=140 {
            scan(events, now, 1);
        }
        keyboard_reports(io, poll, &[(0, A), (0, A | B), (0, A)]);
        scan(events, 141, 0);
        scan(events, 142, 0);
        keyboard_reports(io, poll, &[(0, 0)]);
    });
}

#[test]
fn parent_interval_resumes_after_the_child_wait_and_interval() {
    session(|io, events, poll| {
        request(
            io,
            poll,
            "macros.map 1 0 40 3 210 93 8 6 0 1 0 10 6 5 2 0 50 7 5 0 0\n",
        );
        request(io, poll, "macros.trigger 0\n");
        for (now, expected) in [
            (100, &[][..]),
            (140, &[]),
            (150, &[(0, B)]),
            (160, &[]),
            (219, &[]),
            (220, &[(0, 0)]),
            (230, &[]),
            (269, &[]),
            (270, &[(0, C), (0, 0)]),
            (350, &[]),
        ] {
            for _ in 0..10 {
                scan(events, now, 0);
            }
            keyboard_reports(io, poll, expected);
        }
    });
}

#[test]
fn reset_or_map_replacement_discards_both_child_and_caller() {
    for reset in [false, true] {
        session(|io, events, poll| {
            request(io, poll, "macros.map 3 210 93 8 6 0 6 5 2 0 100 8 4 0 0\n");
            request(io, poll, "macros.trigger 0\n");
            for now in 100..=110 {
                scan(events, now, 0);
            }
            keyboard_reports(io, poll, &[(0, B)]);
            if reset {
                io.event(Event::Reset);
                poll();
                address_and_configure(io, poll);
            } else {
                request(io, poll, "macros.map 8 6 0 0\n");
                scan(events, 111, 0);
                keyboard_reports(io, poll, &[(0, 0)]);
            }
            for now in 220..=250 {
                scan(events, now, 0);
            }
            keyboard_reports(io, poll, &[]);
        });
    }
}

#[test]
fn rust_player_returns_from_all_128_macro_ids_and_skips_a_cycle_at_capacity() {
    session(|io, events, poll| {
        let mut map = String::from("macros.map 3 210 93 8 6 0 ");
        for id in 2..=127 {
            map.push_str(&format!("3 210 {} 0 ", 92 + id));
        }
        map.push_str("3 210 92 8 5 0 0\n");
        request(io, poll, &map);
        request(io, poll, "macros.trigger 0\n");
        for now in 100..=500 {
            scan(events, now, 0);
        }
        keyboard_reports(io, poll, &[(0, B), (0, 0), (0, C), (0, 0)]);
    });
}
