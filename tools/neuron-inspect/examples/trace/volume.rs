use super::{Marker, Marker::*};

type Event = (Marker, usize);
type Pair = [usize; 2];

#[derive(Clone, Copy)]
enum Arrival {
    Paired,
    Before(usize),
    After(usize),
}

struct Run {
    requests: Vec<usize>,
    reads: Vec<usize>,
    waits: Vec<Pair>,
}

fn take(trace: &mut impl Iterator<Item = Event>, expected: Marker) -> usize {
    let (actual, index) = trace.next().unwrap();
    assert_eq!(actual, expected, "instruction {index}");
    index
}

fn read_turn(trace: &mut impl Iterator<Item = Event>, arrival: Arrival, start: usize) -> Pair {
    let mut starts = [start; 2];
    match arrival {
        Arrival::Paired => {
            take(trace, One);
            take(trace, Two);
            take(trace, ReadData);
            take(trace, ReadGrant);
        }
        Arrival::Before(first) | Arrival::After(first) => {
            let irq = [One, Two];
            take(trace, irq[first]);
            take(trace, ReadData);
            if matches!(arrival, Arrival::After(_)) {
                take(trace, ReadGrant);
            }
            starts[1 - first] = take(trace, VolumeLate);
            take(trace, irq[1 - first]);
            if matches!(arrival, Arrival::Before(_)) {
                take(trace, ReadGrant);
            }
        }
    }
    [
        take(trace, Armed) - starts[0],
        take(trace, ArmedTwo) - starts[1],
    ]
}

fn run(trace: &mut (impl Iterator<Item = Event> + Clone), arrival: Arrival) -> Run {
    take(trace, Armed);
    take(trace, ArmedTwo);
    take(trace, Begin);
    let mut run = Run {
        requests: Vec::new(),
        reads: Vec::new(),
        waits: Vec::new(),
    };
    let mut turns = 0;
    let mut counts = [0; 35];
    loop {
        let (kind, start) = trace.next().unwrap();
        match kind {
            Finish => break,
            Packet => run.requests.push(turns),
            Inject => {
                turns += 1;
                let mut look = trace.clone();
                look.next();
                if look.take(2).any(|(kind, _)| kind == ReadData) {
                    counts[run.requests.len()] += 1;
                    run.reads.push(turns);
                    run.waits.push(read_turn(trace, arrival, start));
                } else {
                    for marker in [One, Two, Armed, ArmedTwo] {
                        take(trace, marker);
                    }
                }
            }
            _ => panic!("unexpected marker {kind:?} on turn {turns}"),
        }
    }
    assert_eq!(turns, 2390);
    assert_eq!(run.requests.len(), 34);
    assert_eq!(counts[..2], [0, 32]);
    assert_eq!(counts[2..34], [1; 32]);
    assert_eq!(counts[34], 65);
    run
}

fn report(name: &str, run: &Run, paired: &Run) {
    assert_eq!(run.requests, paired.requests);
    assert_eq!(run.reads, paired.reads);
    for (phase, range) in [
        ("erase", 0..32),
        ("body", 32..64),
        ("before_header", 64..96),
        ("header", 96..97),
        ("after_header", 97..129),
        ("all", 0..129),
    ] {
        for socket in 0..2 {
            let mut values = range
                .clone()
                .map(|i| run.waits[i][socket])
                .collect::<Vec<_>>();
            values.sort_unstable();
            let peak = range.clone().max_by_key(|&i| run.waits[i][socket]).unwrap();
            let delta = |i: usize| run.waits[i][socket] as isize - paired.waits[i][socket] as isize;
            println!(
                "{name} {phase} socket={} p95={} max={} turn={} delta={:+}..{:+}",
                socket + 1,
                values[(values.len() * 95).div_ceil(100) - 1],
                values.last().unwrap(),
                run.reads[peak],
                range.clone().map(delta).min().unwrap(),
                range.clone().map(delta).max().unwrap()
            );
        }
    }
}

pub(super) fn analyse(trace: Vec<Event>) {
    let mut trace = trace.iter().copied();
    let paired = run(&mut trace, Arrival::Paired);
    report("paired", &paired, &paired);
    for (name, arrival) in [
        ("before12", Arrival::Before(0)),
        ("before21", Arrival::Before(1)),
        ("after12", Arrival::After(0)),
        ("after21", Arrival::After(1)),
    ] {
        report(name, &run(&mut trace, arrival), &paired);
    }
    take(&mut trace, Success);
    assert_eq!(trace.next(), None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_socket_uses_its_own_injection_even_when_it_rearms_first() {
        let mut trace = [
            (Two, 3),
            (ReadData, 200),
            (VolumeLate, 206),
            (One, 210),
            (ReadGrant, 530),
            (Armed, 800),
            (ArmedTwo, 1200),
        ]
        .into_iter();
        assert_eq!(read_turn(&mut trace, Arrival::Before(1), 1), [594, 1199]);
    }

    #[test]
    fn arrival_after_the_poll_excludes_verification() {
        let mut trace = [
            (One, 3),
            (ReadData, 200),
            (ReadGrant, 530),
            (VolumeLate, 536),
            (Two, 540),
            (Armed, 800),
            (ArmedTwo, 1200),
        ]
        .into_iter();
        assert_eq!(read_turn(&mut trace, Arrival::After(0), 1), [799, 664]);
    }

    #[test]
    #[should_panic]
    fn reversed_rearm_markers_are_rejected() {
        let mut trace = [One, Two, ReadData, ReadGrant, ArmedTwo, Armed]
            .into_iter()
            .zip(0..);
        read_turn(&mut trace, Arrival::Paired, 0);
    }

    #[test]
    #[should_panic]
    fn delayed_interrupt_must_precede_the_end_of_the_measured_poll() {
        let mut trace = [One, ReadData, VolumeLate, ReadGrant, Two, Armed, ArmedTwo]
            .into_iter()
            .zip(0..);
        read_turn(&mut trace, Arrival::Before(0), 0);
    }
}
