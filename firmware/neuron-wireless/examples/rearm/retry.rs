use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Scenario {
    Quiet,
    Hold,
    Retry,
    Progress,
    Retain,
    Deadline,
    Overlap,
    Saturated,
    Repeat,
}

fn stale(index: usize) -> [u8; 30] {
    let mut keys = chord::report([16, 16], true);
    if index.is_multiple_of(2) {
        let group = index / 2;
        let mut taps = [0; 2];
        taps[group % 2] = if group == 79 { 62 } else { 126 };
        let extra = packet(taps);
        keys[2] |= extra[2];
        keys[3] |= extra[3];
    }
    keys
}

#[inline(never)]
pub(super) fn measure(
    case: usize,
    events: &Events,
    traffic: &Traffic,
    service: &mut impl FnMut(),
    usb: &mut impl FnMut(),
    expected: &[[u8; 2]],
) {
    use Scenario::*;
    let preserve = case >= 30;
    let writes = if case >= 42 { 1 + (case - 42) % 2 } else { 0 };
    let (budget, scenario) = if writes > 0 {
        (
            [256, 171][(case - 42) / 6],
            [Progress, Overlap, Repeat][(case - 42) % 6 / 2],
        )
    } else if preserve {
        (
            [256, 171][(case - 30) / 6],
            [Retry, Hold, Progress, Overlap, Saturated, Repeat][case % 6],
        )
    } else {
        (
            [256, 192, 171, 128, 64][case / 6],
            [Quiet, Hold, Retry, Progress, Retain, Deadline][case % 6],
        )
    };
    let retry = matches!(scenario, Retry | Progress | Overlap | Repeat);
    let capture = preserve.then(|| events.capture_with_progress(writes as u16));
    let scans = 511usize.div_ceil(budget);
    let baseline = traffic.keyboard_reports.get();
    let mut turns = 0;
    let mut attempts = 0;
    let mut resume = None;
    let committed = 'attempt: loop {
        attempts += 1;
        assert!(attempts <= 3);
        let mut recovery = pin!(events.replay_batched_expiry(budget, true, 8));
        for step in 0..=scans + 6 {
            time(1010 + turns);
            service();
            if attempts == 1 && step == scans + 1 && !matches!(scenario, Quiet | Deadline) {
                if scenario == Overlap {
                    input(0, 2, service);
                }
                input(
                    1,
                    match scenario {
                        Repeat => 1,
                        Saturated => 6,
                        _ => 2,
                    },
                    service,
                );
                if scenario != Hold {
                    input(1, 0, service);
                    assert_eq!(events.release_log(), (512, scenario == Saturated));
                }
            }
            if ((scenario == Progress || writes > 0) && attempts == 2 && step == 0)
                || (scenario == Deadline && turns == 7)
            {
                resume = Some(turns);
                traffic.blocked.set(false);
            }
            let bytes = traffic.output_len.get();
            expiry_begin();
            pair([&[2, 2]; 2]);
            let result = recovery
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()));
            usb();
            service();
            expiry_end();
            for base in BASE {
                assert_eq!(get(base + RELEASE), 1);
            }
            assert_eq!(traffic.output_len.get(), bytes + 64);
            turns += 1;
            if writes > 0
                && let Some(start) = resume
            {
                let accepted = (turns - start).min(writes);
                if result == Poll::Ready(true) {
                    assert_eq!(traffic.keyboard_reports.get(), baseline + writes + 1);
                    assert_eq!(
                        traffic.keyboard.get(),
                        if writes == 1 {
                            stale(1)
                        } else {
                            chord::report(expected[0], true)
                        }
                    );
                } else {
                    assert_eq!(traffic.keyboard_reports.get(), baseline + accepted);
                    assert_eq!(traffic.keyboard.get(), stale(accepted - 1));
                }
            } else if let Some(start) = resume.filter(|_| result != Poll::Ready(true)) {
                assert_eq!(traffic.keyboard_reports.get() - baseline, turns - start);
                assert_eq!(traffic.keyboard.get(), stale(turns - start - 1));
            } else {
                assert_eq!(traffic.keyboard_reports.get(), baseline);
            }
            if let Poll::Ready(ok) = result {
                if !ok && ((attempts == 1 && retry) || (attempts == 2 && writes > 0)) {
                    continue 'attempt;
                }
                break 'attempt ok;
            }
        }
        panic!("expiry did not finish");
    };
    drop(capture);
    assert_eq!(
        committed,
        writes > 0
            || matches!(scenario, Quiet | Hold | Retry | Overlap | Repeat)
            || (scenario == Deadline && scans <= 3)
    );
    assert_eq!(attempts, 1 + usize::from(retry) + usize::from(writes > 0));
    let resume = resume.unwrap_or(turns);
    traffic.blocked.set(false);
    let stale_count = if !committed {
        160
    } else if writes > 0 {
        2
    } else {
        0
    };
    let fresh: &[[u8; 2]] = match scenario {
        Hold | Progress | Retain => &[[0, 2], [0, 0]],
        Retry if preserve => &[[0, 2], [0, 0]],
        Repeat => &[[0, 1], [0, 0]],
        Overlap => &[[2, 0], [2, 2], [2, 0], [0, 0]],
        Saturated => &[[0, 6], [0, 0]],
        _ => &[],
    };
    let reports = stale_count + expected.len() + fresh.len();
    let mut first = (writes == 2).then_some(turns - 1);
    let mut tables = 0;
    for ms in turns..turns + 270 {
        time(1010 + ms);
        service();
        if traffic.output_len.get() == TABLE && traffic.keyboard_reports.get() - baseline < reports
        {
            assert_eq!(traffic.replies.get(), TABLE.div_ceil(64));
            tables += 1;
            traffic.output_len.set(0);
            traffic.replies.set(0);
            traffic.input.set(b"colormap.map\n");
        }
        let index = traffic.keyboard_reports.get() - baseline;
        usb();
        if traffic.keyboard_reports.get() != baseline + index {
            assert_eq!(traffic.keyboard_reports.get(), baseline + index + 1);
            assert!(index < reports);
            let keys = if index < stale_count {
                stale(index)
            } else if index < stale_count + expected.len() {
                first.get_or_insert(ms);
                chord::report(expected[index - stale_count], true)
            } else {
                if index == reports - 2 && matches!(scenario, Hold | Overlap) {
                    input(usize::from(scenario == Hold), 0, service);
                }
                let state = fresh[index - stale_count - expected.len()];
                if scenario == Repeat {
                    chord::report(state, true)
                } else {
                    packet(state)
                }
            };
            assert_eq!(traffic.keyboard.get(), keys);
        }
    }
    assert_eq!(traffic.keyboard_reports.get() - baseline, reports);
    assert_eq!(events.release_log(), (0, false));
    assert!(!traffic.keys_down.get());
    assert_eq!(traffic.output_len.get(), TABLE);
    assert_eq!(traffic.replies.get(), TABLE.div_ceil(64));
    assert!(traffic.input.get().is_empty());
    let first = first.unwrap();
    assert_eq!(
        first,
        if writes > 0 {
            turns - usize::from(writes == 2)
        } else {
            turns.max(resume + stale_count)
        }
    );
    print(format_args!(
        "retry {scenario:?} budget={budget} preserve={preserve} writes={writes} attempts={attempts} turns={turns} resume={resume} first={first} after={} reports={reports} tables={}",
        first - resume,
        tables + 1
    ));
}
