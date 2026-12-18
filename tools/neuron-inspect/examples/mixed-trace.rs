#[path = "trace/timeline.rs"]
mod timeline;
use std::io::{self, BufRead};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Marker {
    Begin,
    KeySlot,
    Grant,
    Data,
    Other,
    Irq(usize),
    Tick,
    Arm(usize),
    Usb,
    UsbDone,
    TurnDone,
    Finish,
    Success,
}

use Marker::*;

fn marker(name: &[u8]) -> Option<Marker> {
    match name {
        b"TWISPI1" => Some(Irq(1)),
        b"GPIOTE" => Some(Irq(2)),
        b"SysTick" => Some(Tick),
        _ if name.ends_with(b"5begin") => Some(Begin),
        _ if name.ends_with(b"8key_slot") => Some(KeySlot),
        _ if name.ends_with(b"10read_grant") => Some(Grant),
        _ if name.ends_with(b"9read_data") => Some(Data),
        _ if name.ends_with(b"5other") => Some(Other),
        _ if name.ends_with(b"7arm_one") => Some(Arm(1)),
        _ if name.ends_with(b"7arm_two") => Some(Arm(2)),
        _ if name.ends_with(b"8usb_poll") => Some(Usb),
        _ if name.ends_with(b"8usb_done") => Some(UsbDone),
        _ if name.ends_with(b"9turn_done") => Some(TurnDone),
        _ if name.ends_with(b"6finish") => Some(Finish),
        _ if name.ends_with(b"7success") => Some(Success),
        _ => None,
    }
}

#[derive(Default)]
struct Peaks {
    pairs: usize,
    key: usize,
    light: usize,
    peak_turn: usize,
}

impl Peaks {
    fn record(&mut self, turn: usize, key: usize, light: usize) {
        self.pairs += 1;
        if key > self.key {
            self.key = key;
            self.peak_turn = turn;
        }
        self.light = self.light.max(light);
    }
}

fn trace(
    mut input: impl BufRead,
    calibrate: bool,
    profile: Option<(usize, usize)>,
) -> io::Result<()> {
    let mut line = Vec::new();
    let mut index = 0;
    let mut previous = None;
    let mut events = Vec::new();
    let mut active = false;
    let (mut case, mut turn) = (0, 0);
    let mut instructions = timeline::Timeline::default();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if !line.starts_with(b"Trace ") {
            continue;
        }
        index += 1;
        let name = line.trim_ascii_end().rsplit(|&b| b == b' ').next().unwrap();
        if profile == Some((case, turn)) {
            instructions.record(index, &line, name);
        }
        let current = marker(name);
        if current == previous {
            continue;
        }
        // SysTick returns from nested calls before the next marker.
        if previous != Some(Tick) || current.is_some() {
            previous = current;
        }
        let Some(m) = current else { continue };
        if matches!(m, Arm(_)) && !active {
            continue;
        }
        if m == Begin {
            active = true;
            case += 1;
            turn = 1;
        } else if m == TurnDone {
            turn += 1;
        } else if m == Finish {
            active = false;
            turn = 0;
        }
        if calibrate {
            print!("{m:?}@{index} ");
            if matches!(m, Begin | TurnDone | Finish | Success) {
                println!();
            }
        } else {
            events.push((m, index));
        }
    }
    if let Some((case, turn)) = profile {
        let window = analyse(&events, profile).expect("missing case or turn");
        instructions.print(case, turn, Some(window));
    } else if !calibrate {
        analyse(&events, None);
    }
    Ok(())
}

