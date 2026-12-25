use super::*;
use crate::coprocessor::spi::{Link, Transfer};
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
                    for ack in [KeyAck::Normal, KeyAck::DelayNext] {
                        check_restart(delay, fragment, active, visible, up, ack, None);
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
                    check_restart(
                        delay,
                        fragment,
                        active,
                        visible,
                        340,
                        KeyAck::Normal,
                        Some(cut),
                    );
                }
            }
        }
    }
}

#[test]
fn restart_after_a_partial_key_ack_preserves_shortcut_edges() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for visible in [true, false] {
                for up in [242, 340] {
                    for keep in 1..10 {
                        check_restart(
                            delay,
                            fragment,
                            active,
                            visible,
                            up,
                            KeyAck::Truncate(keep),
                            None,
                        );
                    }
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
    mut ack: KeyAck,
    cut: Option<usize>,
) {
    let pending = ack == KeyAck::DelayNext;
    let truncated = matches!(ack, KeyAck::Truncate(_));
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
                if now == 200 {
                    rig.hands[active].bus().key_ack = core::mem::take(&mut ack);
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
                    assert_eq!(
                        rig.hands[active].bus().key_ack,
                        if pending {
                            KeyAck::Pending
                        } else {
                            KeyAck::Normal
                        }
                    );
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
                let base = match delay {
                    0 => 249,
                    100 => 250,
                    _ => 261,
                };
                base + if truncated { 4 } else { 0 }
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
                        assert_eq!(
                            reports,
                            [(204, m, k), (284, 0, 0), (454, m, k), (484, 0, 0)],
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
            let mut setup = half.start_radio(0, 0, 200).unwrap();
            for (t, command, payload) in [(0, 1, &[1][..]), (1, 4, &blank)] {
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
}

#[test]
fn only_requested_identity_survives_an_incomplete_startup() {
    use dygma_protocol::Error;
    for side in SIDES {
        let mut half = Half::with_stored_address(side, [1, 2, 3, 4]);
        let mut setup = half.start_radio(0, 0, 200).unwrap();
        let identity = |payload| Frame {
            command: 0x8004,
            payload,
        };
        assert_eq!(
            setup.accept(0, identity(b"stray!")),
            Err(Error::UnexpectedCommand)
        );
        assert_eq!(
            setup.advance(0, |f| f.command == 1),
            StartupState::WaitMs(200)
        );
        setup
            .accept(
                0,
                Frame {
                    command: 0x8001,
                    payload: &[1],
                },
            )
            .unwrap();
        assert_eq!(
            setup.advance(1, |f| f.command == 4),
            StartupState::WaitMs(200)
        );
        assert_eq!(
            setup.accept(1, identity(b"short")),
            Err(Error::InvalidLength)
        );
        setup.accept(1, identity(b"device")).unwrap();
        assert_eq!(
            setup.advance(2, |f| f.command == 5),
            StartupState::WaitMs(200)
        );
        assert_eq!(setup.advance(202, |_| panic!()), StartupState::TimedOut);
        let mut radio = setup.finish_or_wired().unwrap();
        radio
            .receive(Frame {
                command: 0x4001,
                payload: &[],
            })
            .unwrap();
        radio.advance_setup(202, |f| f.command == 1);
        radio
            .receive(Frame {
                command: 0x8001,
                payload: &[1],
            })
            .unwrap();
        radio.advance_setup(203, |f| f.command == 4);
        assert_eq!(
            radio.receive(identity(b"other!")),
            Err(Error::UnexpectedDevice)
        );
        assert_eq!(radio.pipe(), Pipe::NeedsStartup);
    }
}

#[test]
fn warm_start_rejection_leaves_the_cable_available() {
    for side in SIDES {
        for (command, status) in [(0x12, 0x102u16), (0x217, 0x104), (0x13, 0x10b)] {
            let mut half = Half::with_stored_address(side, [1, 2, 3, 4]);
            let mut setup = half.start_radio(0, 0, 200).unwrap();
            for (request, payload) in [(1, &[1][..]), (4, b"ABCDEF"), (5, &[0; 8])] {
                assert_eq!(
                    setup.advance(0, |f| f.command == request),
                    StartupState::WaitMs(200)
                );
                setup
                    .accept(
                        0,
                        Frame {
                            command: request | 0x8000,
                            payload,
                        },
                    )
                    .unwrap();
            }
            if command != 0x13 {
                assert_eq!(
                    setup.advance(1, |f| f.command == 0x13),
                    StartupState::WaitMs(200)
                );
                setup
                    .accept(
                        1,
                        Frame {
                            command: 0x8002,
                            payload: if command == 0x12 { &[4, 1] } else { &[0, 0] },
                        },
                    )
                    .unwrap();
            }
            assert_eq!(
                setup.advance(2, |f| f.command == command),
                StartupState::WaitMs(200)
            );
            setup
                .accept(
                    2,
                    Frame {
                        command: 0x8002,
                        payload: &status.to_le_bytes(),
                    },
                )
                .unwrap();
            assert_eq!(
                setup.advance(3, |_| panic!()),
                StartupState::Rejected(status)
            );
            let mut radio = setup.finish_or_wired().unwrap();
            assert_eq!(radio.pipe(), Pipe::NeedsStartup);
            assert_eq!(radio.cable().rf_address().unwrap().bytes(), &[1, 2, 3, 4]);
            assert!(radio.cable().radio_unavailable);
        }
    }
}

#[test]
fn restart_during_voltage_query_recovers_on_radio_and_cable() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for wired in [false, true] {
                check_voltage_restart(delay, fragment, active, wired);
            }
        }
    }
}

fn check_voltage_restart(delay: u32, fragment: usize, active: usize, wired: bool) {
    session(
        delay,
        fragment,
        |_| {},
        |io, rig, poll| {
            let mut reports = Vec::new();
            let mut reset = None;
            for now in START_MS..2900 {
                if now == 500 {
                    let t = rig.events.registration_telemetry();
                    assert_eq!([t.left.level, t.right.level], [Some(64); 2]);
                    rig.hands[active].bus().restart_on_voltage = Some(3800);
                }
                let mask = if wired && (600..1800).contains(&now) {
                    1 << active
                } else {
                    0
                };
                let mut rows = [[0; 5]; 2];
                if (1400..1420).contains(&now) || (2300..2320).contains(&now) {
                    rows[active] = DOWN[active];
                }
                if now >= 2600 {
                    loss::outage(&mut rig.hands[active], now, 2600);
                }
                rig.tick(now, mask, rows);
                if reset.is_none() && rig.hands[active].bus().voltage.is_some() {
                    reset = Some(now);
                    rig.pair.pipe(SIDES[active]).set_online(false);
                }
                poll();
                keyboard_reports(io, now, &mut reports);
                if matches!(now, 1600 | 2500 | 2650 | 2850) {
                    if now != 2650 {
                        rig.connected(mask);
                    }
                    let t = rig.events.registration_telemetry();
                    let levels = [t.left.level, t.right.level];
                    assert_eq!(levels[1 - active], Some(64));
                    assert_eq!(
                        levels[active],
                        (now != 2650).then_some(40),
                        "{now} {delay} {active} {wired} {reset:?}"
                    );
                }
            }
            assert!(reset.is_some());
            let down = [(1, 0), (0, 8)][active];
            let edges: Vec<_> = reports.iter().map(|&(_, m, k)| (m, k)).collect();
            assert_eq!(edges, [down, (0, 0), down, (0, 0)], "{reports:?}");
            assert_eq!(rig.hands[active].bus().opens, 2);
        },
    );
}

#[test]
fn lost_level_after_cable_takeover_recovers_without_periodic_queries() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for losses in 0..=3 {
                for gap in [0, 260] {
                    check_level_retries(delay, fragment, active, losses, gap);
                }
            }
        }
    }
}

