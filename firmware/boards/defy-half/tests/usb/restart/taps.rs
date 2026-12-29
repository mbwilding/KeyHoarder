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

#[test]
fn a_new_press_after_lost_releases_is_not_a_continuous_hold() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for shift in [false, true] {
                for loss in 0..=3 {
                    for at in [240, 244, 247, 252] {
                        for visible in [false, true] {
                            check_repeated(
                                delay,
                                fragment,
                                active,
                                shift,
                                loss,
                                Some((at, visible)),
                            );
                        }
                    }
                    check_repeated(delay, fragment, active, shift, loss, None);
                }
            }
        }
    }
}

fn check_repeated(
    delay: u32,
    fragment: usize,
    active: usize,
    shift: bool,
    loss: usize,
    reset: Option<(u32, bool)>,
) {
    session(
        delay,
        fragment,
        |_| {},
        |io, rig, poll| {
            let mut reports = Vec::new();
            let mut dropped = 0;
            for now in START_MS..390 {
                let mut rows = [[0; 5]; 2];
                if shift && (170..350).contains(&now) {
                    rows[1 - active] = SHIFT[1 - active];
                }
                if (200..220).contains(&now)
                    || (240..270).contains(&now)
                    || (300..320).contains(&now)
                {
                    rows[active] = DOWN[active];
                }
                if let Some((at, visible)) = reset
                    && now == at
                {
                    restart(rig, active, now, visible);
                }
                if now == 220 || now == 270 {
                    dropped = 0;
                }
                let drop_release = dropped < loss && matches!(now, 220..240 | 270..304);
                if drop_release {
                    rig.hands[active].bus().drop_keys = Some([0; 5]);
                }
                rig.tick(now, 0, rows);
                if drop_release && rig.hands[active].bus().drop_keys.is_none() {
                    dropped += 1;
                }
                if now == 239 {
                    assert_eq!(dropped, loss);
                } else if now == 303 {
                    let replaced = delay == 350 && reset == Some((252, true));
                    assert_eq!(dropped, if replaced { loss.min(2) } else { loss });
                    rig.hands[active].bus().drop_keys = None;
                }
                poll();
                keyboard_reports(io, now, &mut reports);
            }
            rig.connected(0);
            let (m, k) = if active == 0 { (1, 0) } else { (0, 8) };
            let mods = if !shift {
                0
            } else if active == 0 {
                32
            } else {
                2
            };
            let down = (m | mods, k);
            let up = (mods, 0);
            let taps = if shift {
                assert_eq!(reports.first(), Some(&(174, mods, 0)));
                assert_eq!(reports.last().map(|&(_, m, k)| (m, k)), Some((0, 0)));
                &reports[1..reports.len() - 1]
            } else {
                &reports[..]
            };
            let states: Vec<_> = taps.iter().map(|&(_, m, k)| (m, k)).collect();
            assert_eq!(
                states,
                [down, up, down, up, down, up],
                "{active} {delay} {reset:?} {loss} {reports:?}"
            );
            assert_eq!(taps[0].0, 204);
            assert!((244..=265).contains(&taps[2].0));
            assert_eq!(taps[4].0, 304);
            assert!((324..=326).contains(&taps[5].0));
            assert_eq!(rig.connections[active], 1 + usize::from(reset.is_some()));
            assert_eq!(rig.connections[1 - active], 1);
            if reset.is_none() {
                assert_eq!(taps[2].0, 244);
                assert_eq!(taps[5].0, 324);
                if loss == 2 {
                    assert_eq!((taps[1].0, taps[3].0), (233, 283));
                }
                if loss == 3 {
                    assert_eq!(taps[1].0, taps[2].0);
                    assert_eq!(taps[3].0, taps[4].0);
                }
                assert_eq!(rig.hands[active].bus().key_writes.len(), 13);
            }
        },
    )
}

#[test]
fn a_second_hold_survives_a_restart_without_an_extra_press() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for visible in [false, true] {
                session(
                    delay,
                    fragment,
                    |_| {},
                    |io, rig, poll| {
                        let mut reports = Vec::new();
                        for now in START_MS..400 {
                            let mut rows = [[0; 5]; 2];
                            if (200..220).contains(&now)
                                || (240..320).contains(&now)
                                || (350..360).contains(&now)
                            {
                                rows[active] = DOWN[active];
                            }
                            if now == 260 {
                                restart(rig, active, now, visible);
                            }
                            rig.tick(now, 0, rows);
                            poll();
                            keyboard_reports(io, now, &mut reports);
                        }
                        rig.connected(0);
                        let (m, k) = if active == 0 { (1, 0) } else { (0, 8) };
                        let released = if visible { 261 } else { 324 };
                        assert_eq!(
                            reports,
                            [
                                (204, m, k),
                                (224, 0, 0),
                                (244, m, k),
                                (released, 0, 0),
                                (354, m, k),
                                (364, 0, 0)
                            ]
                        );
                        let sent = rig.hands[active]
                            .bus()
                            .key_writes
                            .iter()
                            .filter(|&&r| r == DOWN[active])
                            .count();
                        assert_eq!(sent, 3);
                    },
                )
            }
        }
    }
}

#[test]
fn recovering_a_partial_release_leaves_the_shift_on_the_same_half_down() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            session(
                delay,
                fragment,
                |_| {},
                |io, rig, poll| {
                    let mut reports = Vec::new();
                    for now in START_MS..360 {
                        let mut rows = [[0; 5]; 2];
                        if (180..320).contains(&now) {
                            rows[active] = SHIFT[active];
                        }
                        if (200..220).contains(&now) || (240..280).contains(&now) {
                            for (row, bits) in rows[active].iter_mut().zip(DOWN[active]) {
                                *row |= bits;
                            }
                        }
                        if matches!(now, 225 | 230 | 240) {
                            assert!(rig.hands[active].bus().drop_keys.is_none());
                        }
                        if matches!(now, 220 | 225 | 230) {
                            rig.hands[active].bus().drop_keys = Some(SHIFT[active]);
                        }
                        if now == 244 {
                            restart(rig, active, now, false);
                        }
                        rig.tick(now, 0, rows);
                        poll();
                        keyboard_reports(io, now, &mut reports);
                    }
                    rig.connected(0);
                    let (m, k, shift) = if active == 0 { (1, 0, 2) } else { (0, 8, 32) };
                    let both = (m | shift, k);
                    let held = (shift, 0);
                    let states: Vec<_> = reports.iter().map(|&(_, m, k)| (m, k)).collect();
                    assert_eq!(
                        states,
                        [held, both, held, both, held, (0, 0)],
                        "{active} {delay} {reports:?}"
                    );
                },
            )
        }
    }
}
