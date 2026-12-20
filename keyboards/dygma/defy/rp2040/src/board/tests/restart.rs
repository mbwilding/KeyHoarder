use super::*;

fn assert_lights(board: &Driver<Model>, held: bool) {
    assert!(board.half.online());
    let lights = board.half.lights();
    assert_eq!(lights.layer(), Some(held as u8));
    let regs = &board.matrix.0.regs;
    let pwm = regs.frames.last().unwrap();
    assert_eq!(&pwm[..2], &[0x50, 1]);
    assert_eq!(&pwm[2..], lights.key_buffer());
    let colour = if held { [0, 255, 0, 0] } else { [255, 0, 0, 0] };
    for key in 0..35 {
        assert_eq!(lights.rgbw(key), colour);
    }
    let strip = if held { 0x7f000000 } else { 0x007f0000 };
    assert_eq!(regs.strips.last().unwrap().1, [strip; 53]);
}

fn trial(active: usize, reset: usize, downtime: u32, keep: bool, load: Load) -> u32 {
    let (peer, mut boards) = pair();
    let restart = 80 + downtime;
    let release = if keep { restart + 80 } else { 100 };
    let mut ready = [0; 2];
    let mut transitions = Vec::new();
    let mut layer = 0;
    let mut restored = 0;
    let colour = if keep { [0, 255, 0, 0] } else { [255, 0, 0, 0] };
    let strip = if keep { 0x7f000000 } else { 0x007f0000 };
    for board in &mut boards {
        board.matrix.0.regs.load = load;
        board.matrix.0.enable_strip(255).unwrap();
    }
    for tick in (0..(restart + 160) * 1000).step_by(50) {
        let now = tick / 1000;
        let held = (50..release).contains(&now) || (restart + 110..restart + 130).contains(&now);
        if tick % 1000 == 0 {
            let mut p = peer.borrow_mut();
            p.now = now;
            p.controller.tick(now);
            let rows = p.controller.matrix().rows();
            p.keyboard.tick(now);
            p.keyboard.scan_rows(rows, || {}, |_| {});
            let top = p.keyboard.top_layer();
            p.display.set_layer(top);
            if now == restart {
                drop(p);
                let mut fresh = Driver::new(Model::new(peer.clone(), reset == 1), 37).unwrap();
                fresh.matrix.0.regs.load = load;
                fresh.matrix.0.enable_strip(255).unwrap();
                boards[reset] = fresh;
            }
        }
        for (i, b) in boards.iter_mut().enumerate() {
            if tick < ready[i] || (i == reset && (80..restart).contains(&now)) {
                continue;
            }
            let start = ORIGIN.wrapping_add(tick);
            let regs = &mut b.matrix.0.regs;
            regs.us.set(start);
            regs.held = held && active == i;
            regs.service();
            if tick % 1000 == 0 {
                b.scan(if i == reset && now >= restart {
                    now - restart
                } else {
                    now
                })
                .unwrap();
            } else {
                b.poll().unwrap();
            }
            ready[i] = tick + b.matrix.0.regs.us.get().wrapping_sub(start);
        }
        let p = peer.borrow();
        if p.keyboard.top_layer() != layer {
            layer = p.keyboard.top_layer();
            transitions.push((tick, layer));
        }
        if (restart..restart + 70).contains(&now) {
            let regs = &boards[reset].matrix.0.regs;
            let keys_ready = regs
                .frames
                .last()
                .is_some_and(|f| f.len() == 200 && f[2..6] == colour);
            let strip_ready = regs
                .strips
                .last()
                .is_some_and(|(_, pixels)| *pixels == [strip; 53]);
            if !keys_ready || !strip_ready {
                restored = tick + 50 - restart * 1000;
            }
        }
        if tick == 140000 {
            assert_eq!(
                p.controller.connected(boards[reset].matrix.0.regs.socket()),
                None
            );
            let still_held = active != reset && keep;
            assert_eq!(layer, still_held as u8);
            assert_lights(&boards[1 - reset], still_held);
        }
        if tick % 1000 == 0
            && [
                75,
                restart + 70,
                restart + 100,
                restart + 125,
                restart + 150,
            ]
            .contains(&now)
        {
            assert_eq!(layer, held as u8);
            let mut expected = [0; 5];
            if held {
                expected[0] = 1 << (active * 15);
            }
            assert_eq!(p.controller.matrix().rows(), expected);
            for board in &boards {
                assert_lights(board, held);
            }
        }
    }
    let mut expected = Vec::from([(55, 1)]);
    if active == reset {
        expected.push((129, 0));
        if keep {
            expected.push((restart + 5, 1));
        }
    }
    if active != reset || keep {
        expected.push((release + 5, 0));
    }
    expected.extend([(restart + 115, 1), (restart + 135, 0)]);
    assert_eq!(transitions.len(), expected.len());
    for ((tick, layer), (ms, wanted)) in transitions.into_iter().zip(expected) {
        assert_eq!(layer, wanted);
        assert!(
            (ms * 1000..(ms + 5) * 1000).contains(&tick),
            "{tick} us, expected {ms} ms"
        );
    }
    restored
}

#[test]
fn momentary_layer_survives_either_half_restarting() {
    let mut latest = 0;
    for active in 0..2 {
        for reset in 0..2 {
            for downtime in [220, 2220] {
                for keep in [false, true] {
                    for load in [
                        Load::default(),
                        Load {
                            rearm_us: 120,
                            usb_us: 900,
                        },
                    ] {
                        latest = latest.max(trial(active, reset, downtime, keep, load));
                    }
                }
            }
        }
    }
    std::println!("Last PWM completion and strip submission after restart: {latest} us");
    assert!(latest < 40000);
}