fn check_level_retries(delay: u32, fragment: usize, active: usize, losses: usize, gap: u32) {
    session(
        delay,
        fragment,
        |_| {},
        |io, rig, poll| {
            let mut reports = Vec::new();
            for now in START_MS..4500 + gap {
                if now == 500 {
                    rig.connected(1 << active);
                    let t = rig.events.registration_telemetry();
                    assert_eq!([t.left.level, t.right.level], [Some(64); 2]);
                    rig.hands[active].bus().drop_levels = losses;
                }
                delay_radio(&mut rig.hands[active], now, 500, gap);
                let elapsed = now.saturating_sub(gap);
                let mut rows = [[0; 5]; 2];
                if (605..625).contains(&elapsed) {
                    rows[active] = DOWN[active];
                }
                rig.tick(now, if now < 500 { 1 << active } else { 0 }, rows);
                if gap != 0 && now == 500 + gap - 1 {
                    assert_eq!(rig.bridge.connected(PORTS[active]), None);
                    let t = rig.events.registration_telemetry();
                    assert_eq!([t.left.level, t.right.level][active], None);
                }
                poll();
                keyboard_reports(io, elapsed, &mut reports);
                if matches!(elapsed, 560 | 950 | 2000 | 4499) {
                    rig.connected(0);
                    let t = rig.events.registration_telemetry();
                    let levels = [t.left.level, t.right.level];
                    let attempts = match elapsed {
                        560 => 0,
                        950 => 1,
                        _ => 2,
                    };
                    assert_eq!(levels[1 - active], Some(64));
                    assert_eq!(
                        levels[active],
                        (losses <= attempts).then_some(64),
                        "t={now} hand={active} losses={losses} delay={delay} gap={gap}"
                    );
                }
            }
            let down = [(1, 0), (0, 8)][active];
            for ((at, modifier, key), (start, expected)) in
                reports.iter().zip([(605, down), (625, (0, 0))])
            {
                assert_eq!((*modifier, *key), expected);
                assert!((start..start + 20).contains(at), "{reports:?}");
            }
            assert_eq!(reports.len(), 2, "{reports:?}");
            let next = 4500 + gap;
            rig.hands[active].bus().drop_levels = 1;
            for now in next..next + 1600 {
                loss::outage(&mut rig.hands[active], now, next);
                rig.tick(now, 0, [[0; 5]; 2]);
                poll();
            }
            rig.connected(0);
            assert_eq!(rig.hands[active].bus().drop_levels, 0);
            let requests = &rig.hands[active].bus().level_requests;
            assert_eq!(requests.len(), losses.min(2));
            if let Some(first) = requests.first() {
                assert!(
                    (600_000..650_000)
                        .contains(&first.wrapping_sub(ORIGIN.wrapping_add(gap * 1000)))
                );
            }
            if let [first, second] = requests.as_slice() {
                assert!((1_000_000..1_050_000).contains(&second.wrapping_sub(*first)));
            }
            assert!(rig.hands[1 - active].bus().level_requests.is_empty());
        },
    );
}

