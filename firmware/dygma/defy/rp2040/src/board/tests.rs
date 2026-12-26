extern crate std;

use super::dma::{RX, TX};
use super::strip::{CHANNEL, PIO};
use super::*;
use dygma_split_link::{controller::Controller, wired::Port as Socket};
use keyboard_engine::{
    delivery::Display,
    geometry::KEYS,
    keyboard::Keyboard,
    layout::{Action, Layer},
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    vec::Vec,
};

mod interrupts;
mod usb;

#[derive(Default)]
struct Peer {
    controller: Controller,
    keyboard: Keyboard,
    display: Display,
    layer_edges: Vec<(u32, u8)>,
    now: u32,
}

#[derive(Clone, Copy, Default)]
struct Load {
    rearm_us: u32,
    usb_us: u32,
}

struct Model {
    #[cfg(feature = "dock-budget")]
    floating: bool,
    #[cfg(feature = "dock-budget")]
    dock: Option<dygma_split_link::dock::Dock>,
    bus: Option<usb::Bus>,
    irq: interrupts::Interrupts,
    /// Time the radio needs after a transfer before it can answer again.
    radio_rearm_us: u32,
    radio_last: Option<u32>,
    radio_blank: bool,
    radio_blanks: usize,
    scan_us: u32,
    strips: Vec<(u32, [u32; 53])>,
    strip_error: bool,
    strip_stall: bool,
    program: [u32; 4],
    pio_enabled: bool,
    load: Load,
    rearm: Option<(u32, Vec<u8>)>,
    unarmed: bool,
    misses: usize,
    reply: Vec<u8>,
    radio: VecDeque<(Vec<u8>, Vec<u8>)>,
    peer: Rc<RefCell<Peer>>,
    right: bool,
    held: bool,
    us: Cell<u32>,
    pins: u32,
    mode: u32,
    enabled: bool,
    selected: Option<u8>,
    last: Option<u32>,
    tx: Vec<u8>,
    rx: Cell<usize>,
    arrival: Vec<u32>,
    frames: Vec<Vec<u8>>,
    stall: Option<usize>,
    resets: usize,
    dma: Option<u32>,
    dma_error: bool,
    staged: [u8; 200],
    rx_armed: bool,
}

impl Model {
    fn new(peer: Rc<RefCell<Peer>>, right: bool) -> Self {
        Self {
            bus: None,
            irq: interrupts::Interrupts::default(),
            radio_rearm_us: 0,
            radio_last: None,
            radio_blank: false,
            radio_blanks: 0,
            scan_us: 0,
            strips: Vec::new(),
            strip_error: false,
            strip_stall: false,
            program: [0; 4],
            pio_enabled: false,
            load: Load::default(),
            rearm: None,
            unarmed: false,
            misses: 0,
            reply: Vec::new(),
            radio: VecDeque::new(),
            peer,
            #[cfg(feature = "dock-budget")]
            floating: false,
            #[cfg(feature = "dock-budget")]
            dock: None,
            right,
            held: false,
            us: Cell::new(0),
            pins: 0,
            mode: 0,
            enabled: false,
            selected: None,
            last: None,
            tx: Vec::new(),
            rx: Cell::new(0),
            arrival: Vec::new(),
            frames: Vec::new(),
            stall: None,
            resets: 0,
            dma: None,
            dma_error: false,
            staged: [0; 200],
            rx_armed: false,
        }
    }

    fn socket(&self) -> Socket {
        if self.right { Socket::Two } else { Socket::One }
    }

    fn select(&mut self, pin: u8) {
        const SELECTS: u32 = (1 << 18) | (1 << 19) | (1 << 21);
        assert_eq!(self.pins & SELECTS, SELECTS & !(1 << pin));
        assert!(self.enabled);
        assert!(self.selected.replace(pin).is_none());
        assert_eq!(self.mode, if pin == 21 { 0xb87 } else { 0xb07 });
        if pin == 21
            && let Some(last) = self.last
        {
            assert!(self.us.get().wrapping_sub(last) >= 131);
        }
        self.radio_blank = pin == RADIO_CS
            && self
                .radio_last
                .is_some_and(|last| self.us.get().wrapping_sub(last) < self.radio_rearm_us);
        if self.radio_blank {
            self.radio_blanks += 1;
            self.reply.clear();
        } else if let Some(bus) = &mut self.bus
            && !(pin == NEURON && bus.docked)
        {
            self.reply = bus.select(pin, self.us.get());
        } else if pin == 18 {
            self.reply
                .clone_from(&self.radio.front().expect("unscheduled radio traffic").1);
        } else if pin == 21 {
            self.service();
            self.unarmed = self.rearm.is_some();
            self.reply.clear();
            if self.unarmed {
                self.misses += 1;
            } else {
                let peer = self.peer.borrow();
                let response = peer.controller.response(self.socket());
                #[cfg(feature = "dock-budget")]
                let response = self.dock.as_ref().map_or(response, |dock| dock.response());
                self.reply.extend_from_slice(response);
            }
        }
        self.tx.clear();
        self.arrival.clear();
        self.rx.set(0);
    }

