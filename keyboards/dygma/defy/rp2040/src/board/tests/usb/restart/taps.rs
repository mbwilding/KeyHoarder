use super::*;

#[test]
fn short_taps_survive_a_restart_during_a_press_or_release() {
    use bus::Fault::{ForwardAndRestart, Restart};
    use bus::Phase::{Confirm, Grant, Read};
    for fault in [
        Restart(Grant),
        Restart(Confirm),
        ForwardAndRestart(Confirm),
        Restart(Read),
        ForwardAndRestart(Read),
    ] {
        for (delay, fragment) in REPLIES {
            for active in 0..2 {
                for visible in [false, true] {
                    for at in [200, 206] {
                        for gap in [5, 7, 12, 30, 80] {
                            check_short_taps(delay, fragment, active, fault, visible, at, gap);
                        }
                    }
                }
            }
        }
    }
}

fn check_short_taps(
    delay: u32,
    fragment: usize,
    active: usize,
    fault: bus::Fault,
    visible: bool,
    at: u32,
    gap: u32,
) {
    let again = 206 + gap;
    session(
        delay,
        fragment,
        |_| {},
        |io, rig, poll| {
            let mut reports = Vec::new();
            for now in START_MS..330 {
                let mut rows = [[0; 5]; 2];
                if (200..206).contains(&now) || (again..again + 6).contains(&now) {
                    rows[active] = DOWN[active];
                }
                if now == at {
                    rig.hands[active].bus().fault = Some(fault);
                }
                if visible && now == at + 5 {
                    rig.pair.pipe(SIDES[active]).set_online(false);
                }
                rig.tick(now, 0, rows);
                poll();
                keyboard_reports(io, now, &mut reports);
            }
            assert_eq!(rig.hands[active].bus().fault, None);
            rig.connected(0);
            let (m, k) = if active == 0 { (1, 0) } else { (0, 8) };
            let [
                (press, m1, k1),
                (release, 0, 0),
                (next, m2, k2),
                (last, 0, 0),
            ] = reports[..]
            else {
                panic!("{fault:?} {at} {delay} {active} {visible} {gap} {reports:?}");
            };
            assert_eq!((m1, k1, m2, k2), (m, k, m, k));
            assert!(
                press < release && release < next && next < last,
                "{reports:?}"
            );
            assert!(
                (204..=225).contains(&press) && (again + 4..=again + 25).contains(&next),
                "{reports:?}"
            );
            assert!(release <= 231 && last <= again + 31, "{reports:?}");
            if at == 200 && matches!(fault, bus::Fault::ForwardAndRestart(_)) {
                assert_eq!(press, 204);
                let sent = rig.hands[active]
                    .bus()
                    .key_writes
                    .iter()
                    .filter(|&&r| r == DOWN[active])
                    .count();
                assert_eq!(sent, 1, "{reports:?}");
            }
        },
    )
}

#[test]
fn an_expired_rejoin_discards_the_old_tap_and_accepts_the_next_one() {
    for active in 0..2 {
        for lost in [1, 2] {
            session(
                350,
                5,
                |_| {},
                |io, rig, poll| {
                    let mut reports = Vec::new();
                    for now in START_MS..460 {
                        if now == 200 {
                            let bus = rig.hands[active].bus();
                            bus.fault = Some(bus::Fault::Restart(bus::Phase::Confirm));
                            bus.drop_probes = lost;
                        }
                        let mut rows = [[0; 5]; 2];
                        if (200..206).contains(&now) || (400..406).contains(&now) {
                            rows[active] = DOWN[active];
                        }
                        rig.tick(now, 0, rows);
                        poll();
                        keyboard_reports(io, now, &mut reports);
                    }
                    rig.connected(0);
                    assert_eq!(rig.hands[active].bus().probes, lost + 1);
                    let (m, k) = if active == 0 { (1, 0) } else { (0, 8) };
                    assert!(
                        matches!(reports[..], [(404..=425,a,b), (410..=431,0,0)] if (a,b)==(m,k)),
                        "{reports:?}"
                    );
                },
            );
        }
    }
}