#[test]
fn simultaneous_unplug_retries_each_battery_independently() {
    for (delay, fragment) in REPLIES {
        for gaps in [[0, 0], [0, 260], [260, 0], [260, 260]] {
            for losses in [[1, 2], [2, 1], [0, 3], [3, 0]] {
                check_both_levels(delay, fragment, gaps, losses);
            }
        }
    }
}

fn check_both_levels(delay: u32, fragment: usize, gaps: [u32; 2], losses: [usize; 2]) {
    session(
        delay,
        fragment,
        |_| {},
        |_, rig, poll| {
            for (base, losses) in [(0, losses), (3000, [losses[1], losses[0]])] {
                let start = base.max(START_MS);
                for now in start..base + 3000 {
                    if now == base + 500 {
                        rig.connected(3);
                        let t = rig.events.registration_telemetry();
                        assert_eq!([t.left.level, t.right.level], [Some(64); 2]);
                        for (hand, count) in rig.hands.iter_mut().zip(losses) {
                            hand.bus().level_requests.clear();
                            hand.bus().drop_levels = count;
                        }
                    }
                    for (hand, gap) in rig.hands.iter_mut().zip(gaps) {
                        delay_radio(hand, now, base + 500, gap);
                    }
                    rig.tick(now, if now < base + 500 { 3 } else { 0 }, [[0; 5]; 2]);
                    poll();
                }
                rig.connected(0);
                let t = rig.events.registration_telemetry();
                assert_eq!(
                    [t.left.level, t.right.level],
                    losses.map(|n| (n < 3).then_some(64)),
                    "{gaps:?} {losses:?} {delay}"
                );
                for (hand, count) in rig.hands.iter_mut().zip(losses) {
                    assert_eq!(hand.bus().level_requests.len(), count.min(2));
                }
            }
        },
    );
}

