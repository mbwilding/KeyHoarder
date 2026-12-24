use super::*;

#[test]
fn probe_and_return() {
    for (delay, fragment) in REPLIES {
        for mask in 1..=3 {
            session(delay, fragment, sleep::idle, |io, rig, poll| {
                for hand in &mut rig.hands {
                    hand.detector = Some(idle::Detector::default());
                }
                let mut reports = Vec::new();
                for now in START_MS..3300 {
                    let mut rows = [[0; 5]; 2];
                    for start in [240, 2650, 3100] {
                        if (start..start + 80).contains(&now) {
                            rows[0] = DOWN[0];
                        }
                        if (start + 30..start + 55).contains(&now) {
                            rows[1] = DOWN[1];
                        }
                    }
                    let wired = if (2400..2800).contains(&now) { mask } else { 0 };
                    rig.tick(now, wired, rows);
                    poll();
                    keyboard_reports(io, now, &mut reports);
                    if matches!(now, 2399 | 2649 | 3099 | 3299) {
                        for (i, hand) in rig.hands.iter().enumerate() {
                            assert_eq!(
                                hand.driver.half.parked,
                                wired & (1 << i) != 0,
                                "at {now}, {mask} {delay} {i}"
                            );
                        }
                        rig.connected(wired);
                    }
                }
                check(&reports, mask, delay, &[], 240, false);
            });
        }
    }
}

pub(super) fn check(
    reports: &[(u32, u8, u8)],
    mask: u8,
    delay: u32,
    extra: &[(u32, u8, u8)],
    first: u32,
    loss: bool,
) {
    let shortcut = |start| {
        [
            (start, 1, 0),
            (start + 30, 1, 8),
            (start + 55, 1, 0),
            (start + 80, 0, 0),
        ]
    };
    let expected = [
        shortcut(first).as_slice(),
        &shortcut(2650),
        extra,
        &shortcut(3100),
    ]
    .concat();
    assert_eq!(reports.len(), expected.len(), "{delay} {mask} {reports:?}");
    for (&(at, m, k), (start, mods, key)) in reports.iter().zip(expected) {
        assert_eq!((m, k), (mods, key), "{mask} {delay} {reports:?}");
        let limit = if loss && matches!(start, 2805 | 2830) {
            25
        } else {
            19
        };
        assert!(
            (start..=start + limit).contains(&at),
            "{mask} {delay} {reports:?}"
        );
    }
}

#[test]
fn noise_cannot_steal_a_half_from_rf() {
    for (delay, fragment) in REPLIES {
        session(delay, fragment, sleep::idle, |io, rig, poll| {
            for hand in &mut rig.hands {
                hand.detector = Some(idle::Detector::default());
                hand.bus().headers = vec![
                    [2, 0],
                    [2, 0x82],
                    [2, 0xff],
                    [2, 0x85],
                    [1, 0x80],
                    [2, 0x80],
                    [2, 0x84],
                    [2, 0x83],
                    [255, 255],
                    [0, 0],
                ];
            }
            let mut reports = Vec::new();
            for now in START_MS..1500 {
                if now == 500 {
                    restart::restart(rig, 0, now, true);
                }
                let mut rows = [[0; 5]; 2];
                if (850..930).contains(&now) {
                    rows[0] = DOWN[0];
                }
                if (880..905).contains(&now) {
                    rows[1] = DOWN[1];
                }
                rig.tick(now, 0, rows);
                poll();
                keyboard_reports(io, now, &mut reports);
                assert!(rig.hands.iter().all(|h| !h.driver.half.parked));
            }
            rig.connected(0);
            for hand in &mut rig.hands {
                assert!(hand.bus().headers.is_empty());
                assert!(hand.bus().attempts <= 21);
            }
            assert_eq!(
                reports,
                [(854, 1, 0), (884, 1, 8), (909, 1, 0), (934, 0, 0)]
            );
        });
    }
}

#[test]
fn holding_a_shortcut_across_automatic_handover() {
    for (delay, fragment) in REPLIES {
        for mask in 1..=3 {
            let cuts = (1..10).flat_map(|n| [[n, 0], [0, n], [n, n]]);
            for cuts in [[0, 0]].into_iter().chain(cuts) {
                session(delay, fragment, sleep::idle, |io, rig, poll| {
                    for hand in &mut rig.hands {
                        hand.detector = Some(idle::Detector::default());
                    }
                    let mut reports = Vec::new();
                    for now in START_MS..1250 {
                        for (i, cut) in cuts.into_iter().enumerate() {
                            if now == [200, 230][i] && cut != 0 {
                                rig.hands[i].bus().key_ack = bus::KeyAck::Truncate(cut);
                            }
                        }
                        let mut rows = [[0; 5]; 2];
                        for start in [200, 700, 1100] {
                            if (start..start + 130).contains(&now) {
                                rows[0] = DOWN[0];
                            }
                            if (start + 30..start + 100).contains(&now) {
                                rows[1] = DOWN[1];
                            }
                        }
                        rig.tick(now, if (250..750).contains(&now) { mask } else { 0 }, rows);
                        poll();
                        keyboard_reports(io, now, &mut reports);
                    }
                    rig.connected(0);
                    for hand in &mut rig.hands {
                        assert_eq!(hand.bus().key_ack, bus::KeyAck::Normal);
                    }
                    assert_eq!(
                        reports.iter().map(|&(_, m, k)| (m, k)).collect::<Vec<_>>(),
                        [(1, 0), (1, 8), (1, 0), (0, 0)].repeat(3),
                        "{delay} {mask} {cuts:?} {reports:?}"
                    );
                });
            }
        }
    }
}

#[test]
fn taps_during_reconnect() {
    for (delay, fragment) in REPLIES {
        for i in 0..2 {
            for duration in [6, 30] {
                for offset in [0, 3, 6, 10, 20, 35, 45, 50] {
                    session(delay, fragment, sleep::idle, |io, rig, poll| {
                        rig.hands[i].detector = Some(idle::Detector::default());
                        let mut reports = Vec::new();
                        for now in START_MS..970 {
                            let mut rows = [[0; 5]; 2];
                            if (700 + offset..700 + offset + duration).contains(&now) {
                                rows[i] = DOWN[i];
                            }
                            rig.tick(
                                now,
                                if (240..700).contains(&now) { 1 << i } else { 0 },
                                rows,
                            );
                            poll();
                            keyboard_reports(io, now, &mut reports);
                            if now == 699 {
                                rig.connected(1 << i);
                            }
                        }
                        rig.connected(0);
                        let start = 700 + offset;
                        let expected = if i == 0 { (1, 0) } else { (0, 8) };
                        let &[(press, m, k), (release, 0, 0)] = reports.as_slice() else {
                            panic!("{delay} {i} {offset} {duration} {reports:?}");
                        };
                        assert_eq!((m, k), expected);
                        assert!((start..=start + 20).contains(&press));
                        let end = start + duration;
                        assert!((end..=end + 20).contains(&release));
                    });
                }
            }
        }
    }
}
