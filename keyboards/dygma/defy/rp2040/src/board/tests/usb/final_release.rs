use super::*;

#[test]
fn the_final_release_recovers_without_more_typing() {
    for (speed, (delay, fragment)) in REPLIES.into_iter().enumerate() {
        for active in 0..2 {
            for lost in [Some(0), Some(1), Some(2), Some(3), None] {
                session(
                    delay,
                    fragment,
                    |_| {},
                    |io, rig, poll| {
                        last_tap(io, rig, poll, active, speed, lost);
                    },
                );
            }
        }
    }
}

fn last_tap(
    io: &Io,
    rig: &mut Rig<'_>,
    poll: &mut dyn FnMut(),
    active: usize,
    speed: usize,
    lost: Option<usize>,
) {
    let mut reports = Vec::new();
    let mut dropped = 0;
    let mut rows = [[0; 5]; 2];
    for now in START_MS..240 {
        if now == 200 {
            rows[active] = DOWN[active];
        }
        rig.tick(now, 0, rows);
        poll();
        keyboard_reports(io, now, &mut reports);
    }
    let (m, k) = if active == 0 { (1, 0) } else { (0, 8) };
    assert_eq!(reports, [(204, m, k)]);
    let wakes = |hand: &Hand<'_>| hand.driver.matrix.0.regs.irq.wakes.len();
    let start = wakes(&rig.hands[active]);
    let bus = rig.hands[active].bus();
    let (bytes, rx, transfers) = (bus.key_bytes, bus.rx_bytes, bus.transfers);
    if lost.is_some() {
        rows[active] = [0; 5];
    }
    for now in 240..350 {
        let drop = dropped < lost.unwrap_or(0);
        if drop {
            rig.hands[active].bus().drop_keys = Some([0; 5]);
        }
        rig.tick(now, 0, rows);
        if drop && rig.hands[active].bus().drop_keys.is_none() {
            dropped += 1;
        }
        poll();
        keyboard_reports(io, now, &mut reports);
    }
    let release_wakes = wakes(&rig.hands[active]) - start;
    let bus = rig.hands[active].bus();
    assert_eq!(bus.rx_bytes, rx);
    if let Some(lost) = lost {
        assert_eq!(dropped, lost);
        assert_eq!(bus.key_bytes - bytes, 18);
        assert_eq!(bus.transfers - transfers, [27, 27, 36][speed]);
        assert_eq!(release_wakes, [7, 10, 13][speed]);
    } else {
        assert_eq!(bus.key_bytes, bytes);
        assert_eq!(bus.transfers, transfers);
    }
    let mut idle = 0;
    for now in 350..1450 {
        if now == 450 {
            idle = wakes(&rig.hands[active]);
        }
        rig.tick(now, 0, rows);
        poll();
        keyboard_reports(io, now, &mut reports);
    }
    rig.connected(0);
    if lost.is_some() {
        assert_eq!(wakes(&rig.hands[active]) - idle, [11, 15, 19][speed]);
    }
    let bus = rig.hands[active].bus();
    assert_eq!(bus.key_writes.len(), if lost.is_some() { 5 } else { 2 });
    assert_eq!(bus.syncs, 0);
    match lost {
        None | Some(3) => assert_eq!(reports, [(204, m, k)]),
        Some(n) => assert_eq!(reports, [(204, m, k), ([244, 247, 253][n], 0, 0)]),
    }
}

#[test]
fn lost_local_replies_do_not_cancel_release_recovery() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for partial in [false, true] {
                for replies in 0..27 {
                    session(
                        delay,
                        fragment,
                        |_| {},
                        |io, rig, poll| {
                            mixed_loss(io, rig, poll, active, partial, replies);
                        },
                    );
                }
            }
        }
    }
}

fn mixed_loss(
    io: &Io,
    rig: &mut Rig<'_>,
    poll: &mut dyn FnMut(),
    active: usize,
    partial: bool,
    mut replies: usize,
) {
    use bus::KeyAck;

    let up = if partial { SHIFT[active] } else { [0; 5] };
    let mut reports = Vec::new();
    let mut syncs = 0;
    let mut attempt = 0;
    let start = if partial { 3 } else { 2 };
    for now in START_MS..430 {
        let mut rows = [[0; 5]; 2];
        if (170..370).contains(&now) {
            rows[active] = up;
        }
        if (200..240).contains(&now) || (320..340).contains(&now) {
            for (bits, down) in rows[active].iter_mut().zip(DOWN[active]) {
                *bits |= down;
            }
        }
        let bus = rig.hands[active].bus();
        if now >= 240 && attempt < 3 && bus.key_writes.len() == start + attempt {
            assert!(bus.drop_keys.is_none());
            if attempt < 2 {
                bus.drop_keys = Some(up);
            }
            bus.key_ack = match replies % 3 {
                0 => KeyAck::Normal,
                1 => KeyAck::DropNext,
                _ => KeyAck::DelayNext,
            };
            syncs += usize::from(bus.key_ack != KeyAck::Normal);
            replies /= 3;
            attempt += 1;
        }
        if now == 319 {
            assert_eq!(bus.key_ack, KeyAck::Normal);
            assert_eq!(bus.syncs, syncs);
            assert_eq!(&bus.key_writes[start..], &[up; 3]);
        }
        rig.tick(now, 0, rows);
        poll();
        keyboard_reports(io, now, &mut reports);
    }
    rig.connected(0);
    let (m, k, shift) = if active == 0 { (1, 0, 2) } else { (0, 8, 32) };
    let held = if partial { shift } else { 0 };
    let taps = if partial {
        assert_eq!(reports.first(), Some(&(174, shift, 0)));
        assert_eq!(reports.last(), Some(&(374, 0, 0)));
        &reports[1..reports.len() - 1]
    } else {
        &reports[..]
    };
    assert_eq!(taps.len(), 4);
    assert!((253..=254).contains(&taps[1].0));
    assert_eq!(
        taps,
        [
            (204, m | held, k),
            (taps[1].0, held, 0),
            (324, m | held, k),
            (344, held, 0)
        ]
    );
}