fn delay_radio(hand: &mut Hand<'_>, now: u32, unplug: u32, gap: u32) {
    if gap != 0 && (now == unplug || now == unplug + gap) {
        let regs = &mut hand.driver.matrix.0.regs;
        regs.bus.as_mut().unwrap().set_offline(
            now == unplug,
            ORIGIN.wrapping_add(now * 1000),
            &mut regs.irq,
        );
    }
}

#[test]
fn cold_rf_level_recovery_is_bounded_per_half() {
    for (delay, fragment) in REPLIES {
        for losses in [[0, 0], [1, 2], [2, 1], [3, 0], [0, 3]] {
            session(
                delay,
                fragment,
                |_| {},
                |io, rig, poll| {
                    let mut reports = Vec::new();
                    for (hand, count) in rig.hands.iter_mut().zip(losses) {
                        hand.bus().drop_levels = count;
                    }
                    for now in START_MS..4000 {
                        let mut rows = [[0; 5]; 2];
                        if (1050..1070).contains(&now) {
                            rows[0] = DOWN[0];
                        }
                        if (2050..2070).contains(&now) {
                            rows[1] = DOWN[1];
                        }
                        rig.tick(now, 0, rows);
                        poll();
                        keyboard_reports(io, now, &mut reports);
                    }
                    rig.connected(0);
                    assert_eq!(reports.len(), 4, "{reports:?}");
                    for ((at, modifier, key), (start, expected)) in reports.iter().zip([
                        (1050, (1, 0)),
                        (1070, (0, 0)),
                        (2050, (0, 8)),
                        (2070, (0, 0)),
                    ]) {
                        assert_eq!((*modifier, *key), expected);
                        assert!((start..start + 20).contains(at), "{reports:?}");
                    }
                    let t = rig.events.registration_telemetry();
                    assert_eq!(
                        [t.left.level, t.right.level],
                        losses.map(|count| (count < 3).then_some(64)),
                        "{delay} {losses:?}"
                    );
                    for (hand, count) in rig.hands.iter_mut().zip(losses) {
                        let requests = &hand.bus().level_requests;
                        assert_eq!(requests.len(), count.min(2));
                        if let Some(first) = requests.first() {
                            assert!((1_040_000..1_150_000).contains(&first.wrapping_sub(ORIGIN)));
                        }
                        if let [first, second] = requests.as_slice() {
                            assert!((1_000_000..1_050_000).contains(&second.wrapping_sub(*first)));
                        }
                    }
                },
            );
        }
    }
}

fn lose_two_replies(rig: &mut Rig<'_>, active: usize, now: u32) {
    let regs = &mut rig.hands[active].driver.matrix.0.regs;
    regs.bus
        .as_mut()
        .unwrap()
        .lose_read_and_sync(ORIGIN.wrapping_add(now * 1000), &mut regs.irq);
}

