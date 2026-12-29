use super::*;

fn attach(rig: &mut Rig<'_>, i: usize) {
    for hand in &mut rig.hands {
        hand.detector = Some(idle::Detector::default());
    }
    rig.hands[i].contained = true;
}

fn drive(rig: &mut Rig<'_>, poll: &mut dyn FnMut(), span: core::ops::Range<u32>, mask: u8) {
    for now in span {
        rig.tick(now, mask, [[0; 5]; 2]);
        poll();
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
                let hand = &rig.hands[i];
                assert_eq!(hand.driver.half.retries, crate::radio::RETRIES);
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
