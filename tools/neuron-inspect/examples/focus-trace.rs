#[path = "trace/settings.rs"]
mod settings;
#[path = "trace/superkeys.rs"]
mod superkeys;
#[path = "trace/timeline.rs"]
mod timeline;
#[path = "trace/volume.rs"]
mod volume;
use std::collections::BTreeMap;
use std::io::{self, BufRead};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Marker {
    Begin,
    ReadGrant,
    ReadData,
    Other,
    Inject,
    ScanInject,
    Housekeeping,
    Usb,
    Receive(usize),
    DmaPoll,
    DmaDone,
    One,
    Two,
    Armed,
    ArmedTwo,
    VolumeLate,
    TurnDone,
    TapPress,
    TapRelease,
    HidSent,
    LensSent,
    Packet,
    Finish,
    Success,
}

use Marker::*;

const BINDING_CYCLES: usize = (170 + 85 + 259 + 130) / 28;

fn markers(
    mut input: impl BufRead,
    profile: Option<(usize, usize)>,
    chronological: bool,
    receive_pc: Option<u64>,
) -> io::Result<Vec<(Marker, usize)>> {
    let mut line = Vec::new();
    let mut result = Vec::new();
    let mut previous = None;
    let mut copy = superkeys::CopyTrace::default();
    let mut index = 0;
    let (mut case, mut poll, mut arms) = (0, 0, 0);
    let mut complete = false;
    let mut instructions = timeline::Timeline::default();
    let mut counts = BTreeMap::<Vec<u8>, usize>::new();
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
        if let Some(pc) = receive_pc
            && case % 4 == 3
            && arms == 0
            && let Some(length) = copy.observe(index, &line, name, pc)
        {
            result.push((Receive(length), index));
        }
        let marker = match name {
            _ if name.ends_with(b"focus_replay10read_grant") => Some(ReadGrant),
            _ if name.ends_with(b"focus_replay9read_data") => Some(ReadData),
            _ if name.ends_with(b"focus_replay5other") => Some(Other),
            _ if name.ends_with(b"focus_replay17housekeeping_done") => Some(Housekeeping),
            _ if name.ends_with(b"focus_replay8usb_poll") => Some(Usb),
            _ if name.ends_with(b"focus_replay11scan_inject") => Some(ScanInject),
            _ if name.ends_with(b"8dma_poll") => Some(DmaPoll),
            _ if name.ends_with(b"8dma_done") => Some(DmaDone),
            b"TWISPI1" => Some(One),
            b"GPIOTE" => Some(Two),
            _ if name.ends_with(b"focus_replay5begin") => Some(Begin),
            _ if name.ends_with(b"focus_replay6inject") => Some(Inject),
            _ if name.ends_with(b"focus_replay5armed") => Some(Armed),
            _ if name.ends_with(b"focus_replay9armed_two") => Some(ArmedTwo),
            _ if name.ends_with(b"focus_replay11volume_late") => Some(VolumeLate),
            _ if name.ends_with(b"9turn_done") => Some(TurnDone),
            _ if name.ends_with(b"6typing9tap_press") => Some(TapPress),
            _ if name.ends_with(b"6typing11tap_release") => Some(TapRelease),
            _ if name.ends_with(b"6typing8hid_sent") => Some(HidSent),
            _ if name.ends_with(b"9lens_sent") => Some(LensSent),
            _ if name.ends_with(b"focus_replay6packet") => Some(Packet),
            _ if name.ends_with(b"focus_replay6finish") => Some(Finish),
            _ if name.ends_with(b"focus_replay7success") => Some(Success),
            _ => None,
        };
        if let Some(m) = marker
            && marker != previous
        {
            result.push((m, index));
            match m {
                Begin => {
                    case += 1;
                    poll = 0;
                }
                Inject | ScanInject => {
                    poll += 1;
                    arms = 0;
                }
                Armed | ArmedTwo => {
                    arms += 1;
                    complete |= profile == Some((case, poll)) && arms == 2;
                }
                _ => {}
            }
        }
        if profile == Some((case, poll)) && arms < 2 {
            if chronological {
                instructions.record(index, &line, name);
            } else if let Some(n) = counts.get_mut(name) {
                *n += 1;
            } else {
                counts.insert(name.to_vec(), 1);
            }
        }
        previous = marker;
    }
    if let Some((case, poll)) = profile {
        assert!(complete, "missing or incomplete case {case} poll {poll}");
        if chronological {
            instructions.print(case, poll, None);
            return Ok(result);
        }
        let mut rows = counts.into_iter().collect::<Vec<_>>();
        rows.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        println!(
            "case {case} poll {poll} total {}",
            rows.iter().map(|r| r.1).sum::<usize>()
        );
        for (name, count) in rows {
            println!("{count:6} {}", String::from_utf8_lossy(&name));
        }
    }
    Ok(result)
}