#[test]
fn retry_after_two_silent_queries_recovers_without_a_restart() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for lost in [false, true] {
                session(
                    delay,
                    fragment,
                    |_| {},
                    |io, rig, poll| {
                        let mut reports = Vec::new();
                        rig.hands[active].bus().drop_levels = 1;
                        for now in START_MS..1600 {
                            if now == 550 {
                                if lost {
                                    rig.hands[active].bus().version_reply =
                                        bus::VersionReply::Silent;
                                }
                                lose_two_replies(rig, active, now);
                            }
                            if now == 1200 {
                                assert_eq!(rig.hands[active].bus().level_requests.len(), 1);
                                assert_eq!(rig.hands[active].bus().versions, 2);
                                if lost {
                                    assert_eq!(
                                        rig.hands[active].driver.half.pipe(),
                                        Pipe::NeedsStartup
                                    );
                                    restart(rig, active, now, true);
                                } else {
                                    assert_eq!(rig.hands[active].driver.half.pipe(), Pipe::Up);
                                }
                            }
                            let mut rows = [[0; 5]; 2];
                            if (520..565).contains(&now) || (1400..1430).contains(&now) {
                                rows[active] = DOWN[active];
                            }
                            rig.tick(now, 0, rows);
                            poll();
                            keyboard_reports(io, now, &mut reports);
                        }
                        rig.connected(0);
                        let telemetry = rig.events.registration_telemetry();
                        assert_eq!([telemetry.left.level, telemetry.right.level], [Some(64); 2]);
                        assert_eq!(rig.hands[active].bus().opens, 1 + usize::from(lost));
                        assert_eq!(rig.hands[1 - active].bus().opens, 1);
                        let down = [(1, 0), (0, 8)][active];
                        assert_eq!(reports.len(), 4, "{reports:?}");
                        for ((at, m, k), (range, expected)) in reports.iter().zip([
                            (520..540, down),
                            (if lost { 659..661 } else { 651..655 }, (0, 0)),
                            (1400..1420, down),
                            (1430..1450, (0, 0)),
                        ]) {
                            assert_eq!((*m, *k), expected);
                            assert!(range.contains(at), "{reports:?}");
                        }
                    },
                );
            }
        }
    }
}

#[test]
fn cable_takes_over_during_the_last_radio_queries() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for (at, reply) in [
                (655, bus::VersionReply::Silent),
                (655, bus::VersionReply::Full),
                (
                    660,
                    bus::VersionReply::Backlog {
                        free: 0,
                        stale_status: true,
                    },
                ),
                (
                    674,
                    bus::VersionReply::Backlog {
                        free: 10,
                        stale_status: false,
                    },
                ),
            ] {
                session(
                    delay,
                    fragment,
                    |_| {},
                    |io, rig, poll| {
                        let mut reports = Vec::new();
                        for now in START_MS..900 {
                            if now == 550 {
                                rig.hands[active].bus().version_reply = reply;
                                lose_two_replies(rig, active, now);
                            }
                            if now == at {
                                assert_eq!(rig.hands[active].bus().versions, 2);
                                assert_eq!(rig.hands[active].driver.half.pipe(), Pipe::Up);
                            }
                            let mut rows = [[0; 5]; 2];
                            if (520..565).contains(&now) || (800..840).contains(&now) {
                                rows[active] = DOWN[active];
                            }
                            rig.tick(now, u8::from(now >= at) << active, rows);
                            poll();
                            keyboard_reports(io, now, &mut reports);
                        }
                        rig.connected(1 << active);
                        let (m, k) = [(1, 0), (0, 8)][active];
                        assert_eq!(reports.len(), 4, "{reports:?}");
                        assert_eq!(reports[0], (524, m, k));
                        assert_eq!((reports[1].1, reports[1].2), (0, 0));
                        assert_eq!(reports[2..], [(804, m, k), (844, 0, 0)]);
                    },
                );
            }
        }
    }
}