    fn release(&mut self, pin: u8) {
        assert_eq!(self.selected.take(), Some(pin));
        if pin == RADIO_CS {
            if self.radio_blank {
                return;
            }
            self.radio_last = Some(self.us.get());
        }
        if pin != LED
            && let Some(bus) = &mut self.bus
            && !(pin == NEURON && bus.docked)
        {
            if pin == NEURON {
                self.last = Some(self.us.get());
            }
            bus.release(pin, self.us.get(), &self.tx, &mut self.irq);
            return;
        }
        if pin == 18 {
            let (expected, _) = self.radio.pop_front().unwrap();
            assert_eq!(self.tx, expected);
            return;
        }
        if pin == 19 {
            if self.dma.take().is_some() {
                self.tx
                    .extend_from_slice(&self.staged[..self.stall.unwrap_or(200)]);
                self.rx_armed = false;
            }
            self.frames.push(self.tx.clone());
            return;
        }
        self.last = Some(self.us.get());
        #[cfg(feature = "dock-budget")]
        if self.floating {
            return;
        }
        if !self.unarmed {
            self.rearm = Some((
                self.us.get().wrapping_add(self.load.rearm_us),
                self.tx.clone(),
            ));
        }
        self.service();
    }

    fn service(&mut self) {
        let mut peer = self.peer.borrow_mut();
        let Peer {
            controller,
            keyboard,
            display,
            layer_edges,
            now,
        } = &mut *peer;
        if self
            .rearm
            .as_ref()
            .is_some_and(|(at, _)| self.us.get().wrapping_sub(*at) < 1 << 31)
        {
            let (_, bytes) = self.rearm.take().unwrap();
            #[cfg(feature = "dock-budget")]
            if let Some(dock) = &mut self.dock {
                dock.transfer(*now, &bytes, display);
                while let Some(result) = dock.dispatch(*now) {
                    result.unwrap();
                }
                return;
            }
            controller
                .finish_lit(self.socket(), *now, &bytes, display)
                .unwrap();
        }
        if self.us.get().wrapping_sub(ORIGIN) % 1000 < self.load.usb_us {
            return;
        }
        while let Some(result) = controller.dispatch_next(self.socket()) {
            result.unwrap();
            keyboard.tick(*now);
            let old = keyboard.top_layer();
            keyboard.scan_rows(controller.matrix().rows(), || {}, |_| {});
            if keyboard.top_layer() != old {
                layer_edges.push((self.us.get().wrapping_sub(ORIGIN), keyboard.top_layer()));
            }
            display.set_layer(keyboard.top_layer());
        }
    }
}

impl Registers for Model {
    fn stage_strip(&mut self, frame: &[u32; 53]) -> u32 {
        assert!(self.pio_enabled);
        assert_ne!(self.pins & (1 << 14), 0);
        if let Some((last, _)) = self.strips.last() {
            assert!(self.us.get().wrapping_sub(*last) >= 2400);
        }
        self.strips.push((self.us.get(), *frame));
        0x20000300
    }
    fn stage(&mut self, frame: &[u8; 200]) -> (u32, u32) {
        assert!(self.dma.is_none());
        self.staged = *frame;
        (0x20000000, 0x20000200)
    }

    fn read(&self, addr: usize) -> u32 {
        match addr {
            0x4001_40fc => self.irq.flags(self.us.get()),
            TIMER => {
                self.us.set(self.us.get().wrapping_add(1));
                self.us.get()
            }
            a if a == CHANNEL + 12 => {
                if self.strip_error {
                    return 1 << 31;
                }
                if self.strip_stall
                    || self.us.get().wrapping_sub(self.strips.last().unwrap().0) < 1760
                {
                    1 << 24
                } else {
                    0
                }
            }
            a if a == CHANNEL + 8 => 0,
            a if a == PIO + 4 => {
                if self.us.get().wrapping_sub(self.strips.last().unwrap().0) >= 2080 {
                    1 << 24
                } else {
                    0
                }
            }
            a if a == TX + 12 || a == RX + 12 => {
                if self.dma_error {
                    return 1 << 31;
                }
                let elapsed = self.us.get().wrapping_sub(self.dma.unwrap());
                if self.stall.is_some() || elapsed < if a == TX + 12 { 768 } else { 800 } {
                    1 << 24
                } else {
                    0
                }
            }
            a if a == TX + 8 || a == RX + 8 => 0,
            STATUS if self.stall == Some(self.tx.len()) => 16,
            STATUS if matches!(self.selected, Some(18 | 21)) => {
                let pending = self.tx.len() - self.rx.get();
                let available = self
                    .arrival
                    .get(self.rx.get())
                    .is_some_and(|t| self.us.get().wrapping_sub(*t) < 1 << 31);
                let busy = self
                    .arrival
                    .last()
                    .is_some_and(|t| self.us.get().wrapping_sub(*t) >= 1 << 31);
                (u32::from(pending < 8) << 1) | (u32::from(available) << 2) | (u32::from(busy) << 4)
            }
            STATUS if self.rx.get() < self.tx.len() => 22,
            STATUS => 2,
            DATA => {
                let at = self.rx.get();
                self.rx.set(at + 1);
                #[cfg(feature = "dock-budget")]
                if self.floating && self.selected == Some(NEURON) {
                    return 255;
                }
                if matches!(self.selected, Some(18 | 21)) {
                    u32::from(*self.reply.get(at).unwrap_or(&255))
                } else {
                    0
                }
            }
            a if a == RESET + 8 => (1 << 16) | (1 << 10) | 4,
            a if a == SIO + 4 => {
                if let Some(bus) = &self.bus {
                    return (u32::from(self.right) << 25) | bus.columns(self.pins);
                }
                let pressed =
                    (self.held || self.irq.pressed(self.us.get())) && self.pins & (1 << 8) == 0;
                ((self.right as u32) << 25) | (255 ^ pressed as u32)
            }
            _ => panic!("unexpected read {addr:x}"),
        }
    }

