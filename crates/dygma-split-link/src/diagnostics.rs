use crate::wired::Port;
use core::sync::atomic::{AtomicU16, AtomicU32, Ordering::Relaxed};
use dygma_device::diagnostic_wire::LENGTHS;
use dygma_protocol::Side;

static CLOCK: [AtomicU16; 5] = [const { AtomicU16::new(0) }; 5];
static PORTS: [Trace; 2] = [const { Trace::new() }; 2];

pub fn clock(source: u32, copy: u32, status: u32, requested: bool, reset: u16) {
    let fields = [
        source as u16,
        copy as u16,
        status as u16 | ((status >> 16) as u16) << 8,
        u16::from(requested),
        reset,
    ];
    for (dst, value) in CLOCK.iter().zip(fields) {
        dst.store(value, Relaxed);
    }
}

pub fn snapshot() -> [u16; 5] {
    CLOCK.each_ref().map(|v| v.load(Relaxed))
}

pub fn port(port: Port) -> &'static Trace {
    &PORTS[port.index()]
}

pub struct Trace {
    lengths: [AtomicU32; LENGTHS.len()],
    armed: AtomicU16,
    ends: AtomicU16,
    first_len: AtomicU16,
    last_len: AtomicU16,
    overflow: AtomicU16,
    rejected: AtomicU16,
    first_side: AtomicU16,
    connected: AtomicU16,
    expired: AtomicU16,
    last_ms: AtomicU16,
    state: AtomicU16,
}

impl Trace {
    const fn new() -> Self {
        Self {
            lengths: [const { AtomicU32::new(0) }; LENGTHS.len()],
            armed: AtomicU16::new(0),
            ends: AtomicU16::new(0),
            first_len: AtomicU16::new(0),
            last_len: AtomicU16::new(0),
            overflow: AtomicU16::new(0),
            rejected: AtomicU16::new(0),
            first_side: AtomicU16::new(0),
            connected: AtomicU16::new(0),
            expired: AtomicU16::new(0),
            last_ms: AtomicU16::new(0),
            state: AtomicU16::new(0),
        }
    }

    pub fn armed(&self, acquired_irq: bool) {
        self.armed.store(1 + u16::from(acquired_irq), Relaxed);
    }

    pub fn end(&self, count: Option<usize>, now: u32) {
        let bucket = match count {
            Some(0) => 0,
            Some(1) => 1,
            Some(2) => 2,
            Some(34) => 3,
            Some(66) => 4,
            Some(98) => 5,
            Some(130) => 6,
            Some(_) => 7,
            None => 8,
        };
        let counter = &self.lengths[bucket];
        counter.store(counter.load(Relaxed).wrapping_add(1), Relaxed);
        let len = count.map_or(u16::MAX, |v| v as u16);
        if self.ends.load(Relaxed) == 0 {
            self.first_len.store(len, Relaxed);
        }
        self.last_len.store(len, Relaxed);
        self.last_ms.store(now as u16, Relaxed);
        if count.is_none() {
            increment(&self.overflow);
        }
        increment(&self.ends);
    }

    pub fn slot(&self, rejected: bool, bound: Option<Side>, joined: bool) {
        if rejected {
            increment(&self.rejected);
            return;
        }
        if let Some(side) = bound
            && self.first_side.load(Relaxed) == 0
        {
            self.first_side.store(
                match side {
                    Side::Left => 1,
                    Side::Right => 2,
                },
                Relaxed,
            );
        }
        if joined {
            increment(&self.connected);
        }
    }

    pub fn connections(&self) -> u16 {
        self.connected.load(Relaxed)
    }

    pub fn expired(&self) {
        increment(&self.expired);
    }

    pub fn sample(&self, state: u16) {
        self.state.store(state, Relaxed);
    }

    pub fn lengths(&self) -> [u32; LENGTHS.len()] {
        self.lengths.each_ref().map(|v| v.load(Relaxed))
    }

    pub fn snapshot(&self) -> [u16; 11] {
        [
            &self.armed,
            &self.ends,
            &self.first_len,
            &self.last_len,
            &self.overflow,
            &self.rejected,
            &self.first_side,
            &self.connected,
            &self.expired,
            &self.last_ms,
            &self.state,
        ]
        .map(|v| v.load(Relaxed))
    }
}

// Each counter has a single writer.
fn increment(value: &AtomicU16) {
    value.store(value.load(Relaxed).saturating_add(1), Relaxed);
}

#[test]
fn a_rejoin_is_counted_even_without_expiry() {
    let trace = Trace::new();
    let side = Some(Side::Left);
    trace.slot(false, side, true);
    trace.slot(false, side, false);
    trace.slot(true, side, true);
    trace.slot(false, side, true);
    assert_eq!(trace.snapshot()[5..9], [1, 1, 2, 0]);
    trace.connected.store(u16::MAX, Relaxed);
    trace.slot(false, side, true);
    assert_eq!(trace.snapshot()[7], u16::MAX);
}

/// SPI diagnostics as little endian 16 bit words, returning the byte length.
pub fn spi_words(live: Option<dygma_device::diagnostic_wire::Live>, out: &mut [u8]) -> usize {
    use crate::{diagnostics, wired::Port};
    use dygma_device::diagnostic_wire::VERSION;
    let mut words = out.as_chunks_mut::<2>().0.iter_mut();
    let mut len = 0;
    let mut put = |value: u16| {
        if let Some(word) = words.next() {
            *word = value.to_le_bytes();
            len += 2;
        }
    };
    put(if live.is_some() { VERSION } else { 1 });
    diagnostics::snapshot().into_iter().for_each(&mut put);
    for port in [Port::One, Port::Two] {
        diagnostics::port(port)
            .snapshot()
            .into_iter()
            .for_each(&mut put);
    }
    if let Some(live) = live {
        for value in live
            .words()
            .into_iter()
            .chain(diagnostics::port(Port::One).lengths())
            .chain(diagnostics::port(Port::Two).lengths())
        {
            put(value as u16);
            put((value >> 16) as u16);
        }
    }
    len
}
