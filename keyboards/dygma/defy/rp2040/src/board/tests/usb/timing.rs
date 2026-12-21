use super::*;

#[test]
fn only_a_bouncing_contact_waits_the_full_window() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for mask in [0, 3] {
                session(
                    delay,
                    fragment,
                    |_| {},
                    |io, rig, poll| {
                        let mut reports = Vec::new();
                        for now in START_MS..390 {
                            let mut rows = [[0; 5]; 2];
                            if matches!(now, 160 | 200 | 203..=239 | 241 | 300..310 | 316..326) {
                                rows[active] = DOWN[active];
                            }
                            rig.tick(now, mask, rows);
                            poll();
                            keyboard_reports(io, now, &mut reports);
                        }
                        let (m, k) = if active == 0 { (1, 0) } else { (0, 8) };
                        let transit = u32::from(mask == 0);
                        assert_eq!(
                            reports,
                            [
                                (208 + transit, m, k),
                                (247 + transit, 0, 0),
                                (304, m, k),
                                (314, 0, 0),
                                (320, m, k),
                                (330, 0, 0)
                            ],
                            "{mask} {active} {delay}"
                        );
                    },
                );
            }
        }
    }
}

#[test]
fn rolling_from_a_modifier_to_p_does_not_type_a_shortcut() {
    for (delay, fragment) in REPLIES {
        for mask in [0, 3, 1, 2] {
            for same_half in [false, true] {
                session(
                    delay,
                    fragment,
                    |_| {},
                    |io, rig, poll| {
                        let mut reports = Vec::new();
                        for now in START_MS..410 {
                            let mut rows = [[0; 5]; 2];
                            if (200..240).contains(&now) || (300..321).contains(&now) {
                                if same_half {
                                    rows[1][2] = 1;
                                } else {
                                    rows[0] = DOWN[0];
                                }
                            }
                            if (241..270).contains(&now) || (320..340).contains(&now) {
                                rows[1][1] = DOWN[1][1];
                            }
                            rig.tick(now, mask, rows);
                            poll();
                            keyboard_reports(io, now, &mut reports);
                        }
                        let modifier = if same_half { 32 } else { 1 };
                        let states: Vec<_> = reports.iter().map(|&(_, m, k)| (m, k)).collect();
                        assert_eq!(
                            states,
                            [
                                (modifier, 0),
                                (0, 0),
                                (0, 8),
                                (0, 0),
                                (modifier, 0),
                                (modifier, 8),
                                (0, 8),
                                (0, 0)
                            ],
                            "mask {mask} same {same_half} delay {delay} {reports:?}"
                        );
                    },
                );
            }
        }
    }
}
