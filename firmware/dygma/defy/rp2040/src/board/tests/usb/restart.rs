use super::*;
use bus::KeyAck;

mod taps;

#[test]
fn a_bad_identity_or_silent_coprocessor_stops_recovery() {
    use StartupState::{TimedOut, WaitMs};
    for side in SIDES {
        for silent in [false, true] {
            let mut half = Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]);
            let mut hand = Hand::boot(&mut half, 100, 11);
            let radio = &mut hand.driver.half;
            let start = u32::MAX - 1;
            radio.advance(start, false, || [0; 5]);
            radio
                .receive(Frame {
                    command: 0x4001,
                    payload: &[],
                })
                .unwrap();
            assert_eq!(radio.advance_setup(u32::MAX, |_| panic!()), WaitMs(1));
            for (t, command) in [(0, 1), (1, 4)] {
                assert_eq!(
                    radio.advance_setup(t, |frame| {
                        assert_eq!(frame.command, command);
                        true
                    }),
                    WaitMs(200)
                );
                if command == 1 {
                    radio
                        .receive(Frame {
                            command: 0x8001,
                            payload: &[1],
                        })
                        .unwrap();
                }
            }
            if silent {
                assert_eq!(radio.advance_setup(200, |_| panic!()), WaitMs(1));
                assert_eq!(radio.advance_setup(201, |_| panic!()), TimedOut);
            } else {
                assert_eq!(
                    radio.receive(Frame {
                        command: 0x8004,
                        payload: b"ABCDEX"
                    }),
                    Err(dygma_protocol::Error::UnexpectedDevice)
                );
            }
            assert_eq!(radio.pipe(), Pipe::NeedsStartup);
            assert_eq!(radio.wake(202, true).in_ms, None);
            assert!(!radio.transmit(|_| panic!()).unwrap());
        }
    }
}

fn interrupt_read(rig: &mut Rig<'_>, active: usize, now: u32, cut: usize) {
    let regs = &mut rig.hands[active].driver.matrix.0.regs;
    regs.bus
        .as_mut()
        .unwrap()
        .interrupt_read(ORIGIN.wrapping_add(now * 1000), &mut regs.irq, cut);
}

pub(super) fn restart(rig: &mut Rig<'_>, active: usize, now: u32, visible: bool) {
    let regs = &mut rig.hands[active].driver.matrix.0.regs;
    regs.bus
        .as_mut()
        .unwrap()
        .restart(ORIGIN.wrapping_add(now * 1000), &mut regs.irq);
    if visible {
        rig.pair.pipe(SIDES[active]).set_online(false);
    }
}

#[test]
fn a_restart_discards_every_partial_strip_packet_before_rejoining() {
    for active in 0..2 {
        for visible in [false, true] {
            for cut in 1..MAX_RF_SIZE {
                check_partial_strip(active, visible, cut, 244, 330);
            }
        }
    }
}

#[test]
fn layer_updates_crossing_a_rejoin_do_not_interrupt_recovery() {
    for active in 0..2 {
        for at in 234..=274 {
            check_partial_strip(active, false, 16, at, 330);
        }
    }
}

#[test]
fn continued_lighting_reads_do_not_starve_releases_after_a_restart() {
    for active in 0..2 {
        for up in 280..=370 {
            check_partial_strip(active, false, 16, 244, up);
        }
    }
}