#[test]
fn both_radios_recover_twice_during_a_split_shortcut() {
    for (delay, fragment) in REPLIES {
        for saturated in [false, true] {
            session(
                delay,
                fragment,
                |_| {},
                |io, rig, poll| {
                    let mut reports = Vec::new();
                    for now in START_MS..1000 {
                        if matches!(now, 550 | 800) {
                            for active in 0..2 {
                                if saturated {
                                    rig.hands[active].bus().version_reply =
                                        bus::VersionReply::Backlog {
                                            free: if active == 0 { 0 } else { 10 },
                                            stale_status: active == 0,
                                        };
                                }
                                lose_two_replies(rig, active, now);
                            }
                        }
                        let mut rows = [[0; 5]; 2];
                        if (500..570).contains(&now) || (750..820).contains(&now) {
                            rows[0] = DOWN[0];
                        }
                        if (520..565).contains(&now) || (770..815).contains(&now) {
                            rows[1] = DOWN[1];
                        }
                        rig.tick(now, 0, rows);
                        poll();
                        keyboard_reports(io, now, &mut reports);
                    }
                    rig.connected(0);
                    for hand in &mut rig.hands {
                        assert_eq!(hand.bus().versions, 3);
                        assert_eq!(hand.bus().opens, 1);
                        assert_eq!(hand.bus().syncs, if saturated { 4 } else { 2 });
                        assert_eq!(hand.driver.half.pipe(), Pipe::Up);
                    }
                    assert_eq!(reports.len(), 8, "{reports:?}");
                    for (cycle, sequence) in reports.as_chunks::<4>().0.iter().enumerate() {
                        let base = 500 + cycle as u32 * 250;
                        assert_eq!(sequence[0], (base + 4, 1, 0));
                        assert_eq!(sequence[1], (base + 24, 1, 8));
                        let up = sequence[2].0;
                        let release = if saturated { 175..=178 } else { 151..=154 };
                        assert!(release.contains(&(up - base)), "{reports:?}");
                        assert_eq!(sequence[2..], [(up, 1, 0), (up, 0, 0)]);
                    }
                },
            );
        }
    }
}

#[test]
fn a_saturated_reply_queue_drains_before_retry() {
    for (delay, fragment) in REPLIES {
        for active in 0..2 {
            for free in 0..16 {
                for stale_status in [true, false] {
                    session(
                        delay,
                        fragment,
                        |_| {},
                        |io, rig, poll| {
                            let mut reports = Vec::new();
                            for now in START_MS..950 {
                                if now == 550 {
                                    rig.hands[active].bus().version_reply =
                                        bus::VersionReply::Backlog { free, stale_status };
                                    lose_two_replies(rig, active, now);
                                }
                                let mut rows = [[0; 5]; 2];
                                if (520..565).contains(&now) || (800..840).contains(&now) {
                                    rows[active] = DOWN[active];
                                }
                                rig.tick(now, 0, rows);
                                poll();
                                keyboard_reports(io, now, &mut reports);
                            }
                            let (m, k) = [(1, 0), (0, 8)][active];
                            assert_eq!(rig.hands[active].driver.half.pipe(), Pipe::Up);
                            let bus = rig.hands[active].bus();
                            assert_eq!((bus.opens, bus.syncs, bus.versions), (1, 2, 2));
                            assert_eq!(reports.len(), 4, "{reports:?}");
                            assert_eq!(reports[0], (524, m, k));
                            assert!((675..=686).contains(&reports[1].0));
                            assert_eq!((reports[1].1, reports[1].2), (0, 0));
                            assert_eq!(reports[2..], [(804, m, k), (844, 0, 0)]);
                        },
                    );
                }
            }
        }
    }
}

#[test]
fn a_radio_that_boots_late_without_an_event_is_asked_again() {
    for side in SIDES {
        let mut half = Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]);
        let mut setup = half.start_radio(0, 0, 200).unwrap();
        setup.advance(0, |_| true);
        assert_eq!(setup.advance(200, |_| panic!()), StartupState::TimedOut);
        let mut radio = setup.finish_or_wired().unwrap();
        radio.cable();
        let mut link = Link::default();
        let mut now = 200;
        for _ in 0..8 {
            assert_eq!(
                Cable::schedule_radio(&mut radio, now, &mut link),
                Ok(Some(250))
            );
            now += 250;
            Cable::schedule_radio(&mut radio, now, &mut link).unwrap();
            assert!(matches!(link.transfer(), Transfer::Header(_)));
            now += 200;
            Cable::schedule_radio(&mut radio, now, &mut link).unwrap();
            assert_eq!(radio.pipe(), Pipe::NeedsStartup);
        }
        for _ in 0..3 {
            now += 1000;
            assert_eq!(Cable::schedule_radio(&mut radio, now, &mut link), Ok(None));
        }
    }
}