#[test]
fn a_local_ack_before_restart_cannot_hide_a_dropped_press() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for visible in [false, true] {
                for dropped in [false, true] {
                    session(
                        delay,
                        fragment,
                        |_| {},
                        |io, rig, poll| {
                            let mut reports = Vec::new();
                            for now in START_MS..300 {
                                let mut rows = [[0; 5]; 2];
                                if (200..206).contains(&now) || (212..218).contains(&now) {
                                    rows[active] = DOWN[active];
                                }
                                if now == 200 && dropped {
                                    rig.hands[active].bus().drop_keys = Some(DOWN[active]);
                                }
                                if now == 206 {
                                    let bus = rig.hands[active].bus();
                                    assert_eq!(bus.drop_keys, None);
                                    assert_eq!(bus.key_ack, KeyAck::Normal);
                                    restart(rig, active, now, visible);
                                }
                                rig.tick(now, 0, rows);
                                poll();
                                keyboard_reports(io, now, &mut reports);
                            }
                            rig.connected(0);
                            let down = if active == 0 { (1, 0) } else { (0, 8) };
                            let states =
                                reports.iter().map(|&(_, m, k)| (m, k)).collect::<Vec<_>>();
                            assert_eq!(
                                states,
                                [down, (0, 0), down, (0, 0)],
                                "{active} {delay} {dropped} {visible} {reports:?}"
                            );
                            let sent = rig.hands[active]
                                .bus()
                                .key_writes
                                .iter()
                                .filter(|&&r| r == DOWN[active])
                                .count();
                            assert_eq!(sent, 2 + usize::from(dropped));
                        },
                    );
                }
            }
        }
    }
}

#[test]
fn a_held_modifier_is_distinct_from_the_interrupted_key() {
    use bus::{
        Fault::{ForwardAndRestart, Restart},
        Phase::Confirm,
    };
    for active in 0..2 {
        for (delay, fragment) in REPLIES {
            for visible in [false, true] {
                for fault in [Restart(Confirm), ForwardAndRestart(Confirm)] {
                    session(
                        delay,
                        fragment,
                        |_| {},
                        |io, rig, poll| {
                            let mut reports = Vec::new();
                            for now in START_MS..330 {
                                let mut rows = [[0; 5]; 2];
                                if (170..270).contains(&now) {
                                    rows[active] = SHIFT[active];
                                }
                                if (200..206).contains(&now) || (212..218).contains(&now) {
                                    for (row, down) in rows[active].iter_mut().zip(DOWN[active]) {
                                        *row |= down;
                                    }
                                }
                                if now == 200 {
                                    rig.hands[active].bus().fault = Some(fault);
                                }
                                if visible && now == 205 {
                                    rig.pair.pipe(SIDES[active]).set_online(false);
                                }
                                rig.tick(now, 0, rows);
                                poll();
                                keyboard_reports(io, now, &mut reports);
                            }
                            rig.connected(0);
                            let (m, k, shift) = if active == 0 { (1, 0, 2) } else { (0, 8, 32) };
                            let states =
                                reports.iter().map(|&(_, m, k)| (m, k)).collect::<Vec<_>>();
                            let held = (shift, 0);
                            let both = (m | shift, k);
                            let up = (0, 0);
                            let press = (m, k);
                            let expected: &[_] = match (visible, fault, active) {
                                (false, _, _) => &[held, both, held, both, held, up],
                                (true, ForwardAndRestart(_), 1) => {
                                    &[held, both, held, up, press, up]
                                }
                                (true, ForwardAndRestart(_), _) => &[held, both, up, press, up],
                                (true, _, _) => &[held, up, press, up, press, up],
                            };
                            assert_eq!(
                                states, expected,
                                "{active} {fault:?} {visible} {delay} {reports:?}"
                            );
                        },
                    );
                }
            }
        }
    }
}