fn check_partial_strip(active: usize, visible: bool, cut: usize, at: u32, release: u32) {
    session(350, 5, lighting::layers, |io, rig, poll| {
        let mut reports = Vec::new();
        for now in START_MS..510 {
            let mut rows = [[0; 5]; 2];
            if (200..release).contains(&now) || (430..470).contains(&now) {
                rows[active] = DOWN[active];
            }
            if (at..386).contains(&now) {
                rows[1 - active][0] = 1;
            }
            if now == 216 {
                let regs = &mut rig.hands[active].driver.matrix.0.regs;
                regs.bus.as_mut().unwrap().partial_strip(
                    ORIGIN.wrapping_add(now * 1000),
                    &mut regs.irq,
                    cut,
                );
            }
            if now == 231 {
                assert!(rig.hands[active].bus().read_drained());
            }
            if now == 240 {
                restart(rig, active, now, visible);
            }
            rig.tick(now, 0, rows);
            poll();
            keyboard_reports(io, now, &mut reports);
            if matches!(now, 231 | 380 | 420) {
                rig.connected(0);
                let on = now == 380;
                let color = if on { 0x20000000 } else { 0x00200000 };
                for hand in &rig.hands {
                    assert_eq!(hand.driver.half.lights().layer(), Some(u8::from(on)));
                    assert_eq!(
                        hand.driver.matrix.0.regs.strips.last().unwrap().1,
                        [color; 53]
                    );
                }
            }
        }
        assert_eq!(rig.hands[active].bus().opens, 2);
        let (m, k) = if active == 0 { (1, 0) } else { (0, 8) };
        let up = reports[1].0;
        if visible {
            assert_eq!(up, 241);
        } else {
            assert!(
                (release + 4..=release + 7).contains(&up),
                "{active} {release} {reports:?}"
            );
        }
        assert_eq!(
            reports,
            [(204, m, k), (up, 0, 0), (434, m, k), (474, 0, 0)],
            "{active} {visible} {cut}"
        );
    });
}

#[test]
fn a_coprocessor_restart_recovers_on_the_same_neuron() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for visible in [true, false] {
                for up in [242, 340] {
                    for pending in [false, true] {
                        check_restart(delay, fragment, active, visible, up, pending, None);
                    }
                }
            }
        }
    }
}

#[test]
fn reset_before_grant_or_confirmation_does_not_repeat_a_key() {
    use bus::Fault::{ForwardAndRestart, Restart, SkipGrant};
    use bus::Phase::{Confirm, Grant, Read};
    for fault in [
        SkipGrant,
        Restart(Grant),
        Restart(Confirm),
        ForwardAndRestart(Confirm),
        Restart(Read),
        ForwardAndRestart(Read),
    ] {
        for (delay, fragment) in REPLIES {
            for active in 0..2 {
                for visible in [false, true] {
                    if visible && fault == SkipGrant {
                        continue;
                    }
                    for at in [200, 280] {
                        check_fault(delay, fragment, active, fault, at, visible);
                    }
                }
            }
        }
    }
}

fn check_fault(
    delay: u32,
    fragment: usize,
    active: usize,
    fault: bus::Fault,
    at: u32,
    visible: bool,
) {
    use bus::Fault::{ForwardAndRestart, SkipGrant};
    session(
        delay,
        fragment,
        |_| {},
        |io, rig, poll| {
            let mut reports = Vec::new();
            for now in START_MS..430 {
                let mut rows = [[0; 5]; 2];
                if (200..280).contains(&now) || (360..380).contains(&now) {
                    rows[active] = DOWN[active];
                }
                if now == at {
                    rig.hands[active].bus().fault = Some(fault);
                }
                if visible && now == at + 5 {
                    rig.pair.pipe(SIDES[active]).set_online(false);
                }
                rig.tick(now, 0, rows);
                poll();
                keyboard_reports(io, now, &mut reports);
            }
            let bus = rig.hands[active].bus();
            assert_eq!(bus.fault, None);
            assert_eq!(bus.opens, 1 + usize::from(fault != SkipGrant));
            assert_eq!(bus.syncs, usize::from(fault == SkipGrant));
            rig.connected(0);
            let (m, k) = if active == 0 { (1, 0) } else { (0, 8) };
            assert_eq!(
                reports.len(),
                4,
                "{at} {fault:?} {active} {delay} {visible} {reports:?}"
            );
            let (down, mods, keys) = reports[0];
            let (up, 0, 0) = reports[1] else {
                panic!("{reports:?}")
            };
            assert_eq!((mods, keys), (m, k));
            let bound = if fault == SkipGrant { 8 } else { 25 };
            assert!(
                (204..=200 + bound).contains(&down),
                "{at} {fault:?} {active} {delay} {visible} {reports:?}"
            );
            if visible && at == 200 && matches!(fault, ForwardAndRestart(_)) {
                assert_eq!(up, 206);
            } else {
                assert!((284..=280 + bound).contains(&up));
            }
            if matches!(fault, ForwardAndRestart(_)) {
                assert_eq!(if at == 200 { down } else { up }, at + 4);
            }
            let next = reports[reports.len() - 2];
            assert!((364..=367).contains(&next.0));
            assert_eq!((next.1, next.2), (m, k));
            assert!(matches!(reports[3], (384..=387, 0, 0)), "{reports:?}");
        },
    );
}