    fn write(&mut self, addr: usize, value: u32) {
        match addr {
            0x4005_4010 => self.irq.alarm = Some(value),
            0x4005_4020 => self.irq.alarm = None,
            0x4001_4100 => self.irq.columns = value != 0,
            0x4001_610c | 0x4001_710c => {
                assert_eq!(value, 8);
                self.irq.ready_enabled = addr == 0x4001_610c;
            }
            0x4001_40fc => {
                assert_eq!(value, 8);
                assert_eq!(self.irq.flags(self.us.get()) & 8, 8);
                self.irq.pulse = None;
            }
            0xe000_e100 => self.irq.enabled = value,
            PIO => self.pio_enabled = value == 1,
            a if (PIO + 0x48..PIO + 0x58).contains(&a) => {
                self.program[(a - PIO - 0x48) / 4] = value
            }
            a if a == PIO + 0xc8 => assert_eq!(value, 0x78000),
            a if a == PIO + 0xcc => assert_eq!(value, 0x3000),
            a if a == PIO + 0xd0 => assert_eq!(value, 0x40020000),
            CHANNEL => assert_eq!(value, 0x20000300),
            a if a == CHANNEL + 4 => assert_eq!(value, 0x50200010),
            a if a == CHANNEL + 8 => assert_eq!(value, 53),
            a if a == CHANNEL + 12 => assert_eq!(value, 0x201019),
            TX => assert_eq!(value, 0x20000000),
            RX => assert_eq!(value, DATA as u32),
            a if a == TX + 4 => assert_eq!(value, DATA as u32),
            a if a == RX + 4 => assert_eq!(value, 0x20000200),
            a if a == RX + 8 || a == TX + 8 => assert_eq!(value, 200),
            a if a == TX + 0x400 => assert_eq!(value, 2),
            a if a == TX + 0x404 => assert!(matches!(value, 0 | 2)),
            a if a == RX + 12 => {
                assert_eq!(value, 0x88801);
                self.rx_armed = true;
            }
            a if a == TX + 12 => {
                assert_eq!(value, 0x280011);
                assert!(self.rx_armed);
                assert_eq!(self.selected, Some(19));
                self.dma = Some(self.us.get());
            }
            SPI => {
                assert!(!self.enabled && self.selected.is_none());
                self.mode = value;
            }
            DATA => {
                assert!(self.selected.is_some());
                self.tx.push(value as u8);
                if matches!(self.selected, Some(18 | 21)) {
                    assert!(self.tx.len() - self.rx.get() <= 8);
                    let now = self.us.get();
                    let start = self
                        .arrival
                        .last()
                        .copied()
                        .filter(|t| now.wrapping_sub(*t) >= 1 << 31)
                        .unwrap_or(now);
                    self.arrival.push(start.wrapping_add(4));
                } else {
                    self.us.set(self.us.get().wrapping_add(3));
                }
            }
            a if a == SPI + 4 => self.enabled = value == 2,
            a if a == SPI + 16 => assert_eq!(value, 2),
            a if a == RESET + 0x2000 && value == 1 << 10 => self.pio_enabled = false,
            a if a == RESET + 0x2000 => {
                assert!(self.selected.is_none());
                if self.pio_enabled {
                    assert_eq!(value, 1 << 16);
                }
                self.resets += 1;
                self.enabled = false;
            }
            a if a == SIO + 20 || a == SIO + 24 => {
                let pin = value.trailing_zeros() as u8;
                if a == SIO + 20 {
                    self.pins |= value;
                    if let Some(pin) = self.selected
                        && value & (1 << pin) != 0
                    {
                        self.release(pin);
                    }
                } else {
                    self.pins &= !value;
                    if (8..13).contains(&pin) {
                        self.us.set(self.us.get().wrapping_add(self.scan_us));
                    }
                    if matches!(pin, 18 | 19 | 21) {
                        self.select(pin);
                    }
                }
            }
            _ => {}
        }
    }
}

#[test]
fn startup_blanks_pwm_before_enabling_and_recovers_partial_frames() {
    let mut driver = Driver::new(Model::new(Default::default(), false), 37).unwrap();
    let regs = &mut driver.matrix.0.regs;
    let f = &regs.frames;
    assert_eq!(f.len(), 6);
    assert_eq!(f[0], [0x52, 0, 0x28]);
    assert_eq!(f[1], [0x52, 2, 0xb3]);
    assert_eq!(f[2], [0x52, 1, 37]);
    assert_eq!(&f[3][..2], &[0x51, 1]);
    assert_eq!(&f[3][2..], &[255; 198]);
    assert_eq!(&f[4][..2], &[0x50, 1]);
    assert_eq!(&f[4][2..], &[0; 198]);
    assert_eq!(f[5], [0x52, 0, 0x29]);
    regs.stall = Some(105);
    driver.paint([8; 198]).unwrap();
    assert!(!driver.poll().unwrap());
    driver.matrix.0.delay_us(2100);
    assert_eq!(driver.poll(), Err(Error::Truncated));
    let regs = &mut driver.matrix.0.regs;
    assert!(regs.selected.is_none());
    assert_eq!(regs.resets, 2);
    assert_eq!(regs.frames[6].len(), 105);
    regs.stall = None;
    driver.paint([0; 198]).unwrap();
    driver.matrix.0.delay_us(800);
    assert!(driver.poll().unwrap());
    driver.paint([0; 198]).unwrap();
    let f = &driver.matrix.0.regs.frames;
    assert_eq!(f.len(), 8);
    assert_eq!(f[7], f[4]);
}

const ORIGIN: u32 = u32::MAX - 70;