#[derive(Default)]
struct LensTurns {
    count: usize,
    first: usize,
    last: usize,
    one: usize,
    two: usize,
    through_turn: usize,
    peak_poll: usize,
}

impl LensTurns {
    fn record(&mut self, poll: usize, one: usize, two: usize, done: usize) {
        if self.count == 0 {
            self.first = poll;
        }
        self.last = poll;
        self.count += 1;
        self.one = self.one.max(one);
        self.two = self.two.max(two);
        if done > self.through_turn {
            self.through_turn = done;
            self.peak_poll = poll;
        }
    }
}

fn settings_stack(mut input: impl BufRead, floor: u32, marker: &str) -> io::Result<()> {
    let top = 0x20020000;
    assert!((0x20009400..top).contains(&floor));
    let mut low = top;
    let mut line = String::new();
    let mut success = false;
    while input.read_line(&mut line)? != 0 {
        if line.starts_with("R12=") {
            let field = line.split_ascii_whitespace().nth(1).unwrap();
            let sp = u32::from_str_radix(field.strip_prefix("R13=").unwrap(), 16).unwrap();
            assert!((floor..=top).contains(&sp), "invalid SP {sp:#x}");
            low = low.min(sp);
        } else if line.starts_with("Trace ") && line.trim_end().ends_with(marker) {
            success = true;
        }
        line.clear();
    }
    assert!(success && low < top, "incomplete CPU trace");
    println!(
        "lowest SP {low:#x}, stack {} bytes, spare {} bytes",
        top - low,
        low - floor
    );
    Ok(())
}

fn combos(trace: Vec<(Marker, usize)>) {
    let mut events = trace
        .into_iter()
        .skip_while(|&(m, _)| m == Armed)
        .peekable();
    println!("fields paused polls socket1 socket2 peak_turn");
    let mut ready = [0; 289];
    for pause in [false, true] {
        for fields in 1..=289 {
            assert_eq!(events.next().map(|v| v.0), Some(Begin));
            let (mut one, mut two, mut polls, mut peak) = (0, 0, 0, 0);
            loop {
                polls += 1;
                let (kind, start) = events.next().expect("missing injection");
                assert_eq!(kind, Inject);
                let mut expect = |expected| {
                    let (m, at) = events.next().expect("incomplete socket service");
                    assert_eq!(m, expected);
                    at - start
                };
                expect(One);
                expect(Two);
                one = one.max(expect(Armed));
                let second = expect(Armed);
                if second > two {
                    two = second;
                    peak = polls;
                }
                if events.next_if(|v| v.0 == Packet).is_some() {
                    break;
                }
            }
            assert_eq!(events.next().map(|v| v.0), Some(Finish));
            if pause {
                assert_eq!(polls, ready[fields - 1] + 1, "paused upload {fields}");
            } else {
                ready[fields - 1] = polls;
            }
            println!("{fields} {} {polls} {one} {two} {peak}", usize::from(pause));
        }
    }
    assert_eq!(events.next().map(|v| v.0), Some(Success));
    assert!(events.next().is_none());
}

