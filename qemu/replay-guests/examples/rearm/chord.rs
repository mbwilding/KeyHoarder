use super::*;
use core::sync::atomic::{AtomicUsize, Ordering};
use cortex_m::peripheral::{SYST, syst::SystClkSource};

static LATE: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Debug)]
pub(super) struct Case {
    pub keys: usize,
    pub batch: usize,
    pub wide: bool,
    pub consecutive: bool,
    pub mixed: bool,
    grouped: bool,
    first: usize,
    reload: u32,
}

impl Case {
    pub(super) fn new(index: usize) -> Self {
        let variant = index % 7;
        // Guest instructions from the timer start in `schedule` to `check_arrivals`, measured
        // with simultaneous arrivals. Five per SysTick tick. Measure again when the scan path changes.
        let (keys, grouped, wide, batch, span) = [
            (2, false, false, 0, 7625u32),
            (8, false, false, 0, 17405),
            (16, false, false, 0, 30460),
            (32, false, false, 0, 56665),
            (32, true, false, 0, 12175),
            (2, false, false, 8, 4540),
            (8, false, false, 8, 4680),
            (16, false, false, 8, 4870),
            (32, false, false, 8, 5255),
            (32, true, false, 8, 5170),
            (32, false, true, 0, 59125),
            (32, true, true, 0, 12765),
            (32, false, true, 8, 5265),
            (32, true, true, 8, 5180),
        ][index / 7];
        let tenth = [0, 1, 5, 9][variant.div_ceil(2)];
        let reload = span * tenth / 50;
        Self {
            consecutive: false,
            mixed: false,
            batch,
            wide,
            keys,
            grouped,
            first: usize::from(variant != 0 && variant.is_multiple_of(2)),
            reload,
        }
    }

    pub(super) fn extra_turns(self) -> usize {
        if self.batch == 0 {
            0
        } else {
            (if self.grouped { 2 } else { self.keys }).div_ceil(self.batch)
        }
    }

    pub(super) fn fill(
        self,
        traffic: &Traffic,
        service: &mut impl FnMut(),
        usb: &mut impl FnMut(),
        expected: &mut heapless::Vec<[u8; 2], 180>,
    ) -> usize {
        let mut counts = [0; 2];
        for i in 0..2 {
            time(i);
            counts[i] = (self.keys / 2) as u8;
            send(i, counts[i], 0, service);
            usb();
            assert_eq!(traffic.keyboard.get(), report(counts, self.wide));
        }
        let before = traffic.reports.get();
        traffic.blocked.set(true);
        let mut ms = 10;
        let mut edge = |side, count, taps| {
            time(ms);
            send(side, count, taps, service);
            usb();
            ms += 1;
        };
        let mut left = 511 - self.keys;
        for i in 0..left.div_ceil(6) {
            let side = i % 2;
            let n = left.min(6);
            if self.mixed && i == 0 {
                edge(side, counts[side], 0b000_1110);
                edge(side, counts[side], 0b111_0000);
            } else {
                edge(side, counts[side], ((1 << n) - 1) << 1);
            }
            if self.consecutive && i == 0 {
                left -= n;
                continue;
            }
            if self.consecutive && i == 1 {
                edge(0, counts[0], 0);
            }
            edge(side, counts[side], 0);
            left -= n;
        }
        for i in 0..if self.grouped { 2 } else { self.keys } {
            let side = i % 2;
            counts[side] = if self.grouped { 0 } else { counts[side] - 1 };
            edge(side, counts[side], 0);
            expected.push(counts).unwrap();
        }
        before
    }

    pub(super) fn schedule(self) {
        if self.reload == 0 {
            pair([&[2, 2]; 2]);
            return;
        }
        let mut timer = late_socket(1 - self.first, self.reload);
        handoff::receive(self.first, &[2, 2], false);
        put(PEND, MASK[self.first]);
        timer.enable_counter();
    }
}

pub(super) fn late_socket(side: usize, reload: u32) -> SYST {
    let mut timer = cortex_m::Peripherals::take().unwrap().SYST;
    timer.set_clock_source(SystClkSource::Core);
    timer.set_reload(reload);
    timer.clear_current();
    timer.enable_interrupt();
    LATE.store(side, Ordering::Relaxed);
    timer
}

fn send(side: usize, count: u8, taps: u8, service: &mut impl FnMut()) {
    let mut state = [0; 5];
    state[0] = taps | u8::from(count > 0);
    for n in 0..usize::from(count.saturating_sub(1)) {
        state[1 + n / 6] |= 1 << (n % 6);
    }
    rows(side, &state, service);
}

pub(super) fn report(counts: [u8; 2], wide: bool) -> [u8; 30] {
    let mut bytes = packet(counts.map(|n| u8::from(n > 0)));
    if wide {
        bytes[29] = bytes[7] << 3;
        bytes[7] = 0;
    }
    for (side, count) in counts.into_iter().enumerate() {
        for n in 0..usize::from(count.saturating_sub(1)) {
            let code = 50 + 15 * side + n;
            bytes[2 + code / 8] |= 1 << (code % 8);
        }
    }
    bytes
}

#[cortex_m_rt::exception]
fn SysTick() {
    // Stop the one shot before pending the other socket.
    unsafe {
        (*SYST::PTR).csr.write(0);
    }
    let i = LATE.load(Ordering::Relaxed);
    handoff::receive(i, &[2, 2], false);
    put(PEND, MASK[i]);
}

#[inline(never)]
#[unsafe(no_mangle)]
pub(super) fn commit_begin() {
    core::hint::black_box(153);
}

#[inline(never)]
#[unsafe(no_mangle)]
pub(super) fn commit_end() {
    core::hint::black_box(154);
}

pub(super) fn check_arrivals() {
    for base in BASE {
        assert_eq!(get(base + RELEASE), 0);
        assert_eq!(get(base + END), 0);
    }
}