fn pair() -> (Rc<RefCell<Peer>>, [Driver<Model>; 2]) {
    let peer = Rc::new(RefCell::new(Peer::default()));
    {
        let mut p = peer.borrow_mut();
        p.controller.set_host_connected(true);
        p.controller.set_both_wired(true);
        p.controller.set_battery_saving(0);
        let mut keys = [0; KEYS];
        keys[15] = Action::MomentaryLayer(Layer::Numpad).code();
        keys[0] = keys[15];
        p.keyboard.configure_keymap(&keys);
        p.display.state.palette[4..12].copy_from_slice(&[255, 0, 0, 0, 0, 255, 0, 0]);
        p.display.state.colors.write(0, &[1; 178]).unwrap();
        p.display.state.colors.write(178, &[2; 178]).unwrap();
        p.display.state.brightness = [255, 127];
    }
    let boards =
        [false, true].map(|right| Driver::new(Model::new(peer.clone(), right), 37).unwrap());
    (peer, boards)
}

fn layer_trial(
    active: usize,
    offset: u32,
    interval: usize,
    load: Load,
) -> ([Vec<u32>; 2], [u32; 2]) {
    let (peer, mut boards) = pair();
    for b in &mut boards {
        b.matrix.0.regs.load = load;
        b.matrix.0.regs.us.set(ORIGIN.wrapping_sub(1));
        b.matrix.0.enable_strip(255).unwrap();
    }
    let origin = ORIGIN;
    let mut ready = [0; 2];
    let mut updates = [Vec::new(), Vec::new()];
    let mut maximum = [0; 2];
    for tick in (0u32..85000).step_by(interval) {
        let now = tick / 1000;
        peer.borrow_mut().now = now;
        boards[active].matrix.0.regs.held = (50..70).contains(&now);
        for (i, b) in boards.iter_mut().enumerate() {
            let phase = if i == active { 0 } else { offset };
            if tick < ready[i] {
                assert_ne!(tick % 1000, phase, "missed matrix scan");
                continue;
            }
            let start = origin.wrapping_add(tick);
            b.matrix.0.regs.us.set(start);
            b.matrix.0.regs.service();
            let before = b.matrix.0.regs.frames.len();
            if tick % 1000 == phase {
                b.scan(now).unwrap();
            } else {
                b.poll().unwrap();
            }
            let elapsed = b.matrix.0.regs.us.get().wrapping_sub(start);
            ready[i] = tick + elapsed;
            if now < 45 {
                continue;
            }
            maximum[i] = maximum[i].max(elapsed);
            assert!(elapsed < 50);
            let frames = &b.matrix.0.regs.frames;
            if frames.len() > before {
                let last = frames.last().unwrap();
                assert_eq!(last.len(), 200);
                assert_eq!(&last[..2], &[0x50, 1]);
                let colour = if updates[i].is_empty() {
                    [0, 204, 0, 0]
                } else {
                    [204, 0, 0, 0]
                };
                assert_eq!(last[2..6], colour);
                updates[i].push(tick);
            }
        }
    }
    for b in &boards {
        let strips = &b.matrix.0.regs.strips;
        let changes: Vec<_> = strips
            .iter()
            .filter(|(time, _)| time.wrapping_sub(ORIGIN) >= 45000)
            .collect();
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].1, [0x3f000000; 53]);
        assert_eq!(changes[1].1, [0x003f0000; 53]);
        assert_eq!(b.matrix.0.regs.misses, 0);
        assert!(b.half.online());
    }
    let peer = peer.borrow();
    assert_eq!(peer.controller.matrix().rows()[0], 0);
    let [(press, 1), (release, 0)] = peer.layer_edges[..] else {
        panic!("unexpected layer edges {:?}", peer.layer_edges);
    };
    let latency = (press - 54000).max(release - 74000);
    let budget = match (load.usb_us, interval) {
        (0, 10) => 500,
        (0, _) => 700,
        _ => 900,
    };
    assert!(latency <= budget, "Neuron layer change took {latency} us");
    (updates, maximum)
}

#[test]
fn bouncing_switches_on_alternating_hands_produce_exactly_one_edge_under_load() {
    let (peer, mut boards) = pair();
    for b in &mut boards {
        b.matrix.0.regs.load = Load {
            rearm_us: 120,
            usb_us: 900,
        };
        b.matrix.0.enable_strip(255).unwrap();
    }
    for tick in (0u32..320000).step_by(50) {
        let now = tick / 1000;
        peer.borrow_mut().now = now;
        for (i, b) in boards.iter_mut().enumerate() {
            let regs = &mut b.matrix.0.regs;
            regs.us.set(ORIGIN.wrapping_add(tick));
            regs.service();
            if tick % 1000 == 0 {
                let cycle = now.saturating_sub(50);
                regs.held = (50..306).contains(&now)
                    && (cycle / 16 % 2) as usize == i
                    && matches!(cycle % 16, 0 | 2..=7 | 9);
                b.scan(now).unwrap();
            } else {
                b.poll().unwrap();
            }
        }
    }
    let peer = peer.borrow();
    assert_eq!(peer.layer_edges.len(), 32);
    for (index, &(time, layer)) in peer.layer_edges.iter().enumerate() {
        let edge = 57000 + index as u32 * 8000;
        assert!((edge..=edge + 900).contains(&time));
        assert_eq!(layer, 1 - (index % 2) as u8);
    }
    assert_eq!(peer.controller.matrix().rows(), [0; 5]);
    for b in &boards {
        assert_eq!(b.half.lights().layer(), Some(0));
        assert_eq!(b.matrix.0.regs.misses, 0);
    }
}

