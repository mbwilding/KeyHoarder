//! Connect two emulated RP2040 scanners to the Neuron USB test rig.
use crate::{
    board::*,
    loader::*,
    monitor::{Monitor, READY},
};
use std::{
    cell::RefCell,
    fs,
    io::{self, Read, Write},
    path::Path,
    rc::Rc,
};

type Edges = Rc<[RefCell<Vec<u32>>; 2]>;
type Switch = (u32, u32, u32, u32);

fn exchange(edges: &Edges, now: u32, side: u8, data: &[u8]) -> Vec<u8> {
    let mut out = io::stdout().lock();
    out.write_all(&now.to_le_bytes()).unwrap();
    out.write_all(&[side, u8::try_from(data.len()).unwrap()])
        .unwrap();
    out.write_all(data).unwrap();
    out.flush().unwrap();
    let mut input = io::stdin().lock();
    let mut header = [0; 9];
    input.read_exact(&mut header).unwrap();
    for (hand, &bytes) in edges.iter().zip(header.as_chunks::<4>().0) {
        let edge = u32::from_le_bytes(bytes);
        if edge != u32::MAX {
            hand.borrow_mut().push(edge);
        }
    }
    let mut payload = vec![0; header[8] as usize];
    input.read_exact(&mut payload).unwrap();
    payload
}

struct Case {
    mode: String,
    low: bool,
    rearm: bool,
    stale: bool,
    level_only: bool,
    uncabled: bool,
    first: u32,
    held: bool,
    ctrl_end: u32,
    p_end: u32,
    boundary: Option<u32>,
    second_end: Option<u32>,
    bounce: Option<String>,
    cold: bool,
    empty: bool,
    wired: [bool; 2],
    timed: bool,
    sync: bool,
    mixed: bool,
}

impl Case {
    fn parse(args: &[String]) -> Self {
        let mode = args[2].as_str();
        let rearm = mode == "rearm";
        let stale = matches!(mode, "stale" | "wired-stale");
        let level_only = stale || matches!(mode, "level" | "wired-level");
        let uncabled = rearm || matches!(mode, "uncabled" | "level" | "missed" | "stale");
        let held = matches!(mode, "held" | "release" | "retap");
        let cold =
            held || uncabled || matches!(mode, "cold" | "late" | "wired-level" | "wired-stale");
        let empty = mode == "empty";
        let (scenario, hand) = mode.split_once('-').unwrap_or((mode, ""));
        let fallback = matches!(scenario, "fallback" | "released" | "wake");
        let wired = [
            mode == "timed-right" || (fallback && hand == "left"),
            mode == "timed-left" || (fallback && hand == "right"),
        ];
        let timed = wired.contains(&true) || matches!(mode, "continuous" | "timed");
        let sync = scenario == "sync";
        let mixed = sync || timed || cold || empty || matches!(mode, "mixed" | "replace");
        let micros = |arg: &String| arg.parse::<u32>().unwrap() * 1000;
        Self {
            mode: mode.into(),
            low: args[1].parse::<u8>().unwrap() != 0,
            rearm,
            stale,
            level_only,
            uncabled,
            first: args[3].parse().unwrap(),
            held,
            ctrl_end: micros(&args[4]),
            p_end: micros(&args[5]),
            boundary: args.get(6).map(micros),
            second_end: args.get(7).map(micros),
            bounce: args.get(8).cloned(),
            cold,
            empty,
            wired,
            timed,
            sync,
            mixed,
        }
    }

    fn duration(&self) -> u32 {
        if self.sync {
            1600
        } else if self.boundary.is_some() {
            235
        } else if self.mode == "continuous" {
            10200
        } else if self.timed {
            10000
        } else if self.mixed {
            3300
        } else {
            4301
        }
    }