fn analyse(
    events: &[(Marker, usize)],
    profile: Option<(usize, usize)>,
) -> Option<std::ops::Range<usize>> {
    let mut trace = events.iter().copied().peekable();
    let mut case = 0;
    let mut window = None;
    if profile.is_none() {
        println!("case key_port timing request turns key_wait light_wait key_peak_turn");
    }
    for key in [1, 2] {
        let light = 3 - key;
        for (schedule, order) in [
            ("paired", [Irq(key), Arm(1), Arm(2), Usb, UsbDone]),
            ("during_light", [Tick, Arm(light), Arm(key), Usb, UsbDone]),
            ("before_usb", [Arm(light), Irq(key), Usb, UsbDone, Arm(key)]),
            ("during_usb", [Arm(light), Usb, Tick, UsbDone, Arm(key)]),
        ] {
            let mut overlaps = [0; 3];
            let mut global = 0;
            let mut expect_data = false;
            for (request, turns) in [
                ("colour.write", 170),
                ("colour.read", 85),
                ("macro.write", 259),
                ("macro.read", 130),
            ] {
                case += 1;
                assert_eq!(trace.next().map(|e| e.0), Some(Begin), "case {case}");
                let mut all = Peaks::default();
                let mut slots = [Peaks::default(), Peaks::default(), Peaks::default()];
                for turn in 1..=turns {
                    let slot = trace.next_if(|e| e.0 == KeySlot).is_some();
                    assert_eq!(slot, global % 5 == 3, "case {case} turn {turn} key slot");
                    global += 1;
                    let phase = match trace.next().map(|e| e.0) {
                        Some(Grant) => 0,
                        Some(Data) => 1,
                        Some(Other) => 2,
                        m => panic!("case {case} turn {turn} invalid lighting phase {m:?}"),
                    };
                    assert_eq!(
                        phase == 1,
                        expect_data,
                        "case {case} turn {turn} grant sequence"
                    );
                    expect_data = phase == 0;
                    let mut starts = [0; 2];
                    let mut waits = [0; 2];
                    for expected in std::iter::once(Irq(light)).chain(order).chain([TurnDone]) {
                        let Some((m, at)) = trace.next() else {
                            panic!("case {case} turn {turn} truncated before {expected:?}");
                        };
                        assert_eq!(m, expected, "case {case} turn {turn} schedule {schedule}");
                        match m {
                            Irq(port) => starts[port - 1] = at,
                            Tick => starts[key - 1] = at,
                            Arm(port) => waits[port - 1] = at - starts[port - 1],
                            _ => {}
                        }
                    }
                    all.record(turn, waits[key - 1], waits[light - 1]);
                    if profile == Some((case, turn)) {
                        let start = starts[key - 1];
                        window = Some(start..start + waits[key - 1]);
                    }
                    if slot {
                        slots[phase].record(turn, waits[key - 1], waits[light - 1]);
                        overlaps[phase] += 1;
                    }
                }
                assert_eq!(trace.next().map(|e| e.0), Some(Finish), "case {case}");
                if profile.is_some() {
                    continue;
                }
                println!(
                    "{case} {key} {schedule} {request} {turns} {} {} {}",
                    all.key, all.light, all.peak_turn
                );
                for (phase, peak) in ["grant", "data", "other"].into_iter().zip(slots) {
                    eprintln!(
                        "keys {case} {phase} pairs={} key_wait={} light_wait={} key_peak_turn={}",
                        peak.pairs, peak.key, peak.light, peak.peak_turn
                    );
                }
            }
            assert!(
                overlaps[0] > 0 && overlaps[1] > 0,
                "key port {key} {schedule} missing lighting overlap"
            );
        }
    }
    assert_eq!(trace.next().map(|e| e.0), Some(Success), "missing success");
    assert_eq!(trace.next(), None, "unexpected marker after success");
    window
}

fn main() -> io::Result<()> {
    let (calibrate, profile) = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => (false, None),
        [flag] if flag == "--calibrate" => (true, None),
        [flag, case, turn] if flag == "--timeline" => {
            let case = case.parse().expect("expected a case number");
            let turn = turn.parse().expect("expected a turn number");
            assert!(case > 0 && turn > 0);
            (false, Some((case, turn)))
        }
        _ => panic!("usage: mixed-trace [--calibrate | --timeline CASE TURN]"),
    };
    trace(io::stdin().lock(), calibrate, profile)
}