#[test]
fn a_restart_during_an_incomplete_spi_read_reopens_the_pipe() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for visible in [false, true] {
                for cut in 1..crate::coprocessor::MAX_FRAME {
                    check_restart(delay, fragment, active, visible, 340, false, Some(cut));
                }
            }
        }
    }
}

fn check_restart(
    delay: u32,
    fragment: usize,
    active: usize,
    visible: bool,
    up: u32,
    pending: bool,
    cut: Option<usize>,
) {
    session(
        delay,
        fragment,
        |_| {},
        |io, rig, poll| {
            let mut reports = Vec::new();
            for now in START_MS..500 {
                let mut rows = [[0; 5]; 2];
                if (200..up).contains(&now) || (400..430).contains(&now) {
                    rows[active] = DOWN[active];
                }
                if (225..250).contains(&now) || (265..295).contains(&now) {
                    rows[1 - active] = DOWN[1 - active];
                }
                if now == 200 && pending {
                    rig.hands[active].bus().key_ack = KeyAck::DelayNext;
                }
                if now == 216
                    && let Some(cut) = cut
                {
                    interrupt_read(rig, active, now, cut);
                }
                if now == 240 {
                    if cut.is_some() {
                        assert!(rig.hands[active].bus().read_drained());
                        assert_eq!(rig.hands[active].driver.half.lights().layer(), Some(0));
                    }
                    assert_eq!(rig.hands[active].bus().key_ack == KeyAck::Pending, pending);
                    restart(rig, active, now, visible);
                }
                rig.tick(now, 0, rows);
                poll();
                keyboard_reports(io, now, &mut reports);
            }
            let hand = &mut rig.hands[active];
            let opens = hand.bus().opens;
            assert_eq!(
                opens,
                2,
                "{active} {visible} {up} {delay} {reports:?} {:?}",
                hand.driver.half.pipe()
            );
            assert_eq!(rig.hands[1 - active].bus().opens, 1);
            rig.connected(0);
            for hand in &rig.hands {
                assert_eq!(hand.driver.half.pipe(), Pipe::Up);
                assert_eq!(hand.driver.half.lights().layer(), Some(0));
            }
            let edges = |i: usize| {
                let mut last = false;
                reports
                    .iter()
                    .filter_map(|&(t, m, k)| {
                        let pressed = if i == 0 { m == 1 } else { k == 8 };
                        (core::mem::replace(&mut last, pressed) != pressed).then_some((t, pressed))
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                edges(1 - active),
                [(229, true), (254, false), (269, true), (299, false)]
            );
            let release = if visible {
                241
            } else if up == 340 {
                344
            } else {
                match delay {
                    0 => 249,
                    100 => 250,
                    _ => 261,
                }
            };
            assert_eq!(
                edges(active),
                [(204, true), (release, false), (404, true), (434, false)],
                "{active} {visible} {up} {delay} {reports:?}"
            );
        },
    );
}

#[test]
fn a_coprocessor_restart_keeps_the_cable_running() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for unplug in [244, 360] {
                session(
                    delay,
                    fragment,
                    |_| {},
                    |io, rig, poll| {
                        let mut reports = Vec::new();
                        for now in START_MS..550 {
                            let mut rows = [[0; 5]; 2];
                            if (200..280).contains(&now) || (450..480).contains(&now) {
                                rows[active] = DOWN[active];
                            }
                            if now == 240 {
                                restart(rig, active, now, true);
                            }
                            rig.tick(now, u8::from(now < unplug) << active, rows);
                            poll();
                            keyboard_reports(io, now, &mut reports);
                        }
                        assert_eq!(rig.hands[active].bus().opens, 2);
                        rig.connected(0);
                        assert_eq!(rig.hands[active].driver.half.lights().layer(), Some(0));
                        let (m, k) = if active == 0 { (1, 0) } else { (0, 8) };
                        let down = if delay == 350 && unplug == 360 {
                            456
                        } else {
                            454
                        };
                        assert_eq!(
                            reports,
                            [(204, m, k), (284, 0, 0), (down, m, k), (484, 0, 0)],
                            "{active} {delay} {unplug}"
                        );
                    },
                );
            }
        }
    }
}

