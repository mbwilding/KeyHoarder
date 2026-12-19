use super::{Marker, Marker::*};
use std::cmp::Ordering;

type Pair = [usize; 2];

#[derive(Debug, Default, PartialEq, Eq)]
struct Comparison {
    faster: usize,
    equal: usize,
    slower: usize,
    worst_increase: usize,
}

fn compare(combined: &[Pair], usb: &[Pair], storage: &[Pair], socket: usize) -> Comparison {
    assert_eq!(combined.len(), usb.len());
    assert_eq!(combined.len(), storage.len());
    let mut result = Comparison::default();
    for ((before, first), second) in combined.iter().zip(usb).zip(storage) {
        let split = first[socket].max(second[socket]);
        match split.cmp(&before[socket]) {
            Ordering::Less => result.faster += 1,
            Ordering::Equal => result.equal += 1,
            Ordering::Greater => {
                result.slower += 1;
                result.worst_increase = result.worst_increase.max(split - before[socket]);
            }
        }
    }
    result
}

struct Case {
    turns: Vec<Pair>,
    total: usize,
}

impl Case {
    fn report(&self, mode: &str, name: &str) {
        let mut peaks = [(0, 0); 2];
        for (turn, pair) in self.turns.iter().enumerate() {
            for (peak, &delay) in peaks.iter_mut().zip(pair) {
                if delay > peak.0 {
                    *peak = (delay, turn + 1);
                }
            }
        }
        println!(
            "{mode}{name} polls={} max={} / {} at {} / {} total={}",
            self.turns.len(),
            peaks[0].0,
            peaks[1].0,
            peaks[0].1,
            peaks[1].1,
            self.total
        );
    }
}

fn rearm(trace: &mut impl Iterator<Item = (Marker, usize)>, start: usize) -> Pair {
    for expected in [One, Two] {
        assert_eq!(trace.next().unwrap().0, expected);
    }
    core::array::from_fn(|_| {
        let (kind, index) = trace.next().unwrap();
        assert_eq!(kind, Armed);
        index - start
    })
}

fn read(trace: &mut impl Iterator<Item = (Marker, usize)>) -> Case {
    let (marker, begin) = trace.next().unwrap();
    assert_eq!(marker, Begin);
    let mut turns = Vec::new();
    loop {
        let (marker, start) = trace.next().unwrap();
        if marker == Finish {
            assert!(!turns.is_empty());
            return Case {
                turns,
                total: start - begin,
            };
        }
        assert_eq!(marker, Inject);
        turns.push(rearm(trace, start));
    }
}

pub(super) fn analyse(trace: Vec<(Marker, usize)>, usb: bool, stall: bool) {
    let mut trace = trace.into_iter();
    let mut run = |mode, names: &[&str]| {
        for _ in 0..2 {
            assert_eq!(trace.next().unwrap().0, Armed);
        }
        names
            .iter()
            .map(|name| {
                let case = read(&mut trace);
                case.report(mode, name);
                case
            })
            .collect::<Vec<_>>()
    };
    if usb {
        let names = ["idle", "macro read", "colour read", "colour upload"];
        let combined = run("combined ", &names);
        let first = run("split USB ", &names);
        let second = run("split storage ", &names);
        if stall {
            run("unblocked ", &names);
        }
        for (i, name) in names.iter().enumerate() {
            for socket in 0..2 {
                let result = compare(
                    &combined[i].turns,
                    &first[i].turns,
                    &second[i].turns,
                    socket,
                );
                println!(
                    "{name} socket {} faster={} equal={} slower={} worst_increase={}",
                    socket + 1,
                    result.faster,
                    result.equal,
                    result.slower,
                    result.worst_increase
                );
            }
        }
    } else {
        run("", &["idle", "unchanged", "brightness", "remap", "dense"]);
    }
    assert_eq!(trace.next().unwrap().0, Success);
    assert_eq!(trace.next(), None);
}