fn main() -> io::Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let profile = match args.as_slice() {
        [] => None,
        [flag] if flag == "--combos" => {
            combos(markers(io::stdin().lock(), None, false, None)?);
            return Ok(());
        }
        [flag]
            if matches!(
                flag.as_str(),
                "--settings" | "--settings-usb" | "--settings-stall"
            ) =>
        {
            settings::analyse(
                markers(io::stdin().lock(), None, false, None)?,
                flag != "--settings",
                flag == "--settings-stall",
            );
            return Ok(());
        }
        [flag, rest @ ..]
            if matches!(flag.as_str(), "--settings-wired" | "--settings-split")
                && (rest.is_empty() || rest == ["--later"]) =>
        {
            settings::wired(
                markers(io::stdin().lock(), None, false, None)?,
                flag == "--settings-split",
                !rest.is_empty(),
            );
            return Ok(());
        }
        [flag] if flag == "--stagger-volume" => {
            volume::analyse(markers(io::stdin().lock(), None, false, None)?);
            return Ok(());
        }
        [flag] if flag == "--settings-volume" || flag == "--compare-volume" => {
            settings::volume(
                markers(io::stdin().lock(), None, false, None)?,
                flag == "--compare-volume",
            );
            return Ok(());
        }
        [flag] if flag == "--settings-journal" => {
            settings::journal(markers(io::stdin().lock(), None, false, None)?);
            return Ok(());
        }
        [flag, floor] if flag == "--settings-stack" || flag == "--rf-stack" => {
            let marker = if flag == "--rf-stack" {
                "rf_replay7success"
            } else {
                "focus_replay7success"
            };
            return settings_stack(
                io::stdin().lock(),
                u32::from_str_radix(floor, 16).unwrap(),
                marker,
            );
        }
        [flag] if flag == "--superkeys" => {
            superkeys::analyse(
                markers(io::stdin().lock(), None, false, None)?,
                superkeys::Mode::Normal,
            );
            return Ok(());
        }
        [flag, wait, first] if flag == "--dma" => {
            let polls = wait.parse().unwrap();
            assert!(matches!(polls, 8 | 64));
            assert!(matches!(first.as_str(), "1" | "2"));
            superkeys::analyse(
                markers(io::stdin().lock(), None, false, None)?,
                superkeys::Mode::Dma {
                    polls,
                    reverse: first == "2",
                },
            );
            return Ok(());
        }
        [flag, addr] if flag == "--receive" => {
            let pc = u64::from_str_radix(addr.trim_start_matches("0x"), 16)
                .expect("expected a hex return address");
            superkeys::analyse(
                markers(io::stdin().lock(), None, false, Some(pc))?,
                superkeys::Mode::Receive,
            );
            return Ok(());
        }
        [flag, case, poll] if flag == "--profile" || flag == "--timeline" => {
            let case = case.parse().expect("expected a case number");
            let poll = poll.parse().expect("expected a poll number");
            assert!(case > 0 && poll > 0);
            Some((case, poll))
        }
        _ => {
            panic!(
                "usage: focus-trace [--combos | --settings | --settings-usb | --settings-stall | --settings-journal | --settings-volume | --stagger-volume | --compare-volume | --settings-wired [--later] | --settings-split [--later] | --settings-stack HEX_FLOOR | --rf-stack HEX_FLOOR | --profile CASE POLL | --timeline CASE POLL | --superkeys | --receive RETURN_PC | --dma POLLS FIRST_SOCKET]"
            )
        }
    };
    let trace = markers(
        io::stdin().lock(),
        profile,
        args.first().is_some_and(|f| f == "--timeline"),
        None,
    )?;
    if profile.is_some() {
        return Ok(());
    }
    let mut trace = trace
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
    println!("case table direction polls first_in packets socket1 socket2 later2 through_tick");
    let mut turn = 0;
    let mut scans = [[(0, 0, 0, 0); 3]; 2];
    let mut actions = [[(0, 0, 0, 0); 2]; 4];
    for n in 1usize..=178 {
        let lighting = (131..=146).contains(&n);
        let lens = n >= 147;
        let late = matches!(n, 67..=74 | 123..=130 | 139..=146 | 163..);
        let mut delivery = [LensTurns::default(), LensTurns::default()];
        let mut phases = [(0, 0, 0); 3];
        if n > 34 && (n - 35) % 4 == 0 {
            turn = 0;
            for _ in 0..2 {
                assert_eq!(trace.next().map(|v| v.0), Some(Armed));
            }
        }
        assert_eq!(
            trace.next().map(|v| v.0),
            Some(Begin),
            "missing request {n}"
        );
        let (mut polls, mut first, mut packets, mut one, mut two, mut tail) = (0, 0, 0, 0, 0, 0);
        let mut through_tick = 0;
        while trace.peek().is_some_and(|v| v.0 != Finish) {
            let phase = if lighting {
                match trace.next().unwrap().0 {
                    ReadGrant => Some(0),
                    ReadData => Some(1),
                    Other => Some(2),
                    unexpected => panic!("request {n} unexpected {unexpected:?}"),
                }
            } else {
                None
            };
            let (kind, start) = trace.next().expect("missing injection");
            assert!(matches!(kind, Inject | ScanInject));
            polls += 1;
            let mut expect = |marker| {
                let (m, i) = trace.next().expect("truncated poll");
                assert_eq!(m, marker, "request {n}, poll {polls}");
                i - start
            };
            expect(One);
            expect(Two);
            let tick = (35..=130).contains(&n) && !late && turn % 2 == (n - 35) / 4 % 2;
            let mid = (75..=90).contains(&n) && tick && turn >= 2;
            assert_eq!(kind == ScanInject, mid, "request {n} poll {polls}");
            let in_scan = tick && turn >= 2 && ((59..=66).contains(&n) || (83..=90).contains(&n));
            if late {
                expect(Usb);
            }
            if tick && !in_scan {
                through_tick = through_tick.max(expect(Housekeeping));
            }
            let first_arm = expect(Armed);
            let second = expect(Armed);
            if let Some(i) = phase {
                let (count, a, b) = &mut phases[i];
                *count += 1;
                *a = (*a).max(first_arm);
                *b = (*b).max(second);
            }
            if in_scan {
                through_tick = through_tick.max(expect(Housekeeping));
            }
            if mid {
                let usb = expect(Usb);
                let stats = &mut scans[usize::from(in_scan)][(turn / 2 - 1) % 3];
                stats.0 += 1;
                stats.1 = stats.1.max(first_arm);
                stats.2 = stats.2.max(second);
                stats.3 = stats.3.max(usb);
            } else if n > 34 && !late {
                let usb = expect(Usb);
                if n >= 91
                    && tick
                    && turn < 28 * BINDING_CYCLES
                    && matches!(turn % 28, 6 | 7 | 20 | 21)
                {
                    let slot = &mut actions[(n - 91) / 8][usize::from(turn % 28 >= 20)];
                    slot.0 += 1;
                    slot.1 = slot.1.max(first_arm);
                    slot.2 = slot.2.max(second);
                    slot.3 = slot.3.max(usb);
                }
            }
            if lens {
                let done = expect(TurnDone);
                let sent = trace.next_if(|v| v.0 == LensSent).is_some();
                delivery[usize::from(sent)].record(polls, first_arm, second, done);
            }
            turn += 1;
            one = one.max(first_arm);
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
        if lens {
            let arrival = if late { "late" } else { "early" };
            let (endpoint, reports) = [
                ("control", 0),
                ("ready", 24),
                ("paused", 24),
                ("overflow", 9),
            ][(n - 147) / 4 % 4];
            assert_eq!(delivery[1].count, reports, "request {n} HID reports");
            let table = ["colormap", "macros"][(n - 147) % 4 / 2];
            let direction = if n % 2 == 1 { "write" } else { "read" };
            println!(
                "{n} lens.{arrival}.{endpoint}.{table} {direction} {polls} {first} {packets} {one} {two} {tail} {through_tick}"
            );
            for (phase, turns) in ["other", "sent"].into_iter().zip(delivery) {
                eprintln!(
                    "lens {n} {phase} pairs={} first={} last={} socket1={} socket2={} through_turn={} peak_poll={}",
                    turns.count,
                    turns.first,
                    turns.last,
                    turns.one,
                    turns.two,
                    turns.through_turn,
                    turns.peak_poll
                );
            }
            continue;
        }
        if lighting {
            let arrival = if late { "late" } else { "early" };
            let paused = (n - 131) / 4 % 2 == 1;
            let endpoint = if paused { "paused" } else { "ready" };
            let table = ["colormap", "macros"][(n - 131) % 4 / 2];
            let direction = if n % 2 == 1 { "write" } else { "read" };
            println!(
                "{n} lighting.{arrival}.{endpoint}.{table} {direction} {polls} {first} {packets} {one} {two} {tail} {through_tick}"
            );
            for (phase, (count, a, b)) in ["grant", "data", "other"].into_iter().zip(phases) {
                assert!(count > 0, "missing {phase} in request {n}");
                eprintln!("lighting {n} {phase} pairs={count} socket1={a} socket2={b}");
            }
            continue;
        }
        let idx = (n - 1) % 15;
        let (name, write) = if n > 34 {
            let group = (n - 35) / 4;
            let workload = [
                "empty",
                "macro",
                "dense",
                "both",
                "late",
                "deferred",
                "serviced",
                "plain",
                "superkey",
                "combo",
                "combined",
                "combined-late",
            ][group / 2];
            let phase = ["grant", "data"][group % 2];
            let second_table = if n >= 91 { "macros" } else { "superkeys" };
            let table = ["colormap", second_table][(n - 35) % 4 / 2];
            let direction = if n % 2 == 1 { "write" } else { "read" };
            println!(
                "{n} {workload}.{phase}.{table} {direction} {polls} {first} {packets} {one} {two} {tail} {through_tick}"
            );
            continue;
        } else if n > 30 {
            ("populated", n % 2 == 1)
        } else {
            (names[idx.div_ceil(2)], idx % 2 == 1)
        };
        let direction = if write { "write" } else { "read" };
        println!(
            "{n} {name} {direction} {polls} {first} {packets} {one} {two} {tail} {through_tick}"
        );
    }
    assert_eq!(
        trace.next().map(|v| v.0),
        Some(Success),
        "missing success marker"
    );
    assert!(trace.next().is_none());
    for (mode, points) in ["deferred", "serviced"].into_iter().zip(scans) {
        for (point, (pairs, one, two, usb)) in ["early", "middle", "last"].into_iter().zip(points) {
            assert_eq!(pairs, if point == "early" { 159 } else { 158 });
            eprintln!("scan {mode} {point} pairs={pairs} socket1={one} socket2={two} usb={usb}");
        }
    }
    for (workload, slots) in ["plain", "superkey", "combo", "combined"]
        .into_iter()
        .zip(actions)
    {
        for (phase, (count, one, two, usb)) in ["hold", "chord"].into_iter().zip(slots) {
            assert_eq!(count, 2 * BINDING_CYCLES);
            eprintln!(
                "bindings {workload} {phase} pairs={count} socket1={one} socket2={two} usb={usb}"
            );
        }
    }
    Ok(())
}
