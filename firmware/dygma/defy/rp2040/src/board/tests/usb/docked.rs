use super::{faults::INJECTED, *};

const DOCKED: u32 = 1000;

/// Dock a half with a responsive radio. Returns the joins seen by the Neuron.
fn dock(i: usize, end: u32, mut each: impl FnMut(&mut Model, u32)) -> u8 {
    let mut half = Half::with_stored_address(SIDES[i], [0x78, 0x56, 0x34, 0x12]);
    let mut hand = Hand::boot(&mut half, 100, 11);
    let mut detector = idle::Detector::default();
    let mut storage = None;
    let mut session = super::super::dock::Session::new(&mut storage, 8, 200);
    hand.bus().docked = true;
    hand.driver.matrix.0.regs.floating = true;
    let mut seen = START_MS;
    let mut reports = Vec::new();
    for _ in 0..end * 2000 {
        let regs = &mut hand.driver.matrix.0.regs;
        if let Some(wake) = regs.bus.as_mut().unwrap().sleep.take() {
            let pulse = regs.irq.pulse.filter(|_| regs.irq.ready_enabled);
            let us = regs.us.get();
            let next = pulse.map_or(wake, |at| us.wrapping_add(interrupts::until(us, at)));
            if wake.wrapping_sub(us) > next.wrapping_sub(us) {
                regs.us.set(next);
            } else {
                regs.us.set(wake);
            }
        }
        let us = regs.us.get();
        let now = us.wrapping_sub(ORIGIN) / 1000;
        if now >= end {
            break;
        }
        while seen < now {
            seen += 1;
            if seen == DOCKED {
                regs.dock = Some(Default::default());
                regs.floating = false;
            }
            let bus = regs.bus.as_mut().unwrap();
            bus.rows = [0; 5];
            if [1700, 3000, end - 100]
                .iter()
                .any(|&at| (at..at + 40).contains(&seen))
            {
                bus.rows = DOWN[i];
            }
            bus.late(us, &mut regs.irq);
            each(regs, seen);
            if let Some(dock) = &mut regs.dock {
                dock.tick(seen);
            }
        }
        regs.peer.borrow_mut().now = now;
        regs.service();
        if let Some(dock) = &regs.dock {
            let down = dock.matrix().rows().iter().any(|&row| row != 0);
            if reports.last().map_or(down, |&(_, last)| last != down) {
                reports.push((now, down));
            }
        }
        hand.driver
            .auto_cycle(&mut hand.scheduler, &mut detector, &mut session)
            .or_else(|_| {
                if session.scanner.is_some() {
                    session.misses = 3;
                }
                hand.driver.recover(now)
            })
            .unwrap();
    }
    let expected = [1700, 3000, end - 100];
    assert_eq!(reports.len(), 6, "{reports:?}");
    for (edges, at) in reports.chunks(2).zip(expected) {
        assert!(
            edges[0].1 && (at..at + 20).contains(&edges[0].0),
            "{reports:?}"
        );
        assert!((at + 40..at + 60).contains(&edges[1].0), "{reports:?}");
    }
    let dock = hand.driver.matrix.0.regs.dock.as_ref().unwrap();
    dock.joins[i]
}

#[test]
fn a_clean_dock_joins_once() {
    for i in 0..2 {
        assert_eq!(dock(i, 6000, |_, _| ()), 1);
    }
}

#[test]
fn dock_reports_voltage_from_the_connected_half() {
    for i in 0..2 {
        let mv = [3972, 3984][i];
        dock(i, 6000, |regs, now| {
            regs.bus.as_mut().unwrap().voltage = Some(mv);
            if now == 5500 {
                let t = regs.dock.as_ref().unwrap().telemetry();
                assert_eq!(t.millivolts()[i], mv);
                assert_eq!(t.millivolts()[1 - i], 0);
            }
        });
    }
}

#[test]
fn late_battery_replies_never_end_a_docked_session() {
    for i in 0..2 {
        for delay in [250, 500, 900] {
            let joins = dock(i, 8000, |regs, _| {
                regs.bus.as_mut().unwrap().voltage_delay = delay * 1000;
            });
            assert_eq!(joins, 1, "{i} {delay}");
        }
    }
}

#[test]
fn one_radio_fault_never_ends_a_docked_session() {
    for i in 0..2 {
        for case in 0..INJECTED.len() + 2 {
            let joins = dock(i, 6000, |regs, now| {
                if now != 2000 {
                    return;
                }
                let us = regs.us.get();
                let bus = regs.bus.as_mut().unwrap();
                match INJECTED.get(case) {
                    Some((command, payload)) => bus.queue(us, &mut regs.irq, *command, payload),
                    None if case == INJECTED.len() => bus.corrupt(us, &mut regs.irq),
                    None => {
                        bus.bad_header = true;
                        regs.irq.pulse = Some(us);
                    }
                }
            });
            assert_eq!(joins, 1, "{i} {:x?}", INJECTED.get(case));
        }
    }
}

