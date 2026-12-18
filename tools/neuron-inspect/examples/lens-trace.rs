use std::io::{self, BufRead};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Marker {
    Begin,
    Irq(usize),
    Arm(usize),
    Tick,
    Usb,
    Finish,
    Success,
}

use Marker::*;

fn marker(name: &[u8]) -> Option<Marker> {
    match name {
        b"TWISPI1" => Some(Irq(1)),
        b"GPIOTE" => Some(Irq(2)),
        b"SysTick" => Some(Tick),
        _ if name.ends_with(b"lens_replay5begin") => Some(Begin),
        _ if name.ends_with(b"7arm_one") => Some(Arm(1)),
        _ if name.ends_with(b"7arm_two") => Some(Arm(2)),
        _ if name.ends_with(b"8usb_poll") => Some(Usb),
        _ if name.ends_with(b"6finish") => Some(Finish),
        _ if name.ends_with(b"7success") => Some(Success),
        _ => None,
    }
}

#[derive(Default)]
struct Window {
    start: usize,
    arms: usize,
    events: Vec<(Marker, usize)>,
    enqueue: Vec<usize>,
}

impl Window {
    fn report(&self, case: usize, calibrate: bool) {
        let first = self.enqueue.first().copied().unwrap_or_default();
        let last = self.enqueue.last().copied().unwrap_or_default();
        if calibrate {
            println!("case {case} enqueue {first}..={last} {:?}", self.events);
            return;
        }
        let &[
            (Irq(lead), irq),
            (Arm(a), armed),
            (Tick, tick),
            (Arm(b), rearmed),
            (Usb, usb),
        ] = self.events.as_slice()
        else {
            panic!("case {case} unexpected markers {:?}", self.events);
        };
        assert_eq!((a, b), (lead, 3 - lead), "case {case} arm order");
        assert_eq!(lead, 1 + (case - 1) / 16, "case {case} lead");
        let phase = (case - 1) / 4 % 4;
        let point = ["control", "early", "middle", "late"][phase];
        assert!(
            armed < first && first < last && last < rearmed,
            "case {case} invalid enqueue span {first}..={last}"
        );
        if phase == 0 {
            assert!(
                last < tick && tick < rearmed,
                "case {case} control tick {tick} must follow enqueue"
            );
        } else {
            assert!(
                first < tick && tick < last && 3 * (tick - first) / (last - first) == phase - 1,
                "case {case} SysTick {tick} outside {point} third of enqueue {first}..={last}"
            );
        }
        let before = self.enqueue.partition_point(|&i| i < tick);
        let after = self.enqueue.len() - before;
        let lead_wait = armed - irq;
        let late_wait = rearmed - tick;
        let request = ["colour.write", "colour.read", "macro.write", "macro.read"][(case - 1) % 4];
        println!(
            "{case} {lead} {point} {request} {lead_wait} {late_wait} {usb} {first} {tick} {last} {before} {after}"
        );
    }
}

fn trace(mut input: impl BufRead, calibrate: bool) -> io::Result<()> {
    let mut line = Vec::new();
    let mut index = 0;
    let mut previous = None;
    let mut window: Option<Window> = None;
    let mut cases = 0;
    let mut success = false;
    if !calibrate {
        println!("case lead arrival request lead_wait late_wait usb first tick last before after");
    }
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
        if let Some(w) = &mut window
            && name.ends_with(b"4Lens7enqueue")
            && w.arms < 2
        {
            w.enqueue.push(index - w.start);
        }
        let current = marker(name);
        if current == previous {
            continue;
        }
        if current.is_some() || previous != Some(Tick) || name.ends_with(b"4Lens7enqueue") {
            previous = current;
        }
        let Some(m) = current else { continue };
        match m {
            Begin => {
                assert!(window.is_none() && !success);
                window = Some(Window {
                    start: index,
                    ..Window::default()
                });
            }
            Finish => {
                cases += 1;
                window
                    .take()
                    .expect("finish without begin")
                    .report(cases, calibrate);
            }
            Success => {
                assert!(window.is_none() && !success);
                success = true;
            }
            _ => {
                if let Some(w) = &mut window {
                    w.arms += usize::from(matches!(m, Arm(_)));
                    w.events.push((m, index - w.start));
                }
            }
        }
    }
    if calibrate {
        if let Some(w) = window {
            w.report(cases + 1, true);
        }
    } else {
        assert!(success, "missing success after {cases} cases");
        assert_eq!(cases, 32);
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let calibrate = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [flag] if flag == "--calibrate" => true,
        _ => panic!("usage: lens-trace [--calibrate]"),
    };
    trace(io::stdin().lock(), calibrate)
}