#[test]
fn right_layer_key_repaints_left_pwm_via_shared_spi() {
    let (updates, maximum) = layer_trial(1, 0, 10, Load::default());
    std::println!("PWM completed at {updates:?} us, peak call {maximum:?} us");
    for side in &updates {
        assert_eq!(side.len(), 2);
    }
    for (i, change) in [54000, 74000].into_iter().enumerate() {
        for side in &updates {
            assert!((change..change + 2500).contains(&side[i]));
        }
        assert!(updates[0][i].abs_diff(updates[1][i]) < 500);
    }
}

#[test]
fn failed_neuron_exchange_releases_cs_before_spi_reset() {
    let mut driver = Driver::new(Model::new(Default::default(), false), 37).unwrap();
    let bus = &mut driver.matrix.0;
    bus.regs.stall = Some(2);
    bus.regs.us.set(u32::MAX - 30);
    let mut header = [255; 2];
    assert!(!bus.transfer(NEURON, &mut header).unwrap());
    bus.delay_us(121);
    assert_eq!(bus.transfer(NEURON, &mut header), Err(Error::Truncated));
    assert_eq!(bus.regs.resets, 2);
    assert_eq!(
        bus.regs.pins & ((1 << 19) | (1 << 21)),
        (1 << 19) | (1 << 21)
    );
    bus.regs.stall = None;
    assert!(!bus.transfer(NEURON, &mut header).unwrap());
    assert!(bus.regs.selected.is_none());
    bus.delay_us(131);
    assert!(!bus.transfer(NEURON, &mut header).unwrap());
    bus.delay_us(8);
    assert!(bus.transfer(NEURON, &mut header).unwrap());
}

#[test]
fn sampling_continues_while_dma_owns_spi_across_timer_wrap() {
    let mut driver = Driver::new(Model::new(Default::default(), false), 37).unwrap();
    driver.matrix.0.regs.us.set(u32::MAX - 300);
    driver.paint([9; 198]).unwrap();
    driver.matrix.0.regs.held = true;
    driver.scan(7).unwrap();
    assert_eq!(driver.half.keys.sample, [1, 0, 0, 0, 0]);
    assert_eq!(driver.half.last_poll, None);
    let start = driver.pending.unwrap();
    driver.matrix.0.regs.us.set(start.wrapping_add(780));
    assert!(!driver.poll().unwrap());
    assert_eq!(driver.matrix.0.regs.selected, Some(19));
    driver.matrix.0.regs.us.set(start.wrapping_add(800));
    assert!(!driver.poll().unwrap());
    assert_eq!(driver.matrix.0.regs.selected, Some(21));
    assert_eq!(driver.half.last_poll, Some(7));
}

#[test]
fn dma_fault_releases_bus_and_invalidates_cached_page() {
    let mut driver = Driver::new(Model::new(Default::default(), false), 37).unwrap();
    driver.paint([8; 198]).unwrap();
    driver.matrix.0.regs.dma_error = true;
    assert_eq!(driver.poll(), Err(Error::Truncated));
    assert_eq!(driver.matrix.0.regs.resets, 2);
    assert!(driver.pending.is_none());
    assert!(driver.displayed.is_none());
    assert!(driver.matrix.0.regs.selected.is_none());
}

#[test]
fn staggered_scans_keep_sampling_on_both_sides() {
    for interval in [10, 50] {
        let mut worst_gap = 0;
        let mut worst_finish = 0;
        for active in 0..2 {
            for phase in (0..1000).step_by(50) {
                let (updates, _) = layer_trial(active, phase, interval, Load::default());
                for side in &updates {
                    assert_eq!(side.len(), 2);
                }
                for (i, change) in [54000, 74000].into_iter().enumerate() {
                    let [a, b] = updates.each_ref().map(|side| side[i]);
                    worst_gap = worst_gap.max(a.abs_diff(b));
                    worst_finish = worst_finish.max(a.max(b) - change);
                }
            }
        }
        std::println!(
            "{interval} us service, worst gap {worst_gap} us, latest finish {worst_finish} us"
        );
        assert!(worst_gap < 1500);
        assert!(worst_finish < 4000);
    }
}

#[test]
fn a_release_during_a_write_survives_confirmation_of_the_press() {
    let mut driver = Driver::new(Model::new(Default::default(), false), 37).unwrap();
    let peer = driver.matrix.0.regs.peer.clone();
    peer.borrow_mut().controller.set_host_connected(true);
    peer.borrow_mut().controller.set_both_wired(true);
    let mut saw_press = false;
    let mut press_confirmed = false;
    for tick in (0u32..60000).step_by(50) {
        let now = tick / 1000;
        peer.borrow_mut().now = now;
        driver.matrix.0.regs.us.set(tick);
        driver.matrix.0.regs.held = now >= 45 && !saw_press;
        if tick % 1000 == 0 {
            driver.scan(now).unwrap();
        } else {
            driver.poll().unwrap();
        }
        if matches!(
            driver.half.step,
            Step::Data(crate::Outgoing::Keys([1, 0, 0, 0, 0]))
        ) && driver.matrix.0.shift.is_some()
            && !saw_press
        {
            driver.half.keys.stable[0] = 0;
            saw_press = true;
        }
        if saw_press && driver.half.sent == Some([1, 0, 0, 0, 0]) {
            press_confirmed = true;
        }
    }
    assert!(saw_press && press_confirmed);
    assert_eq!(driver.half.sent, Some([0; 5]));
    assert_eq!(peer.borrow().controller.matrix().rows()[0], 0);
}

