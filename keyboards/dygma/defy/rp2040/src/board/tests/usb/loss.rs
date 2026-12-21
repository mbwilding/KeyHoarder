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
        for at in 225..=235 {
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
                    let (mods, keys) = if lost == 0 { (0, 8) } else { (1, 0) };
                    let mut expected = vec![(196, mods, keys)];
                    if at > 226 {
                        expected.extend([(226, 1, 8), (at + 1, mods, keys)]);
                    }
                    expected.push((406, 0, 0));
                    assert_eq!(reports, expected, "loss of hand {lost} at {at}");
                },
            );
        }
    }
}