#[test]
fn unexpected_radio_traffic_never_stops_the_cable() {
    for side in SIDES {
        for (command, payload) in [
            (0x4012, &[1][..]),
            (0x4013, &[2]),
            (0x8001, &[1]),
            (0x8002, &[0, 0]),
            (0x4001, &[1]),
            (0x4055, &[]),
        ] {
            let mut half = Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]);
            let mut setup = half.start_radio(0, 0, 200).unwrap();
            setup.advance(0, |_| true);
            setup.advance(200, |_| panic!());
            let mut radio = setup.finish_or_wired().unwrap();
            radio.cable();
            assert_eq!(
                Cable::radio_event(&mut radio, 210, Frame { command, payload }),
                Ok(()),
                "{command:x}"
            );
            assert_eq!(radio.pipe(), Pipe::NeedsStartup);
        }
    }
}

#[test]
fn an_untethered_half_opens_rf_after_a_late_radio_boot() {
    for (delay, fragment) in REPLIES {
        for side in SIDES {
            let mut half = Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]);
            let index = usize::from(side == Side::Right);
            let mut driver = Driver::new(Model::new(Default::default(), index != 0), 37).unwrap();
            driver.matrix.0.enable_strip(64).unwrap();
            let mut driver = driver.switch(|_| half.start_radio(0, 2, 200).unwrap());
            let regs = &mut driver.matrix.0.regs;
            let mut bus = Bus::new(index as u8 + 1, delay, fragment);
            bus.silent_startup = true;
            regs.bus = Some(bus);
            regs.us.set(ORIGIN - 1);
            let mut scheduler = driver.scheduler();
            let mut driver = driver.connect_rf(&mut scheduler).unwrap();
            assert_eq!(driver.half.pipe(), Pipe::NeedsStartup);
            driver.matrix.0.regs.bus.as_mut().unwrap().silent_startup = false;
            for _ in 0..20_000 {
                driver.cycle(&mut scheduler).unwrap();
                let regs = &mut driver.matrix.0.regs;
                let bus = regs.bus.as_mut().unwrap();
                if bus.opens == 1 {
                    break;
                }
                if let Some(alarm) = bus.sleep.take() {
                    let us = regs.us.get();
                    let mut wait = interrupts::until(us, alarm);
                    if regs.irq.ready_enabled
                        && let Some(pulse) = regs.irq.pulse
                    {
                        wait = wait.min(interrupts::until(us, pulse));
                    }
                    regs.us.set(us.wrapping_add(wait));
                }
            }
            assert_eq!(driver.matrix.0.regs.bus.as_ref().unwrap().opens, 1);
        }
    }
}

#[test]
fn setup_faults_without_a_cable_retry_a_bounded_number_of_times() {
    for side in SIDES {
        let mut half = Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]);
        let mut setup = half.start_radio(0, 0, 200).unwrap();
        setup.advance(0, |_| true);
        setup.advance(200, |_| panic!());
        let mut radio = setup.finish_or_wired().unwrap();
        let mut now = 200;
        let odd = || Frame {
            command: 0x4055,
            payload: &[],
        };
        for _ in 0..8 {
            assert_eq!(Cable::radio_event(&mut radio, now, odd()), Ok(()));
            assert_eq!(radio.retry_cold_start(now), Some(250));
            now += 250;
            assert_eq!(radio.retry_cold_start(now), Some(0));
            assert_eq!(radio.pipe(), Pipe::Restarted);
        }
        assert!(Cable::radio_event(&mut radio, now, odd()).is_err());
    }
}