pub(super) fn wired(trace: Vec<(Marker, usize)>, split: bool, later: bool) {
    let mut trace = trace.into_iter();
    let mut run = |mode| {
        for _ in 0..2 {
            assert_eq!(trace.next().unwrap().0, Armed);
        }
        let case = read(&mut trace);
        assert_eq!(case.turns.len(), 490);
        case.report(mode, "wired journal");
        if let Ok(turns) = std::env::var("DEFY_SETTINGS_REPLIES") {
            for index in turns.split_ascii_whitespace() {
                let turn = index.parse::<usize>().unwrap();
                let [one, two] = case.turns[turn - 1];
                println!("{mode}queued reply turn={turn} wait={one} / {two}");
            }
        }
        for _ in 0..4 {
            assert_eq!(trace.next().unwrap().0, Armed);
        }
        let mut cases = vec![case];
        if later {
            let second = read(&mut trace);
            assert_eq!(second.turns.len(), 490);
            second.report(mode, "later edit");
            cases.push(second);
        }
        cases
    };
    let combined = run("combined ");
    if split {
        let usb = run("split USB ");
        let storage = run("split storage ");
        for (index, case) in combined.iter().enumerate() {
            for socket in 0..2 {
                let result = compare(
                    &case.turns,
                    &usb[index].turns,
                    &storage[index].turns,
                    socket,
                );
                println!(
                    "save {} socket {} faster={} equal={} slower={} worst_increase={}",
                    index + 1,
                    socket + 1,
                    result.faster,
                    result.equal,
                    result.slower,
                    result.worst_increase
                );
            }
        }
    }
    assert_eq!(trace.next().unwrap().0, Success);
    assert_eq!(trace.next(), None);
}

pub(super) fn journal(trace: Vec<(Marker, usize)>) {
    let mut trace = trace.into_iter();
    for names in [
        &[
            "prepare",
            "staging erase",
            "staging write and verify",
            "validate",
            "primary erase",
            "interrupted copy",
        ][..],
        &["recovery erase", "recovery write and verify"][..],
    ] {
        for _ in 0..2 {
            assert_eq!(trace.next().unwrap().0, Armed);
        }
        for name in names {
            read(&mut trace).report("", name);
        }
    }
    assert_eq!(trace.next().unwrap().0, Success);
    assert_eq!(trace.next(), None);
}

fn volume_run(
    trace: &mut impl Iterator<Item = (Marker, usize)>,
    requests: usize,
) -> (Vec<Pair>, Vec<usize>) {
    for expected in [Armed, Armed, Begin] {
        assert_eq!(trace.next().unwrap().0, expected);
    }
    let mut turns = Vec::new();
    let mut boundaries = Vec::new();
    loop {
        let (kind, start) = trace.next().unwrap();
        match kind {
            Finish => break,
            Packet => {
                assert!(turns.len() > boundaries.last().copied().unwrap_or(0));
                boundaries.push(turns.len());
            }
            Inject => turns.push(rearm(trace, start)),
            _ => panic!("unexpected volume marker {kind:?}"),
        }
    }
    assert_eq!(boundaries.len(), requests);
    (turns, boundaries)
}

struct VolumeRun {
    save: Vec<Pair>,
    baseline: Vec<Pair>,
    submitted: Vec<usize>,
}

fn volume_case(trace: &mut impl Iterator<Item = (Marker, usize)>) -> VolumeRun {
    let (save, submitted) = volume_run(trace, 34);
    let (baseline, _) = volume_run(trace, 0);
    assert_eq!(save.len(), baseline.len());
    assert_eq!(trace.next().unwrap().0, Success);
    VolumeRun {
        save,
        baseline,
        submitted,
    }
}

