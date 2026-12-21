use super::*;
use bus::KeyAck;
use keyboard_settings::Model as Settings;

fn idle(model: &mut Settings) {
    lighting::layers(model);
    for name in [
        "idleleds.wireless",
        "idleleds.true_sleep",
        "idleleds.true_sleep_time",
    ] {
        let index = (0..Settings::scalar_count())
            .find(|&i| Settings::scalar_info(i).unwrap().0 == name)
            .unwrap();
        model.set_scalar(index, 1).unwrap();
    }
}

fn check_lights(rig: &Rig<'_>, sleeping: bool, lit: bool) {
    for hand in &rig.hands {
        let regs = &hand.driver.matrix.0.regs;
        let lights = hand.driver.half.lights();
        assert_eq!(lights.asleep, sleeping);
        assert_eq!(regs.frames.last().unwrap()[2..], lights.key_buffer());
        assert_eq!(regs.strips.last().unwrap().1, lights.strip_buffer(64));
        assert_eq!(lights.key_buffer().iter().any(|&b| b != 0), lit);
        assert_eq!(lights.strip_buffer(64).iter().any(|&b| b != 0), lit);
    }
}

#[test]
fn wake_tap_during_a_silent_rf_stall_leaves_the_next_tap_usable() {
    for active in 0..2 {
        for ack in [Some(2320), Some(2329), Some(2330), None] {
            wake_tap(active, false, ack, 2325);
        }
    }
}

#[test]
fn delayed_wake_ack_cannot_confirm_a_new_session() {
    for active in 0..2 {
        for ack in [Some(2320), Some(2369), Some(2370), None] {
            wake_tap(active, true, ack, 2325);
        }
    }
}

#[test]
fn a_held_wake_key_does_not_repeat_after_a_lost_reply() {
    for active in 0..2 {
        for up in [2500, 2501, 2530] {
            wake_tap(active, false, None, up);
        }
    }
}

fn wake_tap(active: usize, disconnected: bool, ack: Option<u32>, up: u32) {
    session(350, 5, idle, |io, rig, poll| {
        let mut reports = Vec::new();
        for now in START_MS..2700 {
            let mut rows = [[0; 5]; 2];
            if (2300..up).contains(&now) || (2600..2630).contains(&now) {
                rows[active] = DOWN[active];
            }
            let hand = &mut rig.hands[active];
            if disconnected {
                loss::outage(hand, now, 2310);
            }
            let regs = &mut hand.driver.matrix.0.regs;
            let bus = regs.bus.as_mut().unwrap();
            if now == 2300 {
                bus.key_ack = if disconnected || ack.is_some() {
                    KeyAck::DelayNext
                } else {
                    KeyAck::DropNext
                };
            }
            bus.paused = !disconnected && (2307..2312).contains(&now);
            if Some(now) == ack {
                bus.release_ack(ORIGIN.wrapping_add(now * 1000), &mut regs.irq);
            }
            rig.tick(now, 0, rows);
            poll();
            keyboard_reports(io, now, &mut reports);
            match now {
                500 | 2599 | 2699 => check_lights(rig, false, true),
                1500 => check_lights(rig, false, false),
                2299 => check_lights(rig, true, false),
                _ => (),
            }
        }
        rig.connected(0);
        let bus = rig.hands[active].driver.matrix.0.regs.bus.as_ref().unwrap();
        assert_eq!(bus.key_ack, KeyAck::Normal);
        let (m, k) = if active == 0 { (1, 0) } else { (0, 8) };
        let earliest = if disconnected {
            2311
        } else {
            (up + 6).min(2506)
        };
        let [
            (2306, m1, k1),
            (release, 0, 0),
            (2606, m2, k2),
            (2636, 0, 0),
        ] = reports.as_slice()
        else {
            panic!("{active} {ack:?} {up} {reports:?}");
        };
        assert_eq!([(*m1, *k1), (*m2, *k2)], [(m, k); 2]);
        assert!(
            (earliest..=earliest + 2).contains(release),
            "{active} {ack:?} {up} {reports:?}"
        );
        assert_eq!(
            bus.syncs,
            usize::from(disconnected || ack.is_none_or(|t| t >= up + 5)),
            "{active} {ack:?}"
        );
    });
}

#[test]
fn delayed_wake_ack_keeps_overlapping_keys_in_order() {
    for active in 0..2 {
        session(350, 5, idle, |io, rig, poll| {
            let mut reports = Vec::new();
            for now in START_MS..2400 {
                let mut rows = [[0; 5]; 2];
                if (2300..2330).contains(&now) {
                    rows[active] = DOWN[active];
                }
                if (2310..2320).contains(&now) {
                    if active == 0 {
                        rows[0][4] |= 1 << 7;
                    } else {
                        rows[1][2] |= 1;
                    }
                }
                let regs = &mut rig.hands[active].driver.matrix.0.regs;
                let bus = regs.bus.as_mut().unwrap();
                if now == 2300 {
                    bus.key_ack = KeyAck::DelayNext;
                }
                if now == 2340 {
                    bus.release_ack(ORIGIN.wrapping_add(now * 1000), &mut regs.irq);
                }
                rig.tick(now, 0, rows);
                poll();
                keyboard_reports(io, now, &mut reports);
            }
            let states: Vec<_> = reports.iter().map(|&(_, m, k)| (m, k)).collect();
            let expected = if active == 0 {
                [(1, 0), (3, 0), (1, 0), (0, 0)]
            } else {
                [(0, 8), (32, 8), (0, 8), (0, 0)]
            };
            assert_eq!(states, expected, "{active} {reports:?}");
            check_lights(rig, false, true);
        });
    }
}