    fn switches(&self, right: bool) -> Vec<Switch> {
        let key = |start| {
            if right {
                (start + 30_000, start + 55_000, 1, 2)
            } else {
                (start, start + 80_000, 4, 0)
            }
        };
        if !self.mixed {
            let start = if right { 320_000 } else { 200_000 };
            let mut switches = vec![(start, start + 60_000, 0, 0), key(100_000)];
            switches
                .extend([650_000, 850_000, 1_150_000, 1_350_000, 3_900_000, 4_200_000].map(key));
            return switches;
        }
        let mut switches = vec![key(self.first * 1000)];
        if self.sync {
            switches.push(key(1_400_000));
        } else {
            switches.extend([2_650_000, 3_100_000].map(key));
        }
        if self.timed {
            let layer = if right { 1_120_000 } else { 900_000 };
            switches.insert(1, (layer, layer + 60_000, 0, 0));
            let (row, col) = if right { (1, 2) } else { (4, 0) };
            let scenario = self.mode.split('-').next().unwrap();
            if right != self.wired[1] {
                switches.push((9_980_000, 10_100_000, row, col));
            } else if matches!(scenario, "released" | "wake") {
                switches.insert(0, (5000, 90_000, row, col));
                if scenario == "wake" {
                    switches.insert(1, (165_000, 205_000, row, col));
                }
            } else if let Some(boundary) = self.boundary {
                switches.insert(0, (5000, boundary, row, col));
                switches.insert(1, (165_000, 205_000, row, col));
                if let Some(bounce) = self.bounce.as_deref() {
                    let (start, end) = match bounce {
                        "held" => (boundary + 3000, 140_000),
                        "released" => (boundary + 1000, boundary + 2000),
                        _ => panic!("invalid contact state"),
                    };
                    switches.insert(1, (start, end, row, col));
                }
                if let Some(end) = self.second_end {
                    let (r, c) = if right { (4, 0) } else { (1, 2) };
                    switches.insert(1, (5000, end, r, c));
                }
            } else if scenario == "fallback" {
                switches.insert(0, (5000, 140_000, row, col));
            }
        }
        if self.held || self.mode == "replace" {
            switches.insert(
                2,
                if right {
                    (2_770_000, self.p_end, 1, 2)
                } else {
                    (2_740_000, self.ctrl_end, 4, 0)
                },
            );
        }
        if right && self.mode == "retap" {
            switches.insert(3, (2_820_000, 2_840_000, 1, 2));
        }
        switches
    }
}

struct Scanner {
    case: Rc<Case>,
    edges: Edges,
    monitor: Monitor,
    level_at: Option<u32>,
    level_delay: Option<u32>,
    level_seen: bool,
    rearms: usize,
    pending_status: bool,
    stale_at: Option<u32>,
    retried: bool,
    invalid_reads: usize,
}

fn restart_at(right: bool) -> u32 {
    if right { 510_000 } else { 310_000 }
}

impl Scanner {
    fn board(case: Rc<Case>, edges: Edges, right: bool) -> Board<Self> {
        let mut b = Replay::new(MASK, "", right, false);
        b.max_alarm = 100_000;
        b.stop_at_feed = 0;
        b.wait_sites = 2;
        b.press = None;
        if case.mixed {
            b.pairing = Some(if case.empty {
                if right { u32::MAX } else { 0 }
            } else if case.cold {
                0xa12b34cd
            } else {
                0x12345678
            });
        }
        b.switches = Some(case.switches(right));
        Board::new(
            b,
            Self {
                case,
                edges,
                monitor: Monitor::default(),
                level_at: None,
                level_delay: None,
                level_seen: false,
                rearms: 0,
                pending_status: false,
                stale_at: None,
                retried: false,
                invalid_reads: 0,
            },
        )
    }

    fn apply_edges(&mut self, b: &mut Replay) {
        let startup = restart_at(b.right);
        for edge in self.edges[usize::from(b.right)].borrow_mut().drain(..) {
            if self.case.level_only
                && (startup..startup + 1000).contains(&edge)
                && self.level_delay.is_none()
            {
                self.level_at = Some(edge);
            } else {
                b.ready_at = Some(edge);
            }
        }
    }

    fn exchange(&mut self, b: &mut Replay, cable: bool, send: bool) -> Vec<u8> {
        let side = u8::from(b.right) + if cable { 3 } else { 0 };
        let data = exchange(&self.edges, b.ticks, side, if send { &b.tx } else { &[] });
        self.apply_edges(b);
        data
    }

