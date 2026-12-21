use super::*;
use bus::KeyAck;

#[derive(Debug, Clone, Copy)]
enum Loss {
    Release,
    Reply,
    RefreshReply,
}

const SHIFT: [[u8; 5]; 2] = [[0, 0, 0, 0, 128], [0, 0, 1, 0, 0]];

#[test]
fn newer_input_replaces_the_refresh_without_delaying_a_key() {
    for active in 0..2 {
        for gap in [1, 20] {
            session(
                350,
                5,
                |_| {},
                |io, rig, poll| {
                    let mut reports = Vec::new();
                    for now in START_MS..2400 {
                        let mut rows = [[0; 5]; 2];
                        if (200..2200).contains(&now) {
                            let t = (now - 200) % 200;
                            if t < 40 {
                                rows[active] = DOWN[active];
                            } else if (40 + gap..80 + gap).contains(&t) {
                                rows[active] = SHIFT[active];
                            }
                        }
                        rig.tick(now, 0, rows);
                        poll();
                        keyboard_reports(io, now, &mut reports);
                    }
                    let (m, k, shift) = if active == 0 { (1, 0, 2) } else { (0, 8, 32) };
                    assert_eq!(reports.len(), 40);
                    for (i, &pair) in reports.as_chunks::<4>().0.iter().enumerate() {
                        let t = 206 + 200 * i as u32;
                        assert_eq!(
                            pair,
                            [
                                (t, m, k),
                                (t + 40, 0, 0),
                                (t + 40 + gap, shift, 0),
                                (t + 80 + gap, 0, 0)
                            ]
                        );
                    }
                    let bus = rig.hands[active].bus();
                    assert_eq!(bus.syncs, 0);
                    let refreshes = if gap == 1 { 10 } else { 20 };
                    assert_eq!(bus.key_writes.len(), 1 + reports.len() + refreshes);
                    assert_eq!(rig.hands[1 - active].bus().key_writes, [[0; 5]]);
                },
            );
        }
    }
}

#[test]
fn a_single_loss_cannot_leave_a_shortcut_held_or_swallow_the_next_tap() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for gap in [6, 20, 200] {
                for loss in [Loss::Release, Loss::Reply, Loss::RefreshReply] {
                    check_shortcut(delay, fragment, active, 260 + gap, loss);
                }
            }
        }
    }
}

fn check_shortcut(delay: u32, fragment: usize, active: usize, again: u32, loss: Loss) {
    session(
        delay,
        fragment,
        |_| {},
        |io, rig, poll| {
            let mut reports = Vec::new();
            for now in START_MS..again + 130 {
                let mut rows = [[0; 5]; 2];
                if (190..again + 60).contains(&now) {
                    rows[1 - active] = DOWN[1 - active];
                }
                if (220..260).contains(&now) || (again..again + 30).contains(&now) {
                    rows[active] = DOWN[active];
                }
                let bus = rig.hands[active].bus();
                match (now, loss) {
                    (260, Loss::Release) => bus.drop_keys = Some([0; 5]),
                    (260, Loss::Reply) | (267, Loss::RefreshReply) => {
                        bus.key_ack = KeyAck::DropNext
                    }
                    _ => (),
                }
                rig.tick(now, 0, rows);
                poll();
                keyboard_reports(io, now, &mut reports);
            }
            rig.connected(0);
            let bus = rig.hands[active].bus();
            assert!(bus.drop_keys.is_none());
            assert_eq!(bus.key_ack, KeyAck::Normal);
            let held = if active == 0 { (0, 8) } else { (1, 0) };
            let states: Vec<_> = reports.iter().map(|&(_, m, k)| (m, k)).collect();
            assert_eq!(
                states,
                [held, (1, 8), held, (1, 8), held, (0, 0)],
                "{active} {again} {delay} {loss:?} {reports:?} {:?}",
                bus.key_writes
            );
            assert!((266..272).contains(&reports[2].0));
            assert!(
                (again + 6..=again + 8).contains(&reports[3].0),
                "{loss:?} {reports:?}"
            );
            assert_eq!(reports[4].0, again + 36);
            assert_eq!(reports[5].0, again + 66);
            if matches!(loss, Loss::Release) {
                let down = DOWN[active];
                let up = [0; 5];
                assert_eq!(bus.key_writes, [up, down, up, up, down, up, up]);
                assert_eq!(bus.syncs, 0);
            }
        },
    );
}

#[test]
fn a_lost_partial_release_keeps_only_the_other_key_down() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            session(
                delay,
                fragment,
                |_| {},
                |io, rig, poll| {
                    let mut reports = Vec::new();
                    for now in START_MS..420 {
                        let mut rows = [[0; 5]; 2];
                        if (190..360).contains(&now) {
                            rows[active] = DOWN[active];
                        }
                        if (220..260).contains(&now) {
                            for (bits, shift) in rows[active].iter_mut().zip(SHIFT[active]) {
                                *bits |= shift;
                            }
                        }
                        if now == 260 {
                            rig.hands[active].bus().drop_keys = Some(DOWN[active]);
                        }
                        rig.tick(now, 0, rows);
                        poll();
                        keyboard_reports(io, now, &mut reports);
                    }
                    let bus = rig.hands[active].bus();
                    assert!(bus.drop_keys.is_none());
                    assert_eq!(bus.key_writes.len(), 7);
                    let (m, k, shift) = if active == 0 { (1, 0, 2) } else { (0, 8, 32) };
                    assert_eq!(
                        reports,
                        [(196, m, k), (226, m | shift, k), (269, m, k), (366, 0, 0)]
                    );
                },
            );
        }
    }
}