#[test]
fn periodic_usb_work_delays_dispatch_without_losing_layer_edges() {
    let mut worst_gap = 0;
    let mut latest = 0;
    for load in [
        Load {
            rearm_us: 60,
            usb_us: 500,
        },
        Load {
            rearm_us: 120,
            usb_us: 900,
        },
    ] {
        for interval in [10, 50] {
            for active in 0..2 {
                for phase in (0..1000).step_by(50) {
                    let (updates, _) = layer_trial(active, phase, interval, load);
                    for side in &updates {
                        assert_eq!(side.len(), 2);
                    }
                    for (i, change) in [54000, 74000].into_iter().enumerate() {
                        let [a, b] = updates.each_ref().map(|side| side[i]);
                        worst_gap = worst_gap.max(a.abs_diff(b));
                        latest = latest.max(a.max(b) - change);
                    }
                }
            }
        }
    }
    std::println!("loaded worst gap {worst_gap} us, latest finish {latest} us");
    assert!(worst_gap < 1000);
    assert!(latest < 3500);
}

fn missed_exchange(release: bool, target: usize, index: usize, exhausted: bool) {
    let (peer, mut boards) = pair();
    for b in &mut boards {
        b.matrix.0.regs.us.set(ORIGIN.wrapping_sub(1));
        b.matrix.0.enable_strip(255).unwrap();
    }
    let change = if release { 134000 } else { 54000 } + if target == 0 { 1000 } else { 0 };
    let mut armed = false;
    let mut seen = 0;
    let mut errors = 0;
    let mut ready = [0; 2];
    let mut before = [0; 2];
    for tick in (0u32..210000).step_by(10) {
        let now = tick / 1000;
        peer.borrow_mut().now = now;
        boards[1].matrix.0.regs.held = (50..130).contains(&now);
        for (side, b) in boards.iter_mut().enumerate() {
            if tick < ready[side] {
                assert_ne!(tick % 1000, 0);
                continue;
            }
            let bus = &mut b.matrix.0;
            let start = ORIGIN.wrapping_add(tick);
            bus.regs.us.set(start);
            bus.regs.service();
            if side == target && !armed && tick >= change - 1000 && bus.shift.is_some() {
                let delay = if index == 0 && tick < change && matches!(b.half.step, Step::Fresh) {
                    if exhausted { 3300 } else { 950 }
                } else if index != 0 && tick >= change && seen + 1 == index {
                    240
                } else {
                    0
                };
                bus.regs.load.rearm_us = delay;
            }
            let shifting = bus.shift.is_some();
            let result = if tick % 1000 == 0 {
                b.scan(now)
            } else {
                b.poll().map(|_| ())
            };
            ready[side] = tick + b.matrix.0.regs.us.get().wrapping_sub(start);
            if result.is_err() {
                errors += 1;
            }
            if side == target && shifting && b.matrix.0.shift.is_none() {
                if b.matrix.0.regs.load.rearm_us != 0 {
                    armed = true;
                    b.matrix.0.regs.load.rearm_us = 0;
                }
                if tick >= change {
                    seen += 1;
                }
            }
        }
        if tick == 45000 {
            before = boards.each_ref().map(|b| b.matrix.0.regs.frames.len());
        }
        if tick == 125000 || tick == 205000 || (!exhausted && (tick == 60000 || tick == 140000)) {
            let held = tick < 130000;
            assert_eq!(
                peer.borrow().keyboard.top_layer(),
                held as u8,
                "release {release} index {index}, errors {errors}"
            );
            for b in &boards {
                assert!(b.half.online());
                assert_eq!(b.half.lights().layer(), Some(held as u8));
                let pwm = b.matrix.0.regs.frames.last().unwrap();
                assert_eq!(
                    &pwm[2..6],
                    if held {
                        &[0, 204, 0, 0]
                    } else {
                        &[204, 0, 0, 0]
                    }
                );
            }
        }
    }
    assert!(armed);
    assert_eq!(
        boards[target].matrix.0.regs.misses,
        if exhausted {
            usize::from(crate::BUSY_RETRIES) + 1
        } else {
            1
        },
        "index {index}"
    );
    if exhausted {
        assert_eq!(errors, 1);
        for (b, initial) in boards.iter().zip(before) {
            let regs = &b.matrix.0.regs;
            for (time, strip) in &regs.strips {
                if time.wrapping_sub(ORIGIN) >= 45000 {
                    assert_ne!(
                        *strip,
                        [0; 53],
                        "black strip at {} us",
                        time.wrapping_sub(ORIGIN)
                    );
                }
            }
            assert!(
                regs.frames[initial..]
                    .iter()
                    .all(|pwm| pwm[2..].iter().any(|&b| b != 0))
            );
        }
    } else {
        assert_eq!(errors, 0, "index {index}");
        for (b, initial) in boards.iter().zip(before) {
            assert_eq!(b.matrix.0.regs.frames.len(), initial + 2);
        }
    }
}