pub(super) fn volume(trace: Vec<(Marker, usize)>, comparison: bool) {
    let mut trace = trace.into_iter();
    let bytes = comparison.then(|| volume_case(&mut trace));
    let VolumeRun {
        save,
        baseline,
        submitted,
    } = volume_case(&mut trace);
    assert_eq!(trace.next(), None);
    if let Some(reference) = &bytes {
        assert_eq!(submitted, reference.submitted);
        assert_eq!(save.len(), reference.save.len());
        for (index, (a, b)) in baseline.iter().zip(&reference.baseline).enumerate() {
            assert_eq!(a, b, "unmatched USB control turn {}", index + 1);
        }
    }
    let report = |phase: &str, range: std::ops::Range<usize>| {
        for socket in 0..2 {
            let mut delays = range.clone().map(|i| save[i][socket]).collect::<Vec<_>>();
            delays.sort_unstable();
            if let Some(reference) = &bytes {
                let mut original = range
                    .clone()
                    .map(|i| reference.save[i][socket])
                    .collect::<Vec<_>>();
                original.sort_unstable();
                let change =
                    |i: usize| save[i][socket] as isize - reference.save[i][socket] as isize;
                let faster = range.clone().filter(|&i| change(i) < 0).count();
                let slower = range.clone().filter(|&i| change(i) > 0).count();
                let p95 = (original.len() * 95).div_ceil(100) - 1;
                let worst = range.clone().max_by_key(|&i| change(i)).unwrap();
                let total = range.clone().map(change).sum::<isize>();
                println!(
                    "{phase} socket={} bytes_max={} bytes_p95={} blocks_max={} blocks_p95={} faster={faster} equal={} slower={slower} worst_delta={:+} at={} total_delta={total:+}",
                    socket + 1,
                    original.last().unwrap(),
                    original[p95],
                    delays.last().unwrap(),
                    delays[p95],
                    range.len() - faster - slower,
                    change(worst),
                    worst + 1
                );
                continue;
            }
            let peak = range.clone().max_by_key(|&i| save[i][socket]).unwrap();
            let base = range.clone().map(|i| baseline[i][socket]).max().unwrap();
            let delta = |i: usize| save[i][socket] as isize - baseline[i][socket] as isize;
            let worst = range.clone().max_by_key(|&i| delta(i)).unwrap();
            println!(
                "{phase} socket={} turns={}..{} baseline_max={base} p50={} p95={} max={} at={} max_delta={:+} at={}",
                socket + 1,
                range.start + 1,
                range.end,
                delays[(delays.len() - 1) / 2],
                delays[(delays.len() * 95).div_ceil(100) - 1],
                save[peak][socket],
                peak + 1,
                delta(worst),
                worst + 1
            );
        }
    };
    report("prepare", 8..submitted[0]);
    report("erase", submitted[0]..submitted[1]);
    report("body", submitted[1]..submitted[33]);
    report("header", submitted[33]..save.len());
    report("overall", 8..save.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_ticket_follows_both_rearms() {
        let trace = [
            Armed, Armed, Begin, Inject, One, Two, Armed, Armed, Packet, Inject, One, Two, Armed,
            Armed, Finish,
        ];
        let (turns, boundaries) = volume_run(&mut trace.into_iter().zip(0..), 1);
        assert_eq!(turns, [[3, 4], [3, 4]]);
        assert_eq!(boundaries, [1]);
    }

    #[test]
    #[should_panic]
    fn reject_submission_inside_a_rearm_window() {
        let trace = [
            Armed, Armed, Begin, Inject, One, Two, Armed, Packet, Armed, Finish,
        ];
        volume_run(&mut trace.into_iter().zip(0..), 1);
    }

    #[test]
    fn compare_worst_phase_for_each_socket_on_matching_turns() {
        let before = [[30, 50], [40, 80], [60, 90]];
        let first = [[29, 48], [38, 80], [59, 91]];
        let second = [[28, 52], [40, 65], [63, 99]];
        assert_eq!(
            compare(&before, &first, &second, 0),
            Comparison {
                faster: 1,
                equal: 1,
                slower: 1,
                worst_increase: 3
            }
        );
        assert_eq!(
            compare(&before, &first, &second, 1),
            Comparison {
                faster: 0,
                equal: 1,
                slower: 2,
                worst_increase: 9
            }
        );
    }

    #[test]
    #[should_panic]
    fn missing_storage_turn_is_not_a_speedup() {
        compare(&[[10, 20]], &[[8, 10]], &[], 0);
    }

    #[test]
    #[should_panic]
    fn incomplete_pair_cannot_end_a_case() {
        read(
            &mut [
                (Begin, 0),
                (Inject, 1),
                (One, 2),
                (Two, 3),
                (Armed, 4),
                (Finish, 5),
            ]
            .into_iter(),
        );
    }
}
