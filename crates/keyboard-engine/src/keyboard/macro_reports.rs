extern crate std;

use super::{Keyboard, Output};
use std::vec::Vec;

#[derive(Clone, Copy, Debug)]
enum Edge {
    Down(u16),
    Up(u16),
}

use Edge::*;

const A: u16 = 4;
const B: u16 = 5;
const SHIFT_A: u16 = 0x0804;
const CTRL_B: u16 = 0x0105;
const SHIFT_B: u16 = 0x0805;
const CTRL_ALT: u16 = 0x02e0;
const SHIFT: u16 = 0xe1;
const SHIFT_CTRL: u16 = 0x08e0;

type Report = [u8; 2];

#[derive(Default)]
struct Stock {
    raw: Report,
    requested: u8,
    mask: u8,
    last: u8,
    sent: Vec<Report>,
}

impl Stock {
    fn edge(&mut self, edge: Edge) {
        let (Down(code) | Up(code)) = edge;
        if code == 0 {
            return;
        }
        let flags = match code >> 8 {
            0 => 0,
            1 => 1,
            2 => 4,
            8 => 2,
            _ => unreachable!(),
        };
        let usage = code as u8;
        let modifier = (0xe0..=0xe7).contains(&usage);
        let index = usize::from(!modifier);
        let bit = 1 << (usage & 7);
        match edge {
            Down(_) => {
                if self.last == 0 {
                    self.mask = 0;
                }
                self.mask |= flags;
                if modifier {
                    self.raw[0] |= flags;
                } else {
                    self.requested |= flags;
                    self.last = usage;
                }
                self.raw[index] |= bit;
            }
            Up(_) => {
                self.mask &= !flags;
                if !modifier {
                    self.requested &= !flags;
                    if self.last == usage {
                        self.last = 0;
                    }
                }
                self.raw[0] &= !flags;
                self.raw[index] &= !bit;
            }
        }
    }

    fn transmit(&mut self, keys: u8) {
        let [mods, held] = *self.sent.last().unwrap();
        let current = self.raw[0];
        if mods != current {
            if held & !keys != 0 {
                self.sent.push([mods, held & keys]);
            }
            self.sent.push([current, held & keys]);
        }
        if self.sent.last() != Some(&[current, keys]) {
            self.sent.push([current, keys]);
        }
    }

    fn send(&mut self) {
        self.raw[0] |= self.mask & self.requested;
        if self.last != 0 {
            self.transmit(self.raw[1] & !(1 << self.last));
            self.last = 0;
        }
        self.transmit(self.raw[1]);
    }
}

fn compare<const N: usize>(held: u16, program: [Edge; N], boundaries: u32, implicit: u32) {
    let mut stock = Stock::default();
    stock.edge(Down(held));
    stock.last = 0;
    if held == SHIFT_A {
        stock.sent.push([2, 0]);
    }
    stock
        .sent
        .push([stock.raw[0] | stock.requested, stock.raw[1]]);
    let mut bytes = [0; 2048];
    bytes[0] = 9;
    let mut pos = 1;
    for (i, edge) in program.into_iter().enumerate() {
        let send = boundaries & (1 << i) != 0;
        let automatic = send && implicit & (1 << i) != 0;
        if automatic {
            bytes[pos] = 10;
            pos += 1;
        }
        stock.edge(edge);
        let (op, code) = match edge {
            Down(code) => (3, code),
            Up(code) => (4, code),
        };
        bytes[pos..pos + 3].copy_from_slice(&[op, (code >> 8) as u8, code as u8]);
        pos += 3;
        if send {
            stock.send();
            bytes[pos] = if automatic { 9 } else { 11 };
            pos += 1;
        }
    }
    stock.send();
    stock.raw = [0; 2];
    stock.requested = 0;
    let mask = stock.mask;
    stock.edge(Down(held));
    stock.mask = mask;
    stock.last = 0;
    stock.send();

    let mut k = Keyboard::default();
    let mut map = [0; crate::geometry::KEYS];
    map[0] = held;
    k.configure_keymap(&map);
    k.playback.replace(&bytes);
    let mut actual = Vec::new();
    let mut capture = |out| {
        if let Output::Keyboard(report) = out {
            assert!(report[3..].iter().all(|b| *b == 0));
            actual.push([report[1], report[2]]);
        }
    };
    k.scan_rows(crate::keyboard::first_row(1), || {}, &mut capture);
    k.playback.start(0, 0);
    for now in 1..=2 * N as u32 + 3 {
        if k.tick(now) {
            k.scan_rows(crate::keyboard::first_row(1), || {}, &mut capture);
        }
    }
    assert_eq!(
        actual, stock.sent,
        "held={held:#x} edges={program:?} sends={boundaries:03b} implicit={implicit:b}"
    );
}

const EDGES: [Edge; 16] = [
    Down(A),
    Up(A),
    Down(B),
    Up(B),
    Down(SHIFT_A),
    Up(SHIFT_A),
    Down(CTRL_B),
    Up(CTRL_B),
    Down(SHIFT_B),
    Up(SHIFT_B),
    Down(CTRL_ALT),
    Up(CTRL_ALT),
    Down(SHIFT),
    Up(SHIFT),
    Down(SHIFT_CTRL),
    Up(SHIFT_CTRL),
];

#[test]
fn report_boundaries_match_stock_with_a_fixed_physical_key() {
    for held in [SHIFT_A, CTRL_ALT] {
        for a in EDGES {
            for b in EDGES {
                for c in EDGES {
                    for boundaries in 0..8 {
                        compare(held, [a, b, c], boundaries, 0);
                    }
                }
            }
        }
    }
}

#[test]
fn longer_programs_switch_between_explicit_and_implicit_reports() {
    let mut seed = 0xdef2_0600_u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    for held in [SHIFT_A, CTRL_ALT] {
        for _ in 0..1024 {
            let program: [Edge; 16] =
                core::array::from_fn(|_| EDGES[next() as usize % EDGES.len()]);
            compare(held, program, next(), next());
        }
    }
}