fn check_neuron_delays(phase: u32, duration_us: u32, delay: impl Fn(u32) -> u32) -> usize {
    let (peer, mut boards) = pair();
    for board in &mut boards {
        board.matrix.0.regs.us.set(ORIGIN.wrapping_sub(1));
        board.matrix.0.enable_strip(255).unwrap();
    }
    let mut errors = 0;
    let mut ready = [0; 2];
    let mut first_frame = [0; 2];
    let end_ms = (duration_us / 1000 - 20) / 20 * 20 + 10;
    for tick in (0u32..duration_us).step_by(10) {
        let now = tick / 1000;
        peer.borrow_mut().now = now;
        for (i, board) in boards.iter_mut().enumerate() {
            if tick < ready[i] {
                assert_ne!(tick % 1000, 0);
                continue;
            }
            let regs = &mut board.matrix.0.regs;
            regs.us.set(ORIGIN.wrapping_add(tick));
            regs.service();
            if tick == 50_000 {
                first_frame[i] = regs.frames.len();
            }
            regs.load.rearm_us = delay(tick);
            regs.held = (70..end_ms).contains(&now)
                && ((now - 70) / 20) as usize % 2 == i
                && now % 20 >= 10;
            let result = if tick % 1000 == 0 {
                board.scan(now)
            } else {
                board.poll().map(|_| ())
            };
            ready[i] = board.matrix.0.regs.us.get().wrapping_sub(ORIGIN);
            errors += usize::from(result.is_err());
        }
    }

    for (b, first) in boards.iter().zip(first_frame) {
        let regs = &b.matrix.0.regs;
        assert!(regs.frames.len() > first);
        assert!(
            regs.frames[first..]
                .iter()
                .all(|frame| frame[2..].iter().any(|&v| v != 0))
        );
        for (time, strip) in &regs.strips {
            let at = time.wrapping_sub(ORIGIN);
            if at >= 50_000 {
                assert_ne!(
                    *strip, [0; 53],
                    "black strip at {at} us, phase {phase}, {errors} errors"
                );
            }
        }
        assert!(b.half.online());
    }
    assert_eq!(errors, 0, "phase {phase}");
    let peer = peer.borrow();
    assert_eq!(peer.layer_edges.len() as u32, (end_ms - 70) / 10);
    for (i, &(at, layer)) in peer.layer_edges.iter().enumerate() {
        let due = 74_000 + i as u32 * 10_000;
        assert!(
            (due..due + 4000).contains(&at),
            "phase {phase}, {at} vs {due}"
        );
        assert_eq!(layer, 1 - (i % 2) as u8);
    }
    boards.iter().map(|b| b.matrix.0.regs.misses).min().unwrap()
}

#[test]
fn periodic_neuron_delays_do_not_interrupt_typing_or_lighting() {
    for phase in (0..7500).step_by(250) {
        let misses = check_neuron_delays(phase, 250_000, |tick| {
            1800u32.saturating_sub((tick + phase) % 7500)
        });
        assert!(misses > 50);
    }
}

#[test]
fn loading_the_configurator_keeps_both_halves_lit_and_typing() {
    // The longest estimated piece is 350 us. A single stall over about 2.5 ms drops the cable.
    const PIECE: u32 = 500;
    for phase in (0..1000).step_by(50) {
        let start = 100_000 + phase;
        check_neuron_delays(phase, 200_000, |tick| {
            let t = tick.wrapping_sub(start);
            if t < 40 * (PIECE + 10) {
                PIECE.saturating_sub(t % (PIECE + 10))
            } else {
                0
            }
        });
    }
}

#[test]
fn settings_save_keeps_both_halves_lit_and_typing() {
    use dygma_neuron_wireless::save_timing::{SERVICE_MS, WRITE_WORDS, page_erase};

    let (ms, slices) = page_erase::<false>();
    assert_eq!(u32::from(ms) * slices, 100);
    let erase_us = u32::from(ms) * 1250;
    let write_us = WRITE_WORDS as u32 * 50;
    let erase_period = erase_us + SERVICE_MS * 1000;
    let write_period = write_us + SERVICE_MS * 1000;
    let erase = 3 * slices * erase_period;
    let write = keyboard_settings::MAX_RECORD.div_ceil(4 * WRITE_WORDS) as u32 * write_period;
    for phase in (0..erase_period).step_by(50) {
        let start = 50_000 + phase;
        let misses = check_neuron_delays(phase, start + erase + write + 70_000, |tick| {
            let t = tick.wrapping_sub(start);
            if t < erase {
                erase_us.saturating_sub(t % erase_period)
            } else if t < erase + write {
                write_us.saturating_sub((t - erase) % write_period)
            } else {
                0
            }
        });
        assert!(misses > 50);
    }
}

#[test]
fn late_rearm_recovers_at_every_exchange() {
    for release in [false, true] {
        for target in 0..2 {
            for index in 0..if target == 1 { 7 } else { 4 } {
                missed_exchange(release, target, index, false);
            }
        }
    }
}

#[test]
fn exhausted_write_retries_force_a_fresh_handshake() {
    for release in [false, true] {
        missed_exchange(release, 1, 0, true);
    }
}

#[test]
fn strip_waits_for_fifo_drain_and_latch_before_the_latest_frame() {
    let mut board = Driver::new(Model::new(Default::default(), false), 37).unwrap();
    let bus = &mut board.matrix.0;
    let mut lights = crate::Lights::default();
    bus.regs.us.set(u32::MAX - 1500);
    bus.enable_strip(255).unwrap();
    assert!(!bus.poll_strip(&lights).unwrap());
    assert!(bus.regs.strips.is_empty());
    bus.delay_us(1000);
    assert!(!bus.poll_strip(&lights).unwrap());
    let start = bus.regs.strips[0].0;
    assert_eq!(bus.regs.strips[0].1, [0; 53]);
    for (command, payload) in [
        (52, &[1, 0, 0, 0][..]),
        (20, &[255; 4]),
        (23, &[0, 1, 2, 3, 4]),
        (21, &[0xf5, 0x92, 0x47, 0x24, 0, 0, 0, 0, 0, 0]),
    ] {
        lights
            .accept(dygma_protocol::Packet {
                device: 5,
                command,
                payload,
                more: false,
            })
            .unwrap();
    }
    bus.strip.as_mut().unwrap().refresh();
    for time in [1800, 2080, 2420] {
        bus.regs.us.set(start.wrapping_add(time));
        assert!(!bus.poll_strip(&lights).unwrap());
        assert_eq!(bus.regs.strips.len(), 1);
    }
    bus.regs.us.set(start.wrapping_add(2440));
    bus.poll_strip(&lights).unwrap();
    assert_eq!(bus.regs.strips[1].1, [0x01000102; 53]);
}