    fn radio(&mut self, b: &mut Replay) {
        if let Some(at) = self.level_at
            && b.ticks >= at
        {
            assert!(self.level_seen, "radio selected before sampling ready");
            self.level_delay.get_or_insert(b.ticks - at);
            if !self.case.stale || self.stale_at.is_some() {
                self.level_at = None;
            }
        }
        if self.case.held && b.ticks < restart_at(b.right) {
            self.invalid_reads += 1;
            assert!(
                self.invalid_reads <= 2,
                "radio polled with ready stuck high"
            );
            self.monitor
                .transfers
                .push_back((vec![255; 2], vec![255; 2]));
            return;
        }
        let mut response = self.exchange(b, false, false);
        if self.case.stale && self.level_delay.is_some() && !self.retried {
            assert_eq!(response, [2, 0x85], "expected pending restart");
            if let Some(at) = self.stale_at {
                assert!(b.ticks - at < 2000, "late idle retry");
                self.retried = true;
            } else {
                self.stale_at = Some(b.ticks);
                response = vec![2, 0x82];
            }
        }
        self.pending_status = self.case.rearm && response == [2, 0x85];
        if self.pending_status && self.rearms == 0 {
            response = vec![2, 0x82];
        }
        response.resize(response.len().max(74), 255);
        self.monitor.transfers.push_back((Vec::new(), response));
    }
}

impl Hooks for Scanner {
    fn read(&mut self, b: &mut Replay, addr: u32) -> Option<u32> {
        if addr == READY && self.level_at.is_some_and(|at| b.ticks >= at) {
            self.level_seen = true;
            return Some(2);
        }
        let value = self.monitor.read(b, addr);
        if self.case.held && addr == READY && b.ticks < restart_at(b.right) {
            return Some(value.unwrap() | 2);
        }
        value
    }

    fn write(&mut self, b: &mut Replay, addr: u32, value: u32) -> bool {
        if addr == SIO + 24 {
            if self.case.mixed && value == 1 << 21 {
                b.reply = self.exchange(b, true, false);
            }
            if value == 1 << 18 {
                self.radio(b);
            }
        }
        self.monitor.write(b, addr, value)
    }

    fn finish(&mut self, b: &mut Replay) -> bool {
        if self.case.mixed && b.selected == Some(21) {
            self.exchange(b, true, true);
        } else if b.selected == Some(18) && self.monitor.transfers[0].0.is_empty() {
            self.exchange(b, false, true);
            if self.pending_status && b.ready_at.is_none() {
                b.ready_at = Some(b.ticks);
                self.rearms += 1;
            }
            self.monitor.transfers.pop_front();
        } else {
            assert_ne!(b.selected, Some(21), "wired transfer in RF mode");
            return self.monitor.finish(b);
        }
        b.selected = None;
        true
    }

    fn after_wait(&mut self, b: &mut Replay) {
        self.monitor.after_wait(b);
    }
    fn after_finish(&mut self, b: &mut Replay) {
        self.monitor.after_finish(b);
    }
}

fn check_lights(case: &Case, board: &Board<Scanner>) {
    let wired = case.timed && case.wired[usize::from(board.b.right)];
    let (key, strip) = if wired { (204, 127) } else { (102, 64) };
    let off = [0; 4];
    let red = [key, 0, 0, 0];
    let green = [0, key, 0, 0];
    let blue = [0, 0, strip, 0];
    let white = [0, 0, 0, strip];
    let mut keys = vec![off, red, green, red, green, red, off, red];
    let mut glow = vec![off, blue, white, blue, white, blue, off];
    let changes = &board.h.monitor.led_changes;
    if case.timed {
        keys.extend([off, red]);
        glow.extend([blue, off, blue]);
    } else {
        assert!(
            (2_430_000..2_450_000).contains(&changes[6].0),
            "idle timeout"
        );
        assert!(
            (3_900_000..3_912_000).contains(&changes[7].0),
            "unexpected key wake"
        );
        if board.b.right != case.low {
            glow.push(blue);
        }
    }
    assert!(
        changes.iter().map(|&(_, c)| c).eq(keys),
        "key lighting {changes:?}"
    );
    assert!(
        board
            .b
            .strips
            .iter()
            .cloned()
            .eq(glow.into_iter().map(|c| c.repeat(53))),
        "strip sequence"
    );
}

