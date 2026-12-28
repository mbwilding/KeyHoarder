use super::*;
use bus::KeyAck;
use keyboard_settings::{Field, Model};

pub(super) fn idle(model: &mut Model) {
    lighting::layers(model);
    for field in [Field::WirelessIdle, Field::SleepEnabled, Field::SleepDelay] {
        model.set(field, 1).unwrap();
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
fn rf_idle_status_light_fades_only_in_true_sleep_and_the_first_key_types() {
    use dygma_neuron_wireless::status_light::{LEVEL, StatusLight};
    session(
        350,
        5,
        |model| {
            lighting::layers(model);
            model.set(Field::WirelessIdle, 60).unwrap();
            model.set(Field::SleepDelay, 60).unwrap();
            model.set(Field::SleepEnabled, 1).unwrap();
        },
        |io, rig, poll| {
            let mut led = StatusLight::default();
            let mut reports = Vec::new();
            for now in START_MS..130_200 {
                let mut rows = [[0; 5]; 2];
                if (130_000..130_030).contains(&now) {
                    rows[1] = DOWN[1];
                }
                rig.tick(now, 0, rows);
                poll();
                keyboard_reports(io, now, &mut reports);
                let levels = led.levels(now, true, rig.events);
                match now {
                    70_000 => {
                        check_lights(rig, false, false);
                        assert_eq!(levels, [LEVEL, 0]);
                    }
                    127_500 | 129_999 => {
                        check_lights(rig, true, false);
                        assert!(rig.events.keyboard.borrow().idle.sleeping());
                        if now == 127_500 {
                            assert_eq!(levels, [4, 0]);
                        }
                    }
                    130_199 => {
                        check_lights(rig, false, true);
                        assert!(!rig.events.keyboard.borrow().idle.sleeping());
                        assert_eq!(levels, [LEVEL, 0]);
                    }
                    _ => (),
                }
            }
            assert_eq!(reports, [(130_004, 0, 8), (130_034, 0, 0)]);
        },
    );
}

#[test]
fn rf_idle_both_halves_wake_after_the_default_timeouts() {
    session(350, 5, lighting::layers, |io, rig, poll| {
        let mut reports = Vec::new();
        for now in START_MS..920_200 {
            let mut rows = [[0; 5]; 2];
            if (310_000..310_030).contains(&now) {
                rows[0] = DOWN[0];
            }
            if (920_000..920_030).contains(&now) {
                rows[1] = DOWN[1];
            }
            rig.tick(now, 0, rows);
            poll();
            keyboard_reports(io, now, &mut reports);
            match now {
                500 | 310_199 | 920_199 => check_lights(rig, false, true),
                309_999 | 620_000 => check_lights(rig, false, false),
                919_999 => check_lights(rig, keyboards::BOARD.features.wireless, false),
                _ => (),
            }
        }
        rig.connected(0);
        assert_eq!(
            reports,
            [
                (310_004, 1, 0),
                (310_034, 0, 0),
                (920_004, 0, 8),
                (920_034, 0, 0)
            ]
        );
    });
}

#[test]
fn rf_idle_first_key_wakes_both_halves_after_an_outage_the_neuron_missed() {
    for active in 0..2 {
        for (lost, sleeping, both) in [
            (1300, false, false),
            (1300, false, true),
            (2300, true, false),
            (2300, true, true),
        ] {
            session(350, 5, idle, |io, rig, poll| {
                let mut reports = Vec::new();
                for now in START_MS..lost + 750 {
                    if (lost..=lost + 60).contains(&now) {
                        for (i, hand) in rig.hands.iter_mut().enumerate() {
                            if both || i == active {
                                hand.bus().paused = now < lost + 60;
                                loss::outage(hand, now, lost);
                            }
                        }
                    }
                    let mut rows = [[0; 5]; 2];
                    if (lost + 400..lost + 430).contains(&now) {
                        rows[active] = DOWN[active];
                    }
                    if (lost + 600..lost + 630).contains(&now) {
                        rows[1 - active] = DOWN[1 - active];
                    }
                    rig.tick(now, 0, rows);
                    poll();
                    keyboard_reports(io, now, &mut reports);
                    if now == lost - 1 || now == lost + 399 {
                        check_lights(rig, sleeping, false);
                    }
                    if now == lost + 599 {
                        check_lights(rig, false, true);
                    }
                }
                let (m, k) = [(1, 0), (0, 8)][active];
                let (other_m, other_k) = [(0, 8), (1, 0)][active];
                assert_eq!(
                    reports,
                    [
                        (lost + 404, m, k),
                        (lost + 434, 0, 0),
                        (lost + 604, other_m, other_k),
                        (lost + 634, 0, 0),
                    ],
                    "{active} {lost} {both}"
                );
                rig.connected(0);
                check_lights(rig, false, true);
            });
        }
    }
}

#[test]
fn wake_tap_during_a_silent_rf_stall_leaves_the_next_tap_usable() {
    for active in 0..2 {
        for ack in [Some(2320), Some(2327), Some(2328), None] {
            wake_tap(active, false, ack, 2325);
        }
    }
}

#[test]
fn delayed_wake_ack_cannot_confirm_a_new_session() {
    for active in 0..2 {
        for ack in [Some(2320), Some(2367), Some(2368), None] {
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
            (up + 4).min(2504)
        };
        let [
            (2304, m1, k1),
            (release, 0, 0),
            (2604, m2, k2),
            (2634, 0, 0),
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
            usize::from(disconnected || ack.is_none_or(|t| t >= up + 3)),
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

#[test]
fn radio_rejoins_preserve_idle_and_sleep_until_the_next_key() {
    for active in 0..2 {
        session(350, 5, idle, |io, rig, poll| {
            let mut reports = Vec::new();
            for now in START_MS..2600 {
                if matches!(now, 1300 | 2200) {
                    restart::restart(rig, active, now, true);
                }
                let mut rows = [[0; 5]; 2];
                if (2500..2530).contains(&now) {
                    rows[active] = DOWN[active];
                }
                rig.tick(now, 0, rows);
                poll();
                keyboard_reports(io, now, &mut reports);
                match now {
                    1200 | 1600 => check_lights(rig, false, false),
                    2150 | 2499 => check_lights(rig, true, false),
                    2599 => check_lights(rig, false, true),
                    _ => (),
                }
            }
            let (m, k) = if active == 0 { (1, 0) } else { (0, 8) };
            assert_eq!(reports, [(2504, m, k), (2534, 0, 0)]);
        });
    }
}

#[test]
fn plugging_in_during_sleep_restores_typing_on_both_transports() {
    for (delay, fragment) in REPLIES {
        for mask in 1..=3 {
            for during_switch in [false, true] {
                let starts: &[u32] = if during_switch {
                    &[2200, 2450, 2600, 2850]
                } else {
                    &[2450, 2850]
                };
                session(delay, fragment, idle, |io, rig, poll| {
                    let mut reports = Vec::new();
                    for now in START_MS..3000 {
                        let mut rows = [[0; 5]; 2];
                        for &start in starts {
                            if (start..start + 80).contains(&now) {
                                rows[0] = DOWN[0];
                            }
                            if (start + 30..start + 55).contains(&now) {
                                rows[1] = DOWN[1];
                            }
                        }
                        rig.tick(
                            now,
                            if (2200..2600).contains(&now) { mask } else { 0 },
                            rows,
                        );
                        poll();
                        keyboard_reports(io, now, &mut reports);
                        match now {
                            2199 => check_lights(rig, true, false),
                            2449 => {
                                rig.connected(mask);
                                check_lights(rig, false, true);
                            }
                            2849 | 2999 => {
                                rig.connected(0);
                                check_lights(rig, false, true);
                            }
                            _ => (),
                        }
                    }
                    let states: Vec<_> = reports.iter().map(|&(_, m, k)| (m, k)).collect();
                    assert_eq!(
                        states,
                        [(1, 0), (1, 8), (1, 0), (0, 0)].repeat(starts.len()),
                        "{delay} {mask} {reports:?}"
                    );
                    for (&start, group) in starts.iter().zip(reports.as_chunks::<4>().0) {
                        for ((at, _, _), offset) in group.iter().zip([0, 30, 55, 80]) {
                            assert!(
                                (start + offset..start + offset + 20).contains(at),
                                "{mask} {delay} {reports:?}"
                            );
                        }
                    }
                });
            }
        }
    }
}

#[test]
fn partial_release_across_sleep() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for keep in 1..10 {
                for attempt in 0..3 {
                    session(delay, fragment, idle, |io, rig, poll| {
                        let mut reports = Vec::new();
                        let mut armed = false;
                        for now in START_MS..2700 {
                            let mut rows = [[0; 5]; 2];
                            if (200..240).contains(&now) || (2500..2530).contains(&now) {
                                rows[active] = DOWN[active];
                            }
                            let bus = rig.hands[active].bus();
                            if now >= 240 && !armed && bus.key_writes.len() == 2 + attempt {
                                bus.key_ack = KeyAck::Truncate(keep);
                                armed = true;
                            }
                            rig.tick(now, 0, rows);
                            poll();
                            keyboard_reports(io, now, &mut reports);
                            match now {
                                1500 => check_lights(rig, false, false),
                                2499 => {
                                    assert!(armed);
                                    assert_eq!(rig.hands[active].bus().key_ack, KeyAck::Normal);
                                    check_lights(rig, true, false);
                                }
                                2699 => check_lights(rig, false, true),
                                _ => (),
                            }
                        }
                        rig.connected(0);
                        let (m, k) = if active == 0 { (1, 0) } else { (0, 8) };
                        assert_eq!(
                            reports,
                            [(204, m, k), (244, 0, 0), (2504, m, k), (2534, 0, 0)],
                            "{delay} {active} {keep} {attempt}"
                        );
                    });
                }
            }
        }
    }
}
