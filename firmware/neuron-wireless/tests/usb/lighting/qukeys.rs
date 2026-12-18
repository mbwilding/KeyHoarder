use super::{Events, Io, Key, keyboard_reports, lens, map_keys, request, scan, session};

const A: u8 = 1 << Key::A as u8;
const B: u8 = 1 << Key::B as u8;
const FLAGGED_A_CTRL: u16 = 0xc095;
const COLLIDING_ROWS: &str = "superkeys.map 2052 2272 1 1 1 1 260 736 1 1 1 1\n";

fn readback(io: &Io, poll: &mut dyn FnMut(), keys: &[u16]) {
    let data = request(io, poll, "keymap.custom\n");
    let mut values = str::from_utf8(&data).unwrap().split_ascii_whitespace();
    for &key in keys {
        assert_eq!(values.next().unwrap().parse::<u16>().unwrap(), key);
    }
    assert!(values.eq(std::iter::repeat_n("0", 800 - keys.len())));
}

fn tap(events: &Events, now: u32, bit: u8) {
    scan(events, now, bit);
    scan(events, now + 1, 0);
    scan(events, now + 2, 0);
    scan(events, now + 3, 0);
}

#[test]
fn numeric_and_converted_qukeys_follow_the_first_matching_row_across_saves() {
    for map_first in [true, false] {
        session(|io, events, poll| {
            let keys = [FLAGGED_A_CTRL, 53981, 53980, 0xc015];
            if map_first {
                map_keys(io, poll, &keys);
                readback(io, poll, &keys);
                tap(events, 100, 1);
                keyboard_reports(io, poll, &[(0, A), (0, 0)]);
            }
            request(io, poll, COLLIDING_ROWS);
            if !map_first {
                map_keys(io, poll, &keys);
            }
            readback(io, poll, &[53980, 53980, 53980, 0xc015]);
            for (now, bit) in [(200, 1), (300, 2), (400, 4)] {
                tap(events, now, bit);
                keyboard_reports(io, poll, &[(2, 0), (2, A), (2, 0), (0, 0)]);
            }
            scan(events, 500, 2);
            scan(events, 751, 2);
            keyboard_reports(io, poll, &[(3, 0)]);
            scan(events, 752, 0);
            scan(events, 753, 0);
            keyboard_reports(io, poll, &[(0, 0)]);

            request(io, poll, "superkeys.map 5 225\n");
            assert!(
                request(io, poll, "superkeys.map\n").starts_with(b"5 225 1 1 1 1 260 736 1 1 1 1 ")
            );
            readback(io, poll, &[53980, 53980, 53980, 0xc015]);
            for (now, bit) in [(900, 1), (1000, 2), (1100, 4)] {
                tap(events, now, bit);
                keyboard_reports(io, poll, &[(0, B), (0, 0)]);
            }
            request(io, poll, &format!("keymap.custom {FLAGGED_A_CTRL}\n"));
            readback(io, poll, &[53981, 53980, 53980, 0xc015]);
            tap(events, 1200, 1);
            keyboard_reports(io, poll, &[(1, 0), (1, A), (1, 0), (0, 0)]);
            scan(events, 1300, 1);
            scan(events, 1551, 1);
            keyboard_reports(io, poll, &[(5, 0)]);
            scan(events, 1552, 0);
            scan(events, 1553, 0);
            keyboard_reports(io, poll, &[(0, 0)]);
        });
    }
}

#[test]
fn a_short_keymap_edit_preserves_aliases_to_the_last_position_for_replacement() {
    session(|io, events, poll| {
        request(io, poll, COLLIDING_ROWS);
        map_keys(io, poll, &[FLAGGED_A_CTRL; 800]);
        request(io, poll, "keymap.custom 4\n");
        request(io, poll, "superkeys.map 5 225\n");
        let mut expected = [53980; 800];
        expected[0] = Key::A as u16;
        readback(io, poll, &expected);
        request(io, poll, "layer.activate 9\n");
        lens(io, 2, 9);
        tap(events, 100, 1);
        keyboard_reports(io, poll, &[(0, B), (0, 0)]);
    });
}

