use super::*;

pub(super) fn layers(model: &mut keyboard_settings::Model) {
    model.set_palette(4, &[255, 0, 0, 0, 0, 255, 0, 0]).unwrap();
    model.set_colors(0, &[1; 178]).unwrap();
    model.set_colors(178, &[2; 178]).unwrap();
    for index in [0, 15] {
        model
            .set_keys(index, &[Action::MomentaryLayer(Layer::Numpad).code()])
            .unwrap();
    }
}

#[test]
fn layer_changes_reach_both_led_drivers() {
    for (delay, fragment) in REPLIES {
        for mask in 0..4 {
            for active in 0..2 {
                for press in [180, 420] {
                    check_layer(delay, fragment, mask, active, press, 0);
                }
            }
        }
    }
}

#[test]
fn both_halves_leave_the_layer_if_the_gateway_drops_its_release() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for mask in [0, 1 << (1 - active)] {
                for lost in 1..=2 {
                    check_layer(delay, fragment, mask, active, 180, lost);
                }
            }
        }
    }
}

fn check_layer(delay: u32, fragment: usize, mask: u8, active: usize, press: u32, lost: usize) {
    session(delay, fragment, layers, |io, rig, poll| {
        let release = press + 100;
        let mut before = [(0, 0); 2];
        let mut times = [[0; 2]; 2];
        for now in START_MS..release + 80 {
            let mut rows = [[0; 5]; 2];
            if (press..release).contains(&now) {
                rows[active][0] = 1;
            }
            if lost > 0 && now == release || lost == 2 && now == release + 5 {
                assert!(rig.hands[active].bus().drop_keys.is_none());
                rig.hands[active].bus().drop_keys = Some([0; 5]);
            }
            rig.tick(now, mask, rows);
            poll();
            assert_eq!(io.recv(0x81), None);
            if now == press - 1 {
                rig.connected(mask);
                before = rig.hands.each_ref().map(|hand| {
                    assert_eq!(hand.driver.half.lights().layer(), Some(0));
                    let regs = &hand.driver.matrix.0.regs;
                    (regs.frames.len(), regs.strips.len())
                });
            }
            if now < press {
                continue;
            }
            for (i, hand) in rig.hands.iter().enumerate() {
                let regs = &hand.driver.matrix.0.regs;
                let edge = usize::from(now >= release);
                if regs.frames.len() > before[i].0 + edge && times[edge][i] == 0 {
                    assert_eq!(hand.driver.half.lights().layer(), Some(1 - edge as u8));
                    assert_eq!(
                        regs.frames.last().unwrap()[2..],
                        hand.driver.half.lights().key_buffer()
                    );
                    times[edge][i] = now - [press, release][edge];
                }
            }
        }
        assert!(rig.hands[active].bus().drop_keys.is_none());
        for (i, (hand, (keys, glow))) in rig.hands.iter().zip(before).enumerate() {
            let regs = &hand.driver.matrix.0.regs;
            let level = if mask & (1 << i) != 0 { 204 } else { 102 };
            let [on, off] = &regs.frames[keys..] else {
                panic!("expected two key frames");
            };
            assert_eq!(on[2..6], [0, level, 0, 0]);
            assert_eq!(off[2..6], [level, 0, 0, 0]);
            let [(_, on), (_, off)] = &regs.strips[glow..] else {
                panic!("expected two strip frames");
            };
            assert_eq!(*on, [0x20000000; 53]);
            assert_eq!(*off, [0x00200000; 53]);
        }
        for (edge, [left, right]) in times.into_iter().enumerate() {
            let skew = match mask {
                0 => 0,
                3 => 1,
                _ => 3,
            };
            let bound = match (edge, lost) {
                (1, 1) => 7..=11,
                (1, 2) => 13..=17,
                _ => 3..=9,
            };
            assert!(
                bound.contains(&left) && bound.contains(&right) && left.abs_diff(right) <= skew,
                "delay {delay} mask {mask} active {active} left {left} right {right}"
            );
        }
    });
}

#[test]
fn battery_underglow_follows_each_cable_independently() {
    fn configure(model: &mut keyboard_settings::Model) {
        layers(model);
        model
            .set(keyboard_settings::Field::WirelessUnderglow, 0)
            .unwrap();
    }
    for (delay, fragment) in REPLIES {
        session(delay, fragment, configure, |_, rig, poll| {
            let mut now = START_MS;
            for mask in [3, 1, 3, 2, 0, 1, 0, 3] {
                for _ in 0..300 {
                    rig.tick(now, mask, [[0; 5]; 2]);
                    poll();
                    now += 1;
                }
                rig.connected(mask);
                for (i, hand) in rig.hands.iter().enumerate() {
                    let regs = &hand.driver.matrix.0.regs;
                    assert!(regs.frames.last().unwrap()[2..].iter().any(|&v| v != 0));
                    assert_eq!(
                        regs.strips.last().unwrap().1.iter().any(|&v| v != 0),
                        mask & (1 << i) != 0,
                        "mask {mask}, hand {i}, delay {delay}"
                    );
                }
            }
        });
    }
}

#[test]
fn halves_that_join_before_usb_still_get_the_saved_wireless_level() {
    fn configure(model: &mut keyboard_settings::Model) {
        layers(model);
        model
            .set(keyboard_settings::Field::WirelessUnderglow, 0)
            .unwrap();
    }
    for (delay, fragment) in REPLIES {
        for usb in [START_MS, 60, 100, 200, 400, 1500] {
            session_from(delay, fragment, usb, configure, |_, rig, poll| {
                for now in usb..usb + 1500 {
                    rig.tick(now, 0, [[0; 5]; 2]);
                    poll();
                }
                rig.connected(0);
                for (i, hand) in rig.hands.iter().enumerate() {
                    let regs = &hand.driver.matrix.0.regs;
                    assert!(regs.frames.last().unwrap()[2..].iter().any(|&v| v != 0));
                    assert!(
                        regs.strips.last().unwrap().1.iter().all(|&v| v == 0),
                        "usb {usb}, hand {i}, delay {delay}"
                    );
                }
            });
        }
    }
}
