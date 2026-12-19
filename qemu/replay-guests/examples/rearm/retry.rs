use super::*;
use dygma_neuron_wireless::HidResume;

const RESUME_CASES: usize = 208 - 154;
const EARLY_CASES: usize = 232 - 154;
const CANCEL_CASES: usize = 256 - 154;
const SERVICE_CASES: usize = 268 - 154;
const STAGGER_CASES: usize = 274 - 154;
const POLL_CASES: usize = 294 - 154;
const POLL_RELOADS: [u32; 5] = [260, 345, 350, 358, 366];
const REPOLL_CASES: usize = POLL_CASES + 4 * POLL_RELOADS.len();
const CONDITIONAL_CASES: usize = REPOLL_CASES + 4 * POLL_RELOADS.len();
const WAKE_CASES: usize = CONDITIONAL_CASES + 4 * POLL_RELOADS.len();
const SCAN_CASES: usize = WAKE_CASES + 8;
const BOUNDARIES: usize = 2 * spis::SIGNALS_PER_BUS + 1;
const WAKE_CHECK_CASES: usize = SCAN_CASES + 4 * BOUNDARIES;
const AFTER_CHECK_CASES: usize = WAKE_CHECK_CASES + 4 * BOUNDARIES;
const USB_RELOAD: u32 = 320;
const REPORTS_PER_POLL: usize = 8;

#[derive(Clone, Copy, PartialEq)]
enum Arrival {
    BeforeUsb,
    BeforeService,
    AfterService,
    DuringUsb,
    DuringUsbAfterService,
    DuringService(u32),
    DuringScan(usize),
}

fn arrive(side: usize) {
    handoff::receive(side, &[2, 2], false);
    put(PEND, MASK[side]);
}

fn scan_with_arrival(late: usize, boundary: usize) -> bool {
    let mut index = 0;
    let pending = spis::scan_completions(|| {
        if index == boundary {
            arrive(late);
        }
        index += 1;
    });
    if boundary == BOUNDARIES - 1 {
        arrive(late);
    }
    pending
}

pub(super) fn mixed(case: usize) -> bool {
    (EARLY_CASES..CANCEL_CASES).contains(&case) && (case - EARLY_CASES) % 6 >= 4
}

pub(super) fn consecutive(case: usize) -> bool {
    if case >= CANCEL_CASES {
        return true;
    }
    if case >= EARLY_CASES {
        return matches!((case - EARLY_CASES) % 6, 2 | 3);
    }
    case >= RESUME_CASES && (case - RESUME_CASES) % 6 >= 3
}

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