#[test]
fn a_busy_neuron_does_not_end_a_docked_session() {
    for i in 0..2 {
        for span in [5, 50, 200] {
            let joins = dock(i, 6000, |regs, now| {
                if now >= DOCKED && regs.selected.is_none() {
                    regs.floating = (2000..2000 + span).contains(&now);
                }
            });
            assert_eq!(joins, 1, "{i} {span}");
        }
    }
}

#[test]
fn a_silent_radio_leaves_the_local_half_docked() {
    for i in 0..2 {
        let joins = dock(i, 6000, |regs, now| {
            if now >= DOCKED - 5 {
                regs.bus.as_mut().unwrap().lose_replies = 1;
            }
        });
        assert_eq!(joins, 1);
    }
}

/// Solid colors travel with the mode. Layer colors need every earlier message.
#[test]
fn a_busy_neuron_never_loses_the_layer_colors() {
    let run = |i: usize, start: u32, span: u32| {
        let mut lit = (Vec::new(), Vec::new());
        let joins = dock(i, 4000, |regs, now| {
            if now == DOCKED {
                let state = &mut regs.peer.borrow_mut().display.state;
                for (n, value) in state.palette.iter_mut().enumerate() {
                    *value = 64 + n as u8;
                }
                for layer in 0..10 {
                    let colors = core::array::from_fn::<_, 178, _>(|n| ((n + layer) % 16) as u8);
                    state.colors.write(178 * layer, &colors).unwrap();
                }
                state.brightness = [255; 2];
                state.wireless = [255; 2];
            }
            if let Some(dock) = &mut regs.dock {
                dock.set_selector((now < 2500).then_some(
                    dygma_split_link::half_lighting::PairingLights {
                        paired: 1,
                        entering_code: false,
                        selected: None,
                        connected: None,
                    },
                ));
                if regs.selected.is_none() {
                    regs.floating = (start..start + span).contains(&now);
                }
            }
            if now == 2400 {
                // The slot menu lights keys only.
                assert_eq!(regs.strips.last().unwrap().1, [0; 53]);
                let keys = regs.frames.iter().rev().find(|f| f.len() > 100).unwrap();
                let lit = keys[2..].iter().filter(|&&v| v != 0).count();
                assert!((5..=20).contains(&lit), "{lit}");
            }
            if now >= 2600 && now % 100 == 0 {
                let state = &mut regs.peer.borrow_mut().display;
                state.set_layer((now / 100 % 10) as u8);
                lit.0.push(regs.strips.last().unwrap().1);
                lit.1
                    .push(regs.frames.iter().rev().find(|f| f.len() > 100).cloned());
            }
        });
        assert_eq!(joins, 1);
        lit
    };
    for i in 0..2 {
        let clean = run(i, 0, 0);
        assert!(clean.0.iter().flatten().all(|&led| led != 0));
        for start in 1001..1040 {
            for span in [2, 40] {
                assert!(run(i, start, span) == clean, "{i} {start} {span}");
            }
        }
    }
}

/// The right half reaches the Neuron only through this radio.
#[test]
fn a_radio_stuck_in_its_old_role_still_opens_the_remote_pipe() {
    for i in 0..2 {
        for (stuck, silent) in [(false, false), (true, false), (true, true)] {
            let mut opened = 0;
            dock(i, 6000, |regs, now| {
                let bus = regs.bus.as_mut().unwrap();
                if now == DOCKED {
                    bus.stuck = stuck;
                    bus.lose_restart = silent;
                    opened = bus.opens;
                }
                if now == 5000 {
                    assert_eq!(bus.opens, opened + 1, "{i} {stuck} {silent}");
                    assert_eq!(bus.resets, 1, "{i} {stuck} {silent}");
                }
            });
        }
    }
}

/// Restarting the radio for each refusal delays the other half.
#[test]
fn a_full_remote_queue_never_restarts_the_radio() {
    for i in 0..2 {
        let (mut writes, mut opens) = (0, None);
        dock(i, 6000, |regs, now| {
            let us = regs.us.get();
            let bus = regs.bus.as_mut().unwrap();
            if now > DOCKED && *opens.get_or_insert(bus.opens) < bus.opens {
                opens = Some(bus.opens);
                bus.queue(us, &mut regs.irq, 0x4012, &[2 - i as u8]);
            }
            bus.refuse_writes = (DOCKED..4000).contains(&now);
            if now == 4000 {
                writes = bus.remote_writes;
                assert!(writes > 50, "{writes}");
            }
            if now == 5000 {
                assert!(bus.remote_writes > writes);
                assert_eq!(bus.resets, 1);
            }
        });
    }
}