#[test]
fn an_interrupted_read_recovers_while_idle_or_typing() {
    for active in 0..2 {
        for visible in [false, true] {
            for press in [241, 242, 243, 244, 245, 246, 400] {
                session(
                    350,
                    5,
                    |_| {},
                    |io, rig, poll| {
                        let mut reports = Vec::new();
                        for now in START_MS..480 {
                            if now == 216 {
                                interrupt_read(rig, active, now, 37);
                            }
                            if now == 240 {
                                assert!(rig.hands[active].bus().read_drained());
                                restart(rig, active, now, visible);
                            }
                            if now == 265 {
                                assert_eq!(rig.hands[active].bus().opens, 2);
                            }
                            let mut rows = [[0; 5]; 2];
                            if (press..press + 6).contains(&now) {
                                rows[active] = DOWN[active];
                            }
                            rig.tick(now, 0, rows);
                            poll();
                            keyboard_reports(io, now, &mut reports);
                        }
                        rig.connected(0);
                        let (m, k) = if active == 0 { (1, 0) } else { (0, 8) };
                        let [(down, mods, keys), (up, 0, 0)] = reports[..] else {
                            panic!("{active} {visible} {press} {reports:?}");
                        };
                        assert_eq!((mods, keys), (m, k));
                        assert!((press + 4..press + 36).contains(&down));
                        assert!((down + 1..=down + 6).contains(&up));
                    },
                );
            }
        }
    }
}

#[test]
fn an_idle_restart_carries_a_short_tap_through_the_handshake() {
    for active in 0..2 {
        for visible in [false, true] {
            session(
                350,
                5,
                |_| {},
                |io, rig, poll| {
                    let mut reports = Vec::new();
                    for now in START_MS..450 {
                        if now == 240 {
                            restart(rig, active, now, visible);
                        }
                        let mut rows = [[0; 5]; 2];
                        if (241..247).contains(&now) {
                            rows[active] = DOWN[active];
                        }
                        rig.tick(now, 0, rows);
                        poll();
                        keyboard_reports(io, now, &mut reports);
                    }
                    assert_eq!(reports.len(), 2, "{reports:?}");
                    assert!((247..270).contains(&reports[0].0));
                    assert!((reports[0].0 + 1..272).contains(&reports[1].0));
                    assert_eq!((reports[1].1, reports[1].2), (0, 0));
                    assert!(rig.hands[active].bus().probes <= 1);
                    assert_eq!(rig.hands[1 - active].bus().probes, 0);
                },
            );
        }
    }
}

#[test]
fn a_silent_restart_retries_a_lost_probe_only_once() {
    for active in 0..2 {
        for lost in [1, 2] {
            session(
                350,
                5,
                |_| {},
                |io, rig, poll| {
                    let mut reports = Vec::new();
                    for now in START_MS..650 {
                        if now == 240 {
                            restart(rig, active, now, false);
                            rig.hands[active].bus().drop_probes = lost;
                        }
                        let mut rows = [[0; 5]; 2];
                        if now == 400 {
                            assert_eq!(rig.hands[active].bus().probes, 2);
                        }
                        if (400..406).contains(&now) {
                            rows[active] = DOWN[active];
                        }
                        rig.tick(now, 0, rows);
                        poll();
                        keyboard_reports(io, now, &mut reports);
                    }
                    assert_eq!(rig.hands[active].bus().probes, lost + 1);
                    assert_eq!(rig.hands[1 - active].bus().probes, 0);
                    assert_eq!(rig.hands[active].driver.half.lights().layer(), Some(0));
                    assert_eq!(reports.len(), 2, "{reports:?}");
                    if lost == 1 {
                        assert_eq!(reports[0].0, 404);
                        assert_eq!(reports[1], (410, 0, 0));
                    } else {
                        assert!((406..423).contains(&reports[0].0));
                        assert!((reports[0].0 + 1..425).contains(&reports[1].0));
                        assert_eq!((reports[1].1, reports[1].2), (0, 0));
                    }
                },
            );
        }
    }
}

