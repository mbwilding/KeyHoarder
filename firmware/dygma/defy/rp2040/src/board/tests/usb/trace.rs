use super::super::super::trace::Trace;
use super::*;

fn attach(rig: &mut Rig<'_>, i: usize) {
    for hand in &mut rig.hands {
        hand.detector = Some(idle::Detector::default());
    }
    let trace = Trace::new(&mut rig.hands[i].driver.matrix.0.regs);
    rig.hands[i].trace = Some(trace);
}

/// Middle of each reported step after the cable link returns.
fn levels(rig: &mut Rig<'_>, poll: &mut dyn FnMut(), i: usize, from: u32) -> [u8; 16] {
    let span = 1 << Trace::STEP;
    core::array::from_fn(|step| {
        let at = from + step as u32 * span;
        drive(rig, poll, at..at + span / 2, 1 << i);
        let t = rig.events.registration_telemetry();
        let level = [t.left, t.right][i].level.unwrap();
        drive(rig, poll, at + span / 2..at + span, 1 << i);
        level - 50 * (step as u8 & 1)
    })
}

fn drive(rig: &mut Rig<'_>, poll: &mut dyn FnMut(), span: core::ops::Range<u32>, mask: u8) {
    for now in span {
        rig.tick(now, mask, [[0; 5]; 2]);
        poll();
    }
}

#[test]
fn a_run_without_a_cable_is_reported_when_it_returns() {
    for i in 0..2 {
        session(
            100,
            11,
            |_| {},
            |_, rig, poll| {
                drive(rig, poll, START_MS..10_000, 0);
                let t = rig.events.registration_telemetry();
                let side = [t.left, t.right][i];
                let readings = (side.level, side.status);
                assert!(side.level.is_some() && side.status.is_some());
                attach(rig, i);
                drive(rig, poll, 10_000..10_700, 1 << i);
                drive(rig, poll, 10_700..14_000, 0);
                let seen = levels(rig, poll, i, 14_000);
                assert_eq!(seen[..14], [5, 13, 8, 0, 0, 0, 15, 9, 0, 0, 0, 0, 0, 0]);
                let quarters = seen[14] * 16 + seen[15];
                assert!((11..=13).contains(&quarters), "{quarters}");
                let end = 14_000 + (16 << Trace::STEP);
                drive(rig, poll, end..end + 6000, 1 << i);
                let t = rig.events.registration_telemetry();
                let side = [t.left, t.right][i];
                assert_eq!((side.level, side.status), readings);
            },
        );
    }
}

#[test]
fn the_first_radio_fault_is_named() {
    for i in 0..2 {
        session(
            100,
            11,
            |_| {},
            |_, rig, poll| {
                attach(rig, i);
                drive(rig, poll, START_MS..700, 1 << i);
                drive(rig, poll, 700..1500, 0);
                let regs = &mut rig.hands[i].driver.matrix.0.regs;
                let us = ORIGIN.wrapping_add(1_500_000);
                let bus = regs.bus.as_mut().unwrap();
                bus.queue(us, &mut regs.irq, 0x4055, &[]);
                drive(rig, poll, 1500..4000, 0);
                let seen = levels(rig, poll, i, 4000);
                assert_eq!(seen[2..4], [7, Error::UnexpectedCommand as u8 + 1]);
                assert_eq!(seen[8..12], [4, 0, 5, 5]);
            },
        );
    }
}

#[test]
fn a_driver_error_never_stops_the_half() {
    for i in 0..2 {
        for wired in [false, true] {
            session(
                100,
                11,
                |_| {},
                |io, rig, poll| {
                    attach(rig, i);
                    let mask = if wired { 1 << i } else { 0 };
                    drive(rig, poll, START_MS..1000, mask);
                    let mut reports = Vec::new();
                    keyboard_reports(io, 0, &mut reports);
                    reports.clear();
                    let driver = &mut rig.hands[i].driver;
                    driver.matrix.0.regs.dma_error = true;
                    driver.displayed = None;
                    for now in 1000..4000 {
                        if now == 1010 {
                            rig.hands[i].driver.matrix.0.regs.dma_error = false;
                        }
                        let mut rows = [[0; 5]; 2];
                        if (3000..3040).contains(&now) {
                            rows[i] = DOWN[i];
                        }
                        rig.tick(now, mask, rows);
                        poll();
                        keyboard_reports(io, now, &mut reports);
                    }
                    assert_eq!(reports.len(), 2, "{i} {wired} {reports:?}");
                    assert!((3000..3020).contains(&reports[0].0));
                    assert!((3040..3060).contains(&reports[1].0));
                },
            );
        }
    }
}

#[test]
fn a_record_survives_a_restart_but_not_a_power_loss() {
    let mut regs = Model::new(Default::default(), false);
    Trace::new(&mut regs).fail(&mut regs, Error::Truncated);
    let kept = regs.scratch;
    Trace::new(&mut regs);
    assert_eq!(regs.scratch[0] >> 8 & 15, 1);
    assert_eq!(regs.scratch[0] >> 12 & 15, 1);
    regs.scratch = [0; 2];
    Trace::new(&mut regs);
    assert_eq!(regs.scratch, [0x5d00_0000, 0]);
    assert_ne!(regs.scratch, kept);
}

fn types_wirelessly(prepare: impl Fn(&mut Model)) {
    for i in 0..2 {
        session(
            100,
            11,
            |_| {},
            |io, rig, poll| {
                attach(rig, i);
                drive(rig, poll, START_MS..700, 1 << i);
                prepare(&mut rig.hands[i].driver.matrix.0.regs);
                let mut reports = Vec::new();
                keyboard_reports(io, 0, &mut reports);
                reports.clear();
                for now in 700..14_000 {
                    let mut rows = [[0; 5]; 2];
                    if now >= 2000 && now % 1000 < 40 {
                        rows[i] = DOWN[i];
                    }
                    rig.tick(now, 0, rows);
                    poll();
                    keyboard_reports(io, now, &mut reports);
                }
                assert_eq!(reports.len(), 24, "{i} {reports:?}");
                assert!(
                    reports
                        .iter()
                        .enumerate()
                        .all(|(n, r)| (r.0 % 1000).saturating_sub(40 * (n as u32 & 1)) < 20),
                    "{i} {reports:?}"
                );
                let hand = &mut rig.hands[i];
                assert_eq!(hand.driver.half.progress() >> 20, 8);
                assert_eq!(hand.driver.half.first_fault, 0);
            },
        );
    }
}

#[test]
fn a_slow_scan_during_a_radio_transfer_is_not_a_fault() {
    types_wirelessly(|regs| regs.scan_us = 40);
}

#[test]
fn a_radio_still_rearming_is_asked_again() {
    for us in [30, 120, 400] {
        types_wirelessly(|regs| regs.radio_rearm_us = us);
    }
}

#[test]
fn a_docked_session_is_reported_in_place_of_the_last_run() {
    for i in 0..2 {
        session(
            100,
            11,
            |_| {},
            |_, rig, poll| {
                attach(rig, i);
                drive(rig, poll, START_MS..700, 0);
                rig.hands[i].trace.as_mut().unwrap().docked = Some((0x5e12_3407, 0x8021_0042));
                let seen = levels(rig, poll, i, 700);
                assert_eq!(seen, [5, 14, 1, 2, 3, 4, 0, 7, 8, 0, 2, 1, 0, 0, 4, 2]);
                drive(rig, poll, 66_300..66_400, 1 << i);
                assert!(rig.hands[i].trace.as_ref().unwrap().docked.is_none());
            },
        );
    }
}
