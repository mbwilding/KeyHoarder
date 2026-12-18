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
        for expected in [One, Two] {
            assert_eq!(trace.next().unwrap().0, expected);
        }
        turns.push(core::array::from_fn(|_| {
            let (marker, index) = trace.next().unwrap();
            assert_eq!(marker, Armed);
            index - start
        }));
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

#[cfg(test)]
mod tests {
    use super::*;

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