fn stale(index: usize, consecutive: bool) -> [u8; 30] {
    let mut keys = chord::report([16, 16], true);
    if consecutive && index < 4 {
        let extra = packet([[126, 0], [126, 126], [0, 126], [0, 0]][index]);
        keys[2] |= extra[2];
        keys[3] |= extra[3];
    } else if index.is_multiple_of(2) {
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
    (mut output, mut replies): (usize, usize),
) {
    use Arrival::*;
    use Scenario::*;
    let stagger = case.checked_sub(STAGGER_CASES).map(|v| {
        let phase = if (SCAN_CASES..AFTER_CHECK_CASES).contains(&case) {
            DuringScan((case - SCAN_CASES) / 4 % BOUNDARIES)
        } else if case >= WAKE_CASES {
            [AfterService, DuringUsbAfterService][(case - WAKE_CASES) / 4 % 2]
        } else if case >= POLL_CASES {
            DuringService(POLL_RELOADS[(case - POLL_CASES) / 4 % POLL_RELOADS.len()])
        } else {
            [
                BeforeUsb,
                BeforeService,
                AfterService,
                DuringUsb,
                DuringUsbAfterService,
            ][v / 4]
        };
        (phase, v % 2)
    });
    let service_commit = stagger.map_or(case >= SERVICE_CASES, |(phase, _)| {
        !matches!(phase, BeforeUsb | DuringUsb)
    });
    let repoll = (REPOLL_CASES..CONDITIONAL_CASES).contains(&case);
    let conditional = case >= CONDITIONAL_CASES;
    let check_wake = (WAKE_CASES..SCAN_CASES).contains(&case) || case >= AFTER_CHECK_CASES;
    let wake_check = case >= WAKE_CHECK_CASES;
    let case = if stagger.is_some() {
        CANCEL_CASES + 6 + (case - STAGGER_CASES) / 2 % 2
    } else if service_commit {
        CANCEL_CASES + 4 + (case - SERVICE_CASES)
    } else {
        case
    };
    let cancel = case.checked_sub(CANCEL_CASES);
    let restart = cancel.is_some_and(|v| (4..10).contains(&v));
    let drain = cancel.is_some() && !restart;
    let pending = cancel.is_some_and(|v| v.is_multiple_of(2));
    let preserve = case >= 30;
    let variant = case.checked_sub(RESUME_CASES);
    let early = case.checked_sub(EARLY_CASES);
    let mixed = mixed(case);
    let policy = if cancel.is_some() {
        HidResume::EarlyRelease
    } else if let Some(v) = early {
        [HidResume::ReleaseOnly, HidResume::EarlyRelease][v % 2]
    } else {
        variant.map_or(HidResume::Immediate, |v| {
            [
                HidResume::Immediate,
                HidResume::AfterService,
                HidResume::ReleaseOnly,
            ][v % 3]
        })
    };
    let consecutive = consecutive(case);
    let writes = if variant.is_some() {
        2
    } else if case >= 42 {
        1 + (case - 42) % 2
    } else {
        0
    };
    let allowed = writes - usize::from((mixed || consecutive) && policy == HidResume::ReleaseOnly);
    let extended = consecutive && allowed == 2 && policy != HidResume::EarlyRelease;
    let deferred = policy != HidResume::Immediate;
    let (budget, scenario) = if let Some(v) = cancel {
        (
            171,
            [Progress, Overlap, Progress, Overlap, Repeat, Repeat][v / 2],
        )
    } else if let Some(v) = early.or(variant) {
        ([256, 171][v / 12], [Progress, Overlap][v / 6 % 2])
    } else if writes > 0 {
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
    let capture = preserve.then(|| events.capture_until_resume(writes as u16, policy));
    let scans = 511usize.div_ceil(budget);
    let baseline = traffic.keyboard_reports.get();
    let mut turns = 0;
    let mut attempts = 0;
    let mut repolled = false;
    let mut resume = None;
    let mut released = None;
    let release_index = if extended { 2 } else { 1 };
    let committed = 'attempt: loop {
        attempts += 1;
        assert!(attempts <= 3);
        let mut recovery = pin!(events.replay_batched_expiry(budget, true, REPORTS_PER_POLL));
        let commit_step =
            scans + expected.len().div_ceil(REPORTS_PER_POLL) + 1 + usize::from(pending);
        for step in 0..=scans + 6 + usize::from(restart && pending) {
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
            let prior = traffic.keyboard_reports.get() - baseline;
            if pending && prior == 1 {
                traffic.blocked.set(attempts == 2);
            }
            let bytes = traffic.output_len.get();
            expiry_begin();
            let split = stagger.filter(|_| attempts == 3 && step == commit_step);
            if let Some((_, first)) = split {
                arrive(first);
            } else {
                pair([&[2, 2]; 2]);
            }
            let result = if restart && prior == 1 && attempts == 3 {
                // Let the pending write settle before taking the next scan's epoch.
                Poll::Pending
            } else {
                recovery
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
            };
            if stagger.is_some() {
                assert_eq!(split.is_some(), result == Poll::Ready(true));
            }
            if let Some((phase, first)) = split {
                chord::commit_begin();
                if matches!(phase, BeforeUsb | BeforeService) {
                    arrive(1 - first);
                } else if let DuringService(reload) = phase {
                    chord::late_socket(1 - first, reload).enable_counter();
                }
            }
            if service_commit && result == Poll::Ready(true) {
                service();
                if check_wake || matches!(split, Some((DuringScan(_), _))) {
                    socket_wake::take();
                }
                let pending = match split {
                    Some((DuringScan(boundary), first)) => scan_with_arrival(1 - first, boundary),
                    _ => conditional && spis::completion_pending(),
                };
                repolled = repoll || pending || (wake_check && socket_wake::pending());
                if repolled {
                    service();
                }
                if let Some((_, first)) = split {
                    assert_eq!(get(BASE[first] + RELEASE), 1);
                } else {
                    for base in BASE {
                        assert_eq!(get(base + RELEASE), 1);
                    }
                }
            }
            let mut serviced = false;
            if let Some((phase, first)) = split {
                chord::commit_end();
                if check_wake {
                    assert!(!repolled);
                    assert!(!socket_wake::pending());
                }
                match phase {
                    DuringScan(boundary) => {
                        assert!(socket_wake::pending());
                        serviced = repolled;
                        assert_eq!(
                            serviced,
                            wake_check || boundary <= (1 - first) * spis::SIGNALS_PER_BUS
                        );
                    }
                    DuringService(_) => {
                        assert_eq!(get(BASE[1 - first] + END), 0);
                        serviced = get(BASE[1 - first] + RELEASE) == 1;
                        if repoll || conditional {
                            assert!(serviced);
                        }
                    }
                    AfterService => arrive(1 - first),
                    DuringUsb | DuringUsbAfterService => {
                        chord::late_socket(1 - first, USB_RELOAD).enable_counter();
                        assert_eq!(get(BASE[1 - first] + RELEASE), 1);
                    }
                    _ => {}
                }
            }
            usb();
            if split.is_some() && (check_wake || matches!(split, Some((DuringScan(_), _)))) {
                assert!(socket_wake::take());
                assert_eq!(spis::completion_pending(), !serviced);
            }
            if let Some((phase, first)) = split {
                assert_eq!(
                    get(BASE[1 - first] + RELEASE),
                    u32::from(phase == BeforeService || serviced)
                );
                assert_eq!(get(BASE[1 - first] + END), 0);
            }
            service();
            expiry_end();
            if conditional && split.is_some() {
                assert!(!spis::completion_pending());
            }
            for base in BASE {
                assert_eq!(get(base + RELEASE), 1);
            }
            traffic::check(traffic.output_len.get() - bytes);
            if prior == release_index && traffic.keyboard_reports.get() == baseline + prior + 1 {
                released = Some(turns);
            }
            turns += 1;
            if cancel.is_some() && prior == 1 && attempts == 2 {
                assert_eq!(
                    traffic.keyboard_reports.get() - baseline,
                    2 - usize::from(pending)
                );
                assert_eq!(traffic.keyboard.get(), stale(usize::from(!pending), false));
                if restart {
                    continue 'attempt;
                }
                break 'attempt false;
            }
            if writes > 0
                && let Some(start) = resume
            {
                let accepted = (turns - start).min(allowed);
                if result == Poll::Ready(true) && !deferred {
                    assert_eq!(traffic.keyboard_reports.get(), baseline + writes + 1);
                    assert_eq!(
                        traffic.keyboard.get(),
                        if writes == 1 || extended {
                            stale(writes, extended)
                        } else {
                            chord::report(expected[0], true)
                        }
                    );
                } else {
                    assert_eq!(traffic.keyboard_reports.get(), baseline + accepted);
                    let mut snapshot = stale(accepted - 1, extended);
                    if mixed && accepted == 1 {
                        snapshot[2] &= 0x70;
                        snapshot[3] = 0;
                    }
                    assert_eq!(traffic.keyboard.get(), snapshot);
                }
            } else if let Some(start) = resume.filter(|_| result != Poll::Ready(true)) {
                assert_eq!(traffic.keyboard_reports.get() - baseline, turns - start);
                assert_eq!(traffic.keyboard.get(), stale(turns - start - 1, false));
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
        !drain
            && (writes > 0
                || matches!(scenario, Quiet | Hold | Retry | Overlap | Repeat)
                || (scenario == Deadline && scans <= 3))
    );
    assert_eq!(
        attempts,
        1 + usize::from(retry) + usize::from(writes > 0 && !drain)
    );
    let resume = resume.unwrap_or(turns);
    traffic.blocked.set(false);
    let stale_count = if !committed {
        160
    } else if extended {
        4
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
    let mut first = (allowed == 2 && !extended && !deferred).then_some(turns - 1);
    let mut tables = 0;
    for ms in turns..turns + 270 {
        time(1010 + ms);
        service();
        if traffic::finished(traffic.replies.get())
            && traffic.keyboard_reports.get() - baseline < reports
        {
            assert_eq!(traffic.output_len.get() - output, TABLE);
            assert_eq!(traffic.replies.get() - replies, TABLE / 64);
            tables += 1;
            output = traffic.output_len.get();
            replies = traffic.replies.get();
            traffic::load(traffic::Script::colors());
        }
        let index = traffic.keyboard_reports.get() - baseline;
        let timed = variant.is_some() && (ms == turns || (drain && index < 5));
        let bytes = traffic.output_len.get();
        if timed {
            expiry_begin();
            pair([&[2, 2]; 2]);
        }
        usb();
        if timed {
            service();
            expiry_end();
            traffic::check(traffic.output_len.get() - bytes);
            for base in BASE {
                assert_eq!(get(base + RELEASE), 1);
            }
        }
        if traffic.keyboard_reports.get() != baseline + index {
            assert_eq!(traffic.keyboard_reports.get(), baseline + index + 1);
            assert!(index < reports);
            let keys = if index < stale_count {
                if index == release_index {
                    released = Some(ms);
                }
                if drain && index == 2 {
                    stale(1, false)
                } else {
                    stale(index, extended)
                }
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
    assert!(traffic::finished(traffic.replies.get()));
    assert_eq!(traffic.output_len.get() - output, TABLE);
    assert_eq!(traffic.replies.get() - replies, TABLE / 64);
    assert!(traffic.input.get().is_empty());
    let first = first.unwrap();
    assert_eq!(
        first,
        if drain {
            resume + stale_count + usize::from(pending)
        } else if writes > 0 {
            turns + usize::from(deferred) + 2 * usize::from(extended) - usize::from(allowed == 2)
        } else {
            turns.max(resume + stale_count)
        }
    );
    assert_eq!(released.is_some(), stale_count != 0);
    let held = released.map_or(0, |ms| ms - resume);
    if stale_count != 0 && !extended && allowed != 1 {
        assert_eq!(held, 1 + usize::from(pending));
    }
    print(format_args!(
        "retry {scenario:?} budget={budget} preserve={preserve} writes={writes} policy={policy:?} consecutive={consecutive} mixed={mixed} held={held} attempts={attempts} turns={turns} resume={resume} first={first} after={} reports={reports} tables={} repolled={repolled}",
        first - resume,
        tables + 1
    ));
}
