use super::*;

pub(super) fn outage(hand: &mut Hand<'_>, now: u32, lost: u32) {
    let regs = &mut hand.driver.matrix.0.regs;
    regs.bus.as_mut().unwrap().set_offline(
        (lost..lost + 60).contains(&now),
        ORIGIN.wrapping_add(now * 1000),
        &mut regs.irq,
    );
}

#[test]
fn loss_during_a_layer_hold_restores_the_correct_layer_on_both_hands() {
    for lost in 0..2 {
        for active in 0..2 {
            for release in [260, 440] {
                session(350, 5, lighting::layers, |io, rig, poll| {
                    for now in START_MS..500 {
                        let mut rows = [[0; 5]; 2];
                        if (200..release).contains(&now) {
                            rows[active][0] = 1;
                        }
                        outage(&mut rig.hands[lost], now, 240);
                        rig.tick(now, 0, rows);
                        poll();
                        assert_eq!(io.recv(0x81), None);
                        if now == 239 || now == 430 || now == 499 {
                            rig.connected(0);
                            for hand in &rig.hands {
                                assert_eq!(
                                    hand.driver.half.lights().layer(),
                                    Some(u8::from(now < release)),
                                    "lost {lost} active {active} release {release} at {now}"
                                );
                            }
                        }
                        if now == 290 {
                            assert_eq!(rig.hands[lost].driver.half.pipe(), Pipe::Down);
                            assert_eq!(
                                rig.hands[1 - lost].driver.half.lights().layer(),
                                Some(u8::from(active != lost && now < release))
                            );
                        }
                    }
                });
            }
        }
    }
}

#[test]
fn loss_during_a_shortcut_releases_only_the_missing_hand() {
    for lost in 0..2 {
        for at in 223..=235 {
            session(
                350,
                5,
                |_| {},
                |io, rig, poll| {
                    let mut reports = Vec::new();
                    for now in START_MS..440 {
                        let mut rows = [[0; 5]; 2];
                        for i in 0..2 {
                            let down = if i == lost { 220..260 } else { 190..400 };
                            if down.contains(&now) {
                                rows[i] = DOWN[i];
                            }
                        }
                        outage(&mut rig.hands[lost], now, at);
                        rig.tick(now, 0, rows);
                        poll();
                        keyboard_reports(io, now, &mut reports);
                    }
                    rig.connected(0);
                    assert_eq!(rig.hands[lost].bus().probes, 0);
                    let (mods, keys) = if lost == 0 { (0, 8) } else { (1, 0) };
                    let mut expected = vec![(194, mods, keys)];
                    if at > 224 {
                        expected.extend([(224, 1, 8), (at + 1, mods, keys)]);
                    }
                    expected.push((404, 0, 0));
                    assert_eq!(reports, expected, "loss of hand {lost} at {at}");
                },
            );
        }
    }
}

#[test]
fn a_half_rejoins_when_only_its_radio_notices_the_outage() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for (drops, down) in [
                (0, 170..220),
                (0, 170..560),
                (0, 280..290),
                (0, 360..370),
                (0, 600..610),
                (1, 260..270),
                (1, 375..385),
                (1, 383..393),
                (1, 600..610),
                (2, 600..610),
            ] {
                session(delay, fragment, lighting::layers, |io, rig, poll| {
                    let mut reports = Vec::new();
                    for now in START_MS..750 {
                        let hand = &mut rig.hands[active];
                        if now == 200 {
                            hand.bus().drop_probes = drops;
                        }
                        hand.bus().paused = (200..260).contains(&now);
                        outage(hand, now, 200);
                        let mut rows = [[0; 5]; 2];
                        if down.contains(&now) {
                            rows[active] = DOWN[active];
                        }
                        rig.tick(now, 0, rows);
                        poll();
                        keyboard_reports(io, now, &mut reports);
                        if now == 575 {
                            assert_eq!(rig.hands[active].bus().probes, (drops + 1).min(2));
                        }
                        if now == 749 || (now == 575 && drops < 2) {
                            rig.connected(0);
                            for hand in &rig.hands {
                                let lights = hand.driver.half.lights();
                                assert_eq!(lights.layer(), Some(0));
                                assert!(lights.key_buffer().iter().any(|&b| b != 0));
                            }
                        }
                    }
                    let expected = [(1, 0), (0, 8)][active];
                    let keys: Vec<_> = reports.iter().map(|&(_, m, k)| (m, k)).collect();
                    assert_eq!(
                        keys,
                        [expected, (0, 0)],
                        "{active} {drops} {down:?} {delay} {reports:?}"
                    );
                    assert_eq!(rig.hands[active].bus().probes, drops + 1);
                    assert_eq!(rig.hands[1 - active].bus().probes, 0);
                });
            }
        }
    }
}