#[test]
fn cable_after_rf_restart_timeout_delivers_usb_press_and_release() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for reboot in [600, 700, 720] {
                session(
                    delay,
                    fragment,
                    |_| {},
                    |io, rig, poll| {
                        let mut reports = Vec::new();
                        for now in START_MS..900 {
                            if now == 200 {
                                restart(rig, active, now, true);
                                rig.hands[active].bus().silent_startup = true;
                            }
                            if now == 450 {
                                assert_eq!(
                                    rig.hands[active].driver.half.pipe(),
                                    Pipe::NeedsStartup
                                );
                            }
                            if now == 600 {
                                rig.connected(1 << active);
                            }
                            if now == reboot {
                                restart(rig, active, now, false);
                            }
                            let mut rows = [[0; 5]; 2];
                            if (520..560).contains(&now)
                                || (reboot == 720 && (702..712).contains(&now))
                                || (800..840).contains(&now)
                            {
                                rows[active] = DOWN[active];
                            }
                            rig.tick(now, u8::from((450..700).contains(&now)) << active, rows);
                            poll();
                            keyboard_reports(io, now, &mut reports);
                        }
                        rig.connected(0);
                        let (m, k) = if active == 0 { (1, 0) } else { (0, 8) };
                        assert_eq!(
                            reports,
                            [(524, m, k), (564, 0, 0), (804, m, k), (844, 0, 0)]
                        );
                    },
                );
            }
        }
    }
}

#[test]
fn radio_restart_holds_the_frame_only_until_recovery_or_deadline() {
    for active in 0..2 {
        for silent in [false, true] {
            session(350, 5, lighting::layers, |_, rig, poll| {
                let mut counts = (0, 0);
                for now in START_MS..500 {
                    if now == 205 {
                        rig.hands[active]
                            .driver
                            .matrix
                            .0
                            .strip
                            .as_mut()
                            .unwrap()
                            .refresh();
                    }
                    if now == 200 || (silent && now == 300) {
                        restart(rig, active, now, true);
                        rig.hands[active].bus().silent_startup = silent;
                    }
                    let mut rows = [[0; 5]; 2];
                    if !silent && (220..400).contains(&now) {
                        rows[1 - active][0] = 1;
                    }
                    rig.tick(now, 0, rows);
                    poll();
                    let regs = &rig.hands[active].driver.matrix.0.regs;
                    if now == 199 {
                        counts = (regs.frames.len(), regs.strips.len());
                        assert_eq!(regs.frames.last().unwrap()[2..6], [102, 0, 0, 0]);
                        assert_eq!(regs.strips.last().unwrap().1, [0x00200000; 53]);
                    }
                    if silent && (200..349).contains(&now) {
                        assert_eq!((regs.frames.len(), regs.strips.len()), counts);
                    }
                    if now == 370 {
                        let expected = if silent { [0; 4] } else { [0, 102, 0, 0] };
                        let glow = if silent { 0 } else { 0x20000000 };
                        assert_eq!(regs.frames.len(), counts.0 + 1);
                        assert_eq!(regs.strips.len(), counts.1 + 1);
                        assert_eq!(regs.frames.last().unwrap()[2..6], expected);
                        assert_eq!(regs.strips.last().unwrap().1, [glow; 53]);
                    }
                }
            });
        }
    }
}

#[test]
fn cold_probe_checks_identity_before_configuring_rf() {
    for side in SIDES {
        let mut half = Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]);
        for blank in [[0; 6], [255; 6]] {
            assert!(matches!(
                half.start_radio(0, 0, 200).unwrap().with_identity(blank),
                Err(dygma_protocol::Error::UnexpectedDevice)
            ));
        }
        let mut setup = half
            .start_radio(0, 0, 200)
            .unwrap()
            .with_identity(*b"ABCDEF")
            .unwrap();
        for (t, command, payload) in [(0, 1, &[1][..]), (1, 4, b"ABCDEX")] {
            assert_eq!(
                setup.advance(t, |frame| {
                    assert_eq!(frame.command, command);
                    true
                }),
                StartupState::WaitMs(200)
            );
            let result = setup.accept(
                t,
                Frame {
                    command: command | 0x8000,
                    payload,
                },
            );
            if command == 4 {
                assert_eq!(result, Err(dygma_protocol::Error::UnexpectedDevice));
            } else {
                result.unwrap();
            }
        }
        assert_eq!(setup.advance(201, |_| panic!()), StartupState::TimedOut);
        assert_eq!(setup.finish_or_wired().unwrap().pipe(), Pipe::NeedsStartup);
    }
}