fn check_result(case: &Case, boards: [&Board<Scanner>; 2]) {
    if case.boundary.is_some() || case.sync {
        return;
    }
    if !case.timed {
        if case.held {
            assert!(
                boards.iter().all(|x| x.h.invalid_reads == 2),
                "missing failed status"
            );
        }
        if case.rearm {
            let counts = boards.map(|x| x.h.rearms);
            eprintln!("ready reassertions {counts:?}");
            assert!(counts.iter().all(|&n| n >= 2), "missing reassertion");
        }
        if case.stale {
            assert!(boards.iter().all(|x| x.h.retried), "missing idle retry");
        }
        if case.level_only {
            let delays = boards.map(|x| x.h.level_delay.unwrap());
            eprintln!("{} ready level delays (us) {delays:?}", case.mode);
            assert!(delays.iter().all(|&d| d <= 102_000), "missed ready level");
        }
        if case.mixed {
            return;
        }
    }
    for board in boards {
        check_lights(case, board);
    }
    let edges = if case.timed {
        [900_000, 960_000, 1_120_000, 1_180_000]
    } else {
        [200_000, 260_000, 320_000, 380_000]
    };
    for (i, edge) in edges.into_iter().enumerate() {
        let [left, right] = boards.map(|board| board.h.monitor.led_changes[2 + i].0);
        let skew = if case.wired.contains(&true) {
            3000
        } else {
            999
        };
        assert!(left.abs_diff(right) <= skew, "layer skew {left} {right}");
        assert!(
            left.min(right) > edge && left.max(right) < edge + 12_000,
            "late layer response"
        );
        eprintln!("Layer edge {edge} {} {}", left - edge, right - edge);
    }
}

pub fn run(args: &[String]) {
    let case = Rc::new(Case::parse(args));
    let work = Path::new(&args[0]);
    let loader = loader_image(&defy_tools::file("ks_bootloader_1.0.0.uf2").unwrap());
    let name = if case.mixed {
        "scanner.mixed-budget"
    } else {
        "scanner.rf-budget"
    };
    let elf = fs::read(work.join(format!("{name}.elf"))).unwrap();
    let image = fs::read(work.join(name)).unwrap();
    let edges = Edges::default();
    let mut sessions = [false, true].map(|right| {
        let board = Scanner::board(case.clone(), edges.clone(), right);
        let session = board.start(&loader, &elf, false, FULL, false);
        assert_eq!(
            session.state.borrow().b.package,
            image,
            "RF package mismatch"
        );
        session
    });
    for now in 0..case.duration() {
        exchange(&edges, now * 1000, 2, &[]);
        for session in &mut sessions {
            {
                let Board { b, h } = &mut *session.state.borrow_mut();
                h.apply_edges(b);
                if (case.uncabled && now == case.first + 160)
                    || (case.mixed && !case.timed && matches!(now, 2399 | 2649 | 3099))
                {
                    let lit = (case.cold && !case.uncabled) || case.empty || now != 2399;
                    assert_eq!(
                        h.monitor.led_changes.last().unwrap().1 != [0; 4],
                        lit,
                        "mixed keys {now}"
                    );
                    assert_eq!(
                        b.strips.last().unwrap().iter().any(|&v| v != 0),
                        lit,
                        "mixed strip {now}"
                    );
                }
                if !case.mixed && matches!(now, 2500 | 3900) {
                    assert!(
                        b.strips.len() == 7 && b.strips[6].iter().all(|&v| v == 0),
                        "strip woke without input"
                    );
                }
            }
            for step in 1..=10 {
                session.advance(now * 1000 + step * 100);
            }
        }
    }
    check_result(
        &case,
        [&sessions[0].state.borrow(), &sessions[1].state.borrow()],
    );
}
