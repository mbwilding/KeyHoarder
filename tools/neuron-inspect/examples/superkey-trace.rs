use std::io::{self, BufRead};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Marker {
    Begin,
    One,
    Two,
    Inject,
    Hid,
    Tick,
    Finish,
    Success,
}

use Marker::*;

fn marker(name: &[u8]) -> Option<Marker> {
    Some(match name {
        b"mixed_begin" => Begin,
        b"mixed_one" => One,
        b"mixed_two" => Two,
        b"mixed_inject" => Inject,
        b"mixed_hid" => Hid,
        b"mixed_tick" => Tick,
        b"mixed_finish" => Finish,
        _ if name.ends_with(b"spis_replay7success") => Success,
        _ => return None,
    })
}

const LETTER_PHASES: usize = 5;
const RELEASE_PHASES: usize = 10;
const PER_SOCKET: usize = LETTER_PHASES + RELEASE_PHASES;
const CASES: usize = 2 * PER_SOCKET;

fn report(case: usize, events: &[(Marker, usize)]) {
    let swapped = case >= PER_SOCKET;
    let offset = case % PER_SOCKET;
    let release_first = offset >= LETTER_PHASES;
    let phase = 1 + if release_first {
        offset - LETTER_PHASES
    } else {
        offset
    };
    let usb_first = phase
        == if release_first {
            RELEASE_PHASES
        } else {
            LETTER_PHASES
        };
    let [
        (Begin, start),
        (One, one),
        (Two, two),
        (Inject, inject),
        x,
        y,
        z,
        (Hid, second),
        (Tick, tick),
        a,
        b,
        (Finish, _),
    ] = events
    else {
        panic!("case {}: {events:?}", case + 1);
    };
    let (confirm_one, confirm_two, first) = match (usb_first, *x, *y, *z) {
        (false, (One, one), (Two, two), (Hid, hid))
        | (true, (Hid, hid), (One, one), (Two, two)) => (one, two, hid),
        _ => panic!("wrong rearm order in case {}", case + 1),
    };
    let (last_tick, third) = match (release_first, *a, *b) {
        (false, (Tick, t), (Hid, h)) => (t, h),
        (true, (Hid, h), (Tick, _)) => (*tick, h),
        _ => panic!("wrong HID spacing in case {}", case + 1),
    };
    let left = if swapped { 2 } else { 1 };
    let order = if release_first { "release" } else { "letters" };
    print!("{} {left} {order} {phase}", case + 1);
    for delay in [
        one - start,
        two - start,
        inject - start,
        confirm_one - inject,
        confirm_two - inject,
        first - start,
        second - first,
        third - second,
        third - last_tick,
    ] {
        print!(" {delay}");
    }
    println!();
}

fn trace(mut input: impl BufRead) -> io::Result<()> {
    let mut line = Vec::new();
    let mut previous = None;
    let mut events = Vec::new();
    let mut index = 0;
    let mut cases = 0;
    let mut success = false;
    println!(
        "case left_socket first phase data1 data2 inject confirm1 confirm2 hid1 gap12 gap23 tick_to_hid3"
    );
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
        let current = marker(name);
        if current == previous {
            continue;
        }
        previous = current;
        let Some(m) = current else { continue };
        assert!(!success, "marker after success");
        match m {
            Success => {
                assert!(
                    events.is_empty() && cases == CASES,
                    "incomplete replay after {cases} cases"
                );
                success = true;
            }
            Hid if events.is_empty() => continue,
            _ => {
                events.push((m, index));
                if m == Finish {
                    report(cases, &events);
                    cases += 1;
                    events.clear();
                }
            }
        }
    }
    assert!(
        success,
        "missing success after {cases} cases, pending {events:?}"
    );
    Ok(())
}

fn main() -> io::Result<()> {
    trace(io::stdin().lock())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_orders_allow_multiple_instructions_per_marker() {
        let mut input = String::new();
        for i in 0..CASES {
            let end = if i % PER_SOCKET >= LETTER_PHASES {
                ["hid", "tick"]
            } else {
                ["tick", "hid"]
            };
            let middle = if [LETTER_PHASES, PER_SOCKET].contains(&(i % PER_SOCKET + 1)) {
                ["hid", "one", "two"]
            } else {
                ["one", "two", "hid"]
            };
            for name in [
                "begin", "one", "two", "inject", middle[0], middle[1], middle[2], "hid", "tick",
                end[0], end[1], "finish",
            ] {
                input.push_str(&format!(
                    "Trace mixed_{name}\nTrace mixed_{name}\nTrace other\n"
                ));
            }
        }
        input.push_str("Trace spis_replay7success\n");
        trace(input.as_bytes()).unwrap();
    }

    #[test]
    #[should_panic(expected = "case 1")]
    fn missing_second_rearm_is_rejected() {
        trace(b"Trace mixed_begin\nTrace mixed_one\nTrace mixed_finish\n".as_slice()).unwrap();
    }

    #[test]
    #[should_panic(expected = "missing success")]
    fn truncated_trace_is_rejected() {
        trace(b"Trace mixed_begin\n".as_slice()).unwrap();
    }
}
