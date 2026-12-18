use std::io::{self, BufRead};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Marker {
    Begin,
    Inject,
    One,
    Two,
    Armed,
    Packet,
    Finish,
    Success,
}

use Marker::*;

fn markers(mut input: impl BufRead) -> io::Result<Vec<(Marker, usize)>> {
    let mut line = Vec::new();
    let mut result = Vec::new();
    let mut previous = None;
    let mut index = 0;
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
        let marker = match name {
            b"TWISPI1" => Some(One),
            b"GPIOTE" => Some(Two),
            _ if name.ends_with(b"focus_replay5begin") => Some(Begin),
            _ if name.ends_with(b"focus_replay6inject") => Some(Inject),
            _ if name.ends_with(b"focus_replay5armed") => Some(Armed),
            _ if name.ends_with(b"focus_replay6packet") => Some(Packet),
            _ if name.ends_with(b"focus_replay6finish") => Some(Finish),
            _ if name.ends_with(b"focus_replay7success") => Some(Success),
            _ => None,
        };
        if let Some(m) = marker
            && marker != previous
        {
            result.push((m, index));
        }
        previous = marker;
    }
    Ok(result)
}

fn main() -> io::Result<()> {
    let mut trace = markers(io::stdin().lock())?
        .into_iter()
        .skip_while(|&(m, _)| m == Armed)
        .peekable();
    let names = [
        "version",
        "macros",
        "keymap",
        "colormap",
        "superkeys",
        "theme",
        "combos",
        "palette",
    ];
    println!("case table direction polls first_in packets socket1 socket2 later2");
    for n in 1usize..=34 {
        assert_eq!(
            trace.next().map(|v| v.0),
            Some(Begin),
            "missing request {n}"
        );
        let (mut polls, mut first, mut packets, mut one, mut two, mut tail) = (0, 0, 0, 0, 0, 0);
        while let Some((Inject, start)) = trace.next_if(|v| v.0 == Inject) {
            polls += 1;
            let mut expect = |marker| {
                let (m, i) = trace.next().expect("truncated poll");
                assert_eq!(m, marker, "request {n}, poll {polls}");
                i - start
            };
            expect(One);
            expect(Two);
            one = one.max(expect(Armed));
            let second = expect(Armed);
            two = two.max(second);
            if packets > 0 {
                tail = tail.max(second);
            }
            if trace.next_if(|v| v.0 == Packet).is_some() {
                if packets == 0 {
                    first = polls;
                }
                packets += 1;
            }
        }
        assert!(packets > 0);
        assert_eq!(trace.next().map(|v| v.0), Some(Finish));
        let idx = (n - 1) % 15;
        let (name, write) = if n > 30 {
            ("populated", n % 2 == 1)
        } else {
            (names[idx.div_ceil(2)], idx % 2 == 1)
        };
        let direction = if write { "write" } else { "read" };
        println!("{n} {name} {direction} {polls} {first} {packets} {one} {two} {tail}");
    }
    assert_eq!(
        trace.next().map(|v| v.0),
        Some(Success),
        "missing success marker"
    );
    assert!(trace.next().is_none());
    Ok(())
}