#[test]
fn strip_deadline_during_a_header_waits_for_chip_select_to_release() {
    let mut driver = Driver::new(Model::new(Default::default(), true), 12).unwrap();
    let bus = &mut driver.matrix.0;
    let lights = crate::Lights::default();
    bus.enable_strip(4).unwrap();
    bus.delay_us(1000);
    let mut header = [255; 2];
    assert!(!bus.transfer(NEURON, &mut header).unwrap());
    assert!(!bus.poll_strip(&lights).unwrap());
    assert!(
        bus.regs.strips.is_empty(),
        "rendered during a timed SPI transfer"
    );
    bus.delay_us(8);
    assert!(bus.transfer(NEURON, &mut header).unwrap());
    assert!(!bus.poll_strip(&lights).unwrap());
    assert_eq!(bus.regs.strips.len(), 1);
}

#[test]
fn strip_survives_a_neuron_header_timeout_while_sending() {
    let mut driver = Driver::new(Model::new(Default::default(), true), 12).unwrap();
    let bus = &mut driver.matrix.0;
    let lights = crate::Lights::default();
    bus.enable_strip(4).unwrap();
    bus.delay_us(1000);
    assert!(!bus.poll_strip(&lights).unwrap());
    let mut header = [255; 2];
    bus.regs.stall = Some(2);
    assert!(!bus.transfer(NEURON, &mut header).unwrap());
    bus.delay_us(121);
    assert_eq!(bus.transfer(NEURON, &mut header), Err(Error::Truncated));
    assert!(bus.regs.pio_enabled);
    bus.regs.stall = None;
    assert_ne!(bus.regs.pins & (1 << 14), 0);
    bus.delay_us(2200);
    assert!(!bus.poll_strip(&lights).unwrap());
    bus.delay_us(350);
    assert!(bus.poll_strip(&lights).unwrap());
}

#[test]
fn strip_faults_leave_spi_usable_and_spi_reset_stops_strip_dma() {
    for failure in 0..3 {
        let mut driver = Driver::new(Model::new(Default::default(), false), 37).unwrap();
        let bus = &mut driver.matrix.0;
        bus.enable_strip(32).unwrap();
        bus.delay_us(1000);
        let lights = crate::Lights::default();
        bus.poll_strip(&lights).unwrap();
        if failure == 2 {
            bus.reset_bus().unwrap();
        } else {
            bus.regs.strip_error = failure == 0;
            bus.regs.strip_stall = failure == 1;
            bus.delay_us(4001);
            assert_eq!(bus.poll_strip(&lights), Err(Error::Truncated));
        }
        assert!(!bus.regs.pio_enabled);
        assert_eq!(bus.regs.pins & (1 << 14), 0);
        assert!(bus.strip.is_none());
        let mut header = [255; 2];
        assert!(!bus.transfer(NEURON, &mut header).unwrap());
        bus.delay_us(8);
        assert!(bus.transfer(NEURON, &mut header).unwrap());
    }
}

#[test]
#[ignore = "requires the published Defy 2.6.0 keyscanner.bin"]
fn strip_timing_matches_the_release() {
    let bytes = std::fs::read(
        "../../../../official/Firmware-release/Defy/Wireless Neuron/2.6.0/keyscanner.bin",
    )
    .unwrap();
    let mut driver = Driver::new(Model::new(Default::default(), false), 37).unwrap();
    driver.matrix.0.enable_strip(32).unwrap();
    for (i, word) in driver.matrix.0.regs.program.iter().enumerate() {
        let at = 0x20f20 + i * 2;
        assert_eq!(
            *word,
            u32::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
        );
    }
}

mod restart;
mod shared;

#[test]
fn first_cable_report_waits_for_a_release_but_keeps_a_bouncing_hold() {
    for settled in [1, 3] {
        let mut half = Half::new(dygma_protocol::Side::Left);
        half.radio_unavailable = true;
        half.phase = crate::Phase::Online;
        let status = |half: &mut Half, now, row| {
            half.scan_cable(now, [row, 0, 0, 0, 0]);
            half.begin(now).unwrap();
            half.frame[..2].copy_from_slice(&[2, 0x82]);
            half.complete().unwrap();
        };
        half.scan_cable(0, [3, 0, 0, 0, 0]);
        half.scan_cable(5, [3, 0, 0, 0, 0]);
        status(&mut half, 10, 1);
        assert!(matches!(half.step, Step::Fresh));
        half.frame[..2].copy_from_slice(&[2, 0x82]);
        half.complete().unwrap();
        status(&mut half, 11, 3);
        assert!(matches!(half.step, Step::Fresh));
        half.frame[..2].copy_from_slice(&[2, 0x82]);
        half.complete().unwrap();
        half.scan_cable(12, [settled, 0, 0, 0, 0]);
        status(&mut half, 17, settled);
        assert!(
            matches!(half.step, Step::Request(crate::Outgoing::Keys([row, 0, 0, 0, 0])) if row == settled)
        );
    }
}