#[test]
fn updating_flags_alone_changes_a_pending_tap_without_changing_the_numeric_code() {
    session(|io, events, poll| {
        request(io, poll, COLLIDING_ROWS);
        map_keys(io, poll, &[FLAGGED_A_CTRL, 53981]);
        scan(events, 100, 1);
        request(io, poll, "superkeys.map 4100\n");
        readback(io, poll, &[53980, 53980]);
        scan(events, 101, 0);
        scan(events, 102, 0);
        scan(events, 103, 0);
        keyboard_reports(io, poll, &[(8, 0), (8, A), (8, 0), (0, 0)]);
        tap(events, 200, 2);
        keyboard_reports(io, poll, &[(8, 0), (8, A), (8, 0), (0, 0)]);
    });
}

#[test]
fn pending_numeric_qukey_picks_up_right_shift_and_ctrl_at_the_original_deadline() {
    session(|io, events, poll| {
        map_keys(io, poll, &[0xc515]);
        scan(events, 1, 1);
        scan(events, 200, 1);
        request(io, poll, "superkeys.map 4 481 1 1 1 1\n");
        readback(io, poll, &[53980]);
        scan(events, 251, 1);
        keyboard_reports(io, poll, &[]);
        scan(events, 252, 1);
        keyboard_reports(io, poll, &[(0x21, 0)]);
        scan(events, 253, 0);
        scan(events, 254, 0);
        keyboard_reports(io, poll, &[(0, 0)]);
    });
}

#[test]
fn numeric_layer_qukey_restores_tap_flags_for_shift_but_never_aliases_a_lock() {
    session(|io, events, poll| {
        request(
            io,
            poll,
            "superkeys.map 260 17493 1 1 1 1 260 17451 1 1 1 1\n",
        );
        map_keys(io, poll, &[0xc996, 53980, 53981]);
        readback(io, poll, &[53981, 53980, 53981]);
        tap(events, 100, 1);
        keyboard_reports(io, poll, &[(1, 0), (1, A), (1, 0), (0, 0)]);
        scan(events, 200, 1);
        scan(events, 451, 1);
        poll();
        lens(io, 2, 1);
        scan(events, 452, 0);
        scan(events, 453, 0);
        poll();
        lens(io, 2, 0);
        keyboard_reports(io, poll, &[]);
    });
}

#[test]
fn shrinking_the_conversion_table_leaves_the_old_tail_visible_until_overwritten() {
    session(|io, events, poll| {
        request(io, poll, "superkeys.map 5 225 1 1 1 1 2052 224 1 1 1 1\n");
        request(io, poll, "superkeys.map 5 225 1 1 1 1 6 7 4 5 8 1\n");
        map_keys(io, poll, &[FLAGGED_A_CTRL]);
        readback(io, poll, &[53981]);
        tap(events, 100, 1);
        keyboard_reports(io, poll, &[(2, 0), (2, A), (2, 0), (0, 0)]);
        request(io, poll, "superkeys.map 5 225 1 1 1 1 5 224 1 1 1 1\n");
        readback(io, poll, &[53981]);
        tap(events, 200, 1);
        keyboard_reports(io, poll, &[(0, B), (0, 0)]);
        map_keys(io, poll, &[FLAGGED_A_CTRL]);
        readback(io, poll, &[FLAGGED_A_CTRL]);
        tap(events, 300, 1);
        keyboard_reports(io, poll, &[(0, A), (0, 0)]);
    });
}

#[test]
fn paired_timeout_bytes_survive_a_cold_boot_and_set_the_ctrl_deadline() {
    use super::super::{persistence, session_with};

    for value in ["1 2", "513"] {
        let (mut writer, pages) = persistence::start();
        session_with(Some(&mut writer.focus), |io, _, poll| {
            map_keys(io, poll, &[0xc015]);
            request(io, poll, &format!("qukeys.holdTimeout {value}\n"));
            for bad in ["256 0", "0 256", "1 2 3", "65536"] {
                request(io, poll, &format!("qukeys.holdTimeout {bad}\n"));
                assert_eq!(request(io, poll, "qukeys.holdTimeout\n"), b"513 ");
            }
        });
        let mut boot = persistence::reboot(writer, pages);
        session_with(Some(&mut boot), |io, events, poll| {
            assert_eq!(request(io, poll, "qukeys.holdTimeout\n"), b"513 ");
            scan(events, 1, 1);
            scan(events, 514, 1);
            keyboard_reports(io, poll, &[]);
            scan(events, 515, 1);
            keyboard_reports(io, poll, &[(1, 0)]);
            scan(events, 516, 0);
            scan(events, 517, 0);
            keyboard_reports(io, poll, &[(0, 0)]);
        });
    }
}
