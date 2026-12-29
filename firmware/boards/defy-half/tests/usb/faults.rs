use super::*;

pub(super) const INJECTED: [(u16, &[u8]); 12] = [
    (0x8021, &[0x3b, 0x10]),
    (0x8022, &[1]),
    (0x8025, &[2]),
    (0x4022, &[4]),
    (0x4025, &[0]),
    (0x8001, &[1]),
    (0x8002, &[0, 0]),
    (0x8004, &[0; 6]),
    (0x8005, &[0; 8]),
    (0x4001, &[1]),
    (0x4012, &[1]),
    (0x4055, &[]),
];

#[derive(Clone, Copy, Debug)]
pub(super) enum Fault {
    Frame(u16, &'static [u8]),
    Corrupt,
    Header,
}

fn inject(rig: &mut Rig<'_>, i: usize, now: u32, fault: Fault) {
    let regs = &mut rig.hands[i].driver.matrix.0.regs;
    let bus = regs.bus.as_mut().unwrap();
    let us = ORIGIN.wrapping_add(now * 1000);
    match fault {
        Fault::Frame(command, payload) => bus.queue(us, &mut regs.irq, command, payload),
        Fault::Corrupt => bus.corrupt(us, &mut regs.irq),
        Fault::Header => {
            bus.bad_header = true;
            regs.irq.pulse = Some(us);
        }
    }
}

fn detect(rig: &mut Rig<'_>) {
    for hand in &mut rig.hands {
        hand.detector = Some(idle::Detector::default());
    }
}

fn typed(i: usize, reports: &[(u32, u8, u8)], start: u32) {
    let expected = if i == 0 { (1, 0) } else { (0, 8) };
    let &[(press, m, k), (release, 0, 0)] = reports else {
        panic!("{start} {reports:?}");
    };
    assert_eq!((m, k), expected);
    assert!((start..start + 20).contains(&press), "{reports:?}");
    assert!((start + 40..start + 60).contains(&release), "{reports:?}");
}

fn run(
    i: usize,
    end: u32,
    wired: impl Fn(u32) -> bool,
    taps: &[u32],
    mut each: impl FnMut(&mut Rig<'_>, u32),
) {
    session(
        100,
        11,
        |_| {},
        |io, rig, poll| {
            detect(rig);
            let mut reports = Vec::new();
            for now in START_MS..end {
                each(rig, now);
                let mut rows = [[0; 5]; 2];
                if taps.iter().any(|&at| (at..at + 40).contains(&now)) {
                    rows[i] = DOWN[i];
                }
                rig.tick(now, if wired(now) { 1 << i } else { 0 }, rows);
                poll();
                keyboard_reports(io, now, &mut reports);
            }
            assert_eq!(reports.len(), taps.len() * 2, "{reports:?}");
            for (reports, &at) in reports.chunks(2).zip(taps) {
                typed(i, reports, at);
            }
        },
    );
}

#[test]
fn one_radio_fault_never_stops_an_uncabled_half() {
    let frames = INJECTED.map(|(command, payload)| Fault::Frame(command, payload));
    for i in 0..2 {
        for fault in frames.into_iter().chain([Fault::Corrupt, Fault::Header]) {
            run(
                i,
                1700,
                |now| (200..700).contains(&now),
                &[850, 1600],
                |rig, now| {
                    if now == 1000 {
                        inject(rig, i, now, fault);
                    }
                    if now == 1599 {
                        assert_eq!(rig.hands[i].driver.half.pipe(), Pipe::Up, "{fault:?}");
                    }
                },
            );
        }
    }
}

#[test]
fn battery_replies_never_restart_the_radio() {
    for i in 0..2 {
        for (delay, charge) in [(250, 0), (500, 1), (700, 2), (900, 0), (0, 4)] {
            run(
                i,
                13_100,
                |now| (200..12_000).contains(&now),
                &[11_900, 13_000],
                |rig, now| {
                    let half = &mut rig.hands[i];
                    half.bus().voltage_delay = delay * 1000;
                    half.bus().charge = charge;
                    if now < 50 {
                        return;
                    }
                    assert_eq!((half.bus().opens, half.bus().disables), (1, 0));
                    assert_eq!(half.driver.half.pipe(), Pipe::Up, "{delay} {now}");
                },
            );
        }
    }
}

#[test]
fn exhausted_retries_leave_the_half_running_until_the_cable_changes() {
    for i in 0..2 {
        for wired in [false, true] {
            run(
                i,
                9_200,
                |now| (6000..8000).contains(&now) || (wired && (200..8000).contains(&now)),
                &[7500, 9100],
                |rig, now| {
                    if (1000..5000).contains(&now) && now % 100 == 0 {
                        inject(rig, i, now, Fault::Frame(0x4055, &[]));
                    }
                    let half = &mut rig.hands[i];
                    if now == 5900 {
                        assert_eq!(half.driver.half.pipe(), Pipe::NeedsStartup);
                    }
                    assert!(half.bus().opens <= 17);
                },
            );
        }
    }
}

#[test]
fn working_radio_renews_the_retries() {
    for i in 0..2 {
        let mut opens = 0;
        run(
            i,
            220_000,
            |_| false,
            &[219_100],
            |rig, now| {
                if now % 11_000 == 0 {
                    inject(rig, i, now, Fault::Corrupt);
                }
                opens = rig.hands[i].bus().opens;
            },
        );
        assert_eq!(opens, 20);
    }
}

#[test]
fn a_key_held_through_a_fault_is_released_once() {
    for i in 0..2 {
        for up in [1005, 1100, 1260, 1500] {
            session(
                100,
                11,
                |_| {},
                |io, rig, poll| {
                    detect(rig);
                    let mut reports = Vec::new();
                    for now in START_MS..2000 {
                        if now == 1000 {
                            inject(rig, i, now, Fault::Corrupt);
                        }
                        let mut rows = [[0; 5]; 2];
                        if (900..up).contains(&now) {
                            rows[i] = DOWN[i];
                        }
                        rig.tick(now, 0, rows);
                        poll();
                        keyboard_reports(io, now, &mut reports);
                    }
                    rig.connected(0);
                    let expected = if i == 0 { (1, 0) } else { (0, 8) };
                    let &[(_, m, k), (at, 0, 0)] = reports.as_slice() else {
                        panic!("{up} {reports:?}");
                    };
                    assert_eq!((m, k), expected);
                    assert!((up..up + 400).contains(&at), "{up} {reports:?}");
                },
            );
        }
    }
}

#[test]
fn unanswered_requests_reopen_the_radio_without_a_cable() {
    for i in 0..2 {
        for cable in [None, Some(1400)] {
            run(
                i,
                2700,
                |now| cable.is_some_and(|at| (at..2000).contains(&now)),
                &[2600],
                |rig, now| {
                    if now == 1000 {
                        let regs = &mut rig.hands[i].driver.matrix.0.regs;
                        let us = ORIGIN.wrapping_add(now * 1000);
                        let bus = regs.bus.as_mut().unwrap();
                        bus.lose_replies = 4;
                        bus.queue(us, &mut regs.irq, 0x4011, &[i as u8 + 1]);
                    }
                    if now == 2590 {
                        assert_eq!(rig.hands[i].driver.half.pipe(), Pipe::Up);
                    }
                },
            );
        }
    }
}

#[test]
fn lost_key_replies_release_the_key_and_reopen_the_radio() {
    for i in 0..2 {
        for lost in 1..=6 {
            session(
                100,
                11,
                |_| {},
                |io, rig, poll| {
                    detect(rig);
                    let mut reports = Vec::new();
                    for now in START_MS..4000 {
                        if now == 1000 {
                            rig.hands[i].bus().lose_replies = lost;
                        }
                        let mut rows = [[0; 5]; 2];
                        if [1000, 3900].iter().any(|&at| (at..at + 40).contains(&now)) {
                            rows[i] = DOWN[i];
                        }
                        rig.tick(now, 0, rows);
                        poll();
                        keyboard_reports(io, now, &mut reports);
                        if now == 3890 {
                            assert_eq!(rig.hands[i].driver.half.pipe(), Pipe::Up, "{lost}");
                            assert!(reports.is_empty() || reports.last().unwrap().1 == 0);
                            assert!(reports.is_empty() || reports.last().unwrap().2 == 0);
                            reports.clear();
                        }
                    }
                    typed(i, &reports, 3900);
                },
            );
        }
    }
}
