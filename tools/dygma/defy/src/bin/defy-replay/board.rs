use crate::{cpu::*, loader::*, stock::slot};
use defy_tools::scanner;
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    rc::Rc,
};

pub trait Hooks {
    fn read(&mut self, _b: &mut Replay, _addr: u32) -> Option<u32> {
        None
    }
    fn write(&mut self, _b: &mut Replay, _addr: u32, _value: u32) -> bool {
        false
    }
    fn after_write(&mut self, _b: &mut Replay) {}
    fn finish(&mut self, _b: &mut Replay) -> bool {
        false
    }
    fn after_finish(&mut self, _b: &mut Replay) {}
    fn after_wait(&mut self, _b: &mut Replay) {}
}
impl Hooks for () {}

#[derive(Default)]
pub struct Replay {
    pub right: bool,
    pub keys_only: bool,
    pub fault: String,
    pub reg: HashMap<u32, u32>,
    pub ticks: u32,
    pub pins: u32,
    pub writes: usize,
    pub outputs: u32,
    pub selected: Option<u32>,
    pub tx: Vec<u8>,
    pub reply: Vec<u8>,
    pub pending: VecDeque<Vec<u8>>,
    pub rows: Vec<Vec<u8>>,
    pub pages: Vec<Vec<u8>>,
    pub strips: Vec<Vec<u8>>,
    pub strip_start: Option<u32>,
    pub loads: Vec<u32>,
    pub press: Option<u32>,
    pub switches: Option<Vec<(u32, u32, u32, u32)>>,
    pub limit: Option<u32>,
    paused_alarm: Option<(u32, u32)>,
    pub slept: u32,
    pub wakes: usize,
    pub scans: usize,
    pub longest: u32,
    dma_end: Option<u32>,
    pub dma_wakes: usize,
    pub sleep_case: bool,
    pub edges: Vec<u32>,
    pub idle_headers: usize,
    pub ready_at: Option<u32>,
    pub ready_enabled: bool,
    pub stop_at_feed: usize,
    pub max_alarm: u32,
    pub received: usize,
    pub grant: bool,
    pub wait_sites: usize,
    pub pairing: Option<u32>,
    pub request_stop: bool,
    pub package: Vec<u8>,
    pub handler_count: usize,
    strip_limit: u8,
    stepping: bool,
}

impl Replay {
    pub fn new(mask: u32, fault: &str, right: bool, keys_only: bool) -> Self {
        Self {
            keys_only,
            fault: fault.into(),
            right,
            reg: HashMap::from([
                (RESET, mask),
                (WD, 0),
                (WD + 12, 0),
                (WD + 16, 0),
                (WD + 28, 0),
                (WD + 8, u32::from(fault == "watchdog")),
                (CLK + 0x30, 2),
                (CLK + 0x34, 256),
                (CLK + 0x38, 4),
                (CLK + 0x44, 2),
                (0x40024004, if fault == "crystal" { 0 } else { 1 << 31 }),
                (USB, 0x80000001),
                (USB + 4, 4),
                (USB + 8, 100),
                (USB + 12, 0x55000),
            ]),
            reply: vec![2, 0x82],
            press: Some(15000),
            stop_at_feed: 2,
            max_alarm: 8000,
            wait_sites: 1,
            ..Self::default()
        }
    }

    pub fn watchdog_restart(&self, loader: &[u8], restart: &mut Self) {
        assert_eq!(self.reg[&WD], 0x47000000);
        assert_eq!(self.reg[&0x40012008], 0x1fffc);
        assert_eq!(self.reg[&(WD + 4)] / 2, 2_000_000);
        let marker = self.reg[&(WD + 28)];
        assert_eq!(
            marker.to_le_bytes(),
            if self.reg[&(WD + 8)] != 0 {
                *b"DFY0"
            } else {
                *b"DFY1"
            }
        );
        loader_decision(loader, &self.package, 200_000);
        assert_eq!(restart.right, self.right);
        restart.reg.insert(WD + 8, 1);
        restart.reg.insert(WD + 28, marker);
    }

    fn finish(&mut self) {
        let data = &self.tx;
        if self.ticks >= 20000 && self.selected == Some(21) && data.len() == 2 {
            self.idle_headers += 1;
        }
        if self.selected == Some(19) {
            self.pages.push(data.clone());
        } else if data == &[2, 1] {
            self.reply = vec![2, 0x80];
            self.grant = true;
        } else if data == &[2, 2] {
            self.reply = self.pending.pop_front().unwrap();
        } else if data.starts_with(&[0x22, 3]) {
            let cmd = data[2];
            assert_eq!(
                *data,
                slot(
                    cmd,
                    1 + u8::from(self.right),
                    &data[6..6 + usize::from(data[4])]
                )
            );
            match cmd {
                1 | 2 => self.pending.push_back(slot(cmd, 5, &[])),
                6 => {
                    assert!(!self.rows.is_empty(), "version before the first key report");
                    assert_eq!(data[4], 4, "scanner version length");
                    assert_eq!(data[9] >> 4, 0xa, "KeyHoarder version tag");
                }
                10 => {
                    self.rows.push(data[6..11].to_vec());
                    self.edges.push(self.ticks);
                    if self.rows.len() == 1 {
                        self.pending.extend([
                            slot(52, 5, &[1, 0, 0, 0]),
                            slot(20, 5, &[255; 4]),
                            slot(23, 5, &[0, 1, 2, 3, 4]),
                            slot(21, 5, &[0xf5, 0x92, 0x47, 0x24, 0, 0, 0, 0, 0, 0]),
                        ]);
                        if self.sleep_case {
                            self.pending.push_back(slot(4, 5, &[]));
                        }
                    } else if self.sleep_case && self.rows.len() == 2 {
                        self.pending.push_back(slot(20, 5, &[255; 4]));
                    }
                }
                _ => panic!("unexpected command {cmd}"),
            }
            self.grant = false;
            self.reply = vec![2, 0x80];
        } else {
            assert!(
                data == &[255; 2] || data == &[255; 34],
                "unexpected SPI transaction"
            );
            if !self.grant {
                self.reply = vec![2, if self.pending.is_empty() { 0x82 } else { 0x85 }];
            }
        }
        self.selected = None;
    }

    fn read(&mut self, addr: u32, size: usize) -> u32 {
        assert_eq!(size, 4);
        if addr == RESET + 8 {
            return 0x1ffffff & !self.reg[&RESET];
        }
        if addr == TIMER {
            if self.fault != "stopped" {
                self.ticks += 1;
            }
            if self.stepping && self.limit.is_some_and(|end| self.ticks >= end) {
                self.request_stop = true;
            }
            return self.ticks.wrapping_sub(18000);
        }
        if addr == SIO + 4 {
            let mut columns = 255;
            if let Some(switches) = &self.switches {
                for &(start, end, row, column) in switches {
                    if (start..end).contains(&self.ticks) && self.pins & (256 << row) == 0 {
                        columns &= !(1 << column);
                    }
                }
            } else if self
                .press
                .is_some_and(|t| (t..t + 15000).contains(&self.ticks))
                && self.pins & 256 == 0
            {
                columns -= 1;
            }
            return (u32::from(self.right) << 25) | columns;
        }
        if (addr == DMA + 12 || addr == DMA + 76)
            && let Some(t) = self.dma_end
        {
            if self.ticks < t {
                return 1 << 24;
            }
            self.dma_end = None;
        }
        if addr == SPI + 12 {
            return 2 | (u32::from(self.received < self.tx.len()) << 2);
        }
        if addr == SPI + 8 {
            let i = self.received;
            self.received += 1;
            return if self.selected == Some(21) {
                u32::from(*self.reply.get(i).unwrap_or(&255))
            } else {
                255
            };
        }
        if addr == PIO + 4 {
            return 1 << 24;
        }
        *self
            .reg
            .get(&addr)
            .unwrap_or_else(|| panic!("unknown register {addr:#x}"))
    }

    fn wait(&mut self, uc: &mut Unicorn<'_, ()>, address: u32, size: u32) {
        assert_eq!(uc.reg(PRIMASK), 1);
        assert_eq!(uc.word(0xe000e100), 0x2801);
        assert!(matches!(self.selected, None | Some(19)) && self.reg[&0x40054038] == 1);
        let delay = self.reg[&0x40054010]
            .wrapping_add(18000)
            .wrapping_sub(self.ticks);
        let boundary = self.paused_alarm.take() == Some((address, self.ticks));
        assert!(
            (delay > 0 || boundary) && delay <= self.max_alarm,
            "missed alarm {delay}"
        );
        let mut wake = self.ticks + delay;
        if self.reg[&0x40014100] != 0 {
            assert_eq!(self.reg[&0x40014100], 0x11111111);
            assert_eq!(self.pins & 0x1f00, 0);
            if let Some(switches) = &self.switches {
                for &(start, end, _, _) in switches {
                    if self.ticks < end {
                        wake = wake.min(start.max(self.ticks));
                    }
                }
            } else if let Some(t) = self.press
                && self.ticks < t
                && t <= wake
            {
                wake = t;
            }
        }
        if self.selected == Some(19) {
            assert_eq!(self.reg[&(DMA + 0x404)], 2);
            wake = wake.min(self.dma_end.expect("PWM interrupt"));
        }
        if let Some(t) = self.ready_at
            && self.ready_enabled
            && t <= wake
        {
            wake = t.max(self.ticks);
        }
        if let Some(end) = self.limit
            && end <= wake
        {
            if end == self.ticks + delay {
                self.paused_alarm = Some((address, end));
            }
            self.slept += end - self.ticks;
            self.ticks = end;
            uc.emu_stop().unwrap();
            return;
        }
        self.dma_wakes += usize::from(Some(wake) == self.dma_end);
        self.wakes += usize::from(Some(wake) == self.press);
        self.longest = self.longest.max(wake - self.ticks);
        self.slept += wake - self.ticks;
        self.ticks = wake;
        uc.set(PC, (address + size) | 1);
    }
    fn write(
        &mut self,
        uc: &mut Unicorn<'_, ()>,
        base: u32,
        addr: u32,
        size: usize,
        value: u32,
    ) -> bool {
        assert_eq!(size, 4);
        assert_eq!(uc.reg(PRIMASK), 1);
        if self.strip_limit == 0 {
            if [SIO + 20, SIO + 24, SIO + 36].contains(&addr) {
                assert_eq!(value & (3 << 13), 0);
            }
            assert_ne!(base, PIO);
        }
        if addr == SIO + 20 && value & (1 << 14) != 0 {
            assert_ne!(self.outputs & (1 << 14), 0);
            assert_eq!(self.pins & (1 << 14), 0);
            assert_eq!(self.reg[&(0x40014004 + 8 * 13)], 6);
            assert_eq!(self.reg[&PIO], 1);
            self.strip_start = Some(self.ticks);
        }
        if self.keys_only {
            if addr == SIO + 20 {
                assert_eq!(value & (1 << 15), 0);
            }
            if addr == SIO + 24 {
                assert_eq!(value & (1 << 19), 0);
            }
            assert!(!matches!(base, DMA | PIO));
        }
        self.writes += 1;
        if addr == SIO + 36 {
            self.outputs |= value;
        }
        if addr == SIO + 40 {
            self.outputs &= !value;
        }
        if addr == 0x40014004 + 8 * 22 && value == 1 {
            for pin in [18, 19, 21] {
                assert_eq!(self.reg.get(&(0x40014004 + 8 * pin)), Some(&5));
                assert_ne!(self.pins & self.outputs & (1 << pin), 0);
            }
        }
        let select = value == 1 << 19 || value == 1 << 21;
        if addr == SIO + 24 {
            assert_eq!(value & (1 << 18), 0);
            if select {
                assert_eq!(self.reg[&SPI], if value == 1 << 21 { 0xb87 } else { 0xb07 });
            }
        }
        self.reg.insert(addr, value);
        if addr == CLK + 0x303c && self.fault != "reference" {
            self.reg.insert(CLK + 0x44, 1);
        } else if addr == CLK + 0x3c && value == 1 && self.fault != "system" {
            self.reg.insert(CLK + 0x44, 2);
        } else if addr == RESET + 0x2000 {
            *self.reg.get_mut(&RESET).unwrap() |= value;
            if value == 1 << 13 {
                self.reg.insert(USB, 0);
            }
        } else if addr == RESET + 0x3000 {
            let blocked = match self.fault.as_str() {
                "reset" => 1 << 13,
                "io" => 1 << 5,
                "spi" => 1 << 16,
                _ => 0,
            };
            *self.reg.get_mut(&RESET).unwrap() &= !(value & !blocked);
        } else if (addr == SYS + 4 || addr == USB + 4) && value == 12 {
            let pll = addr - 4;
            assert_eq!(self.reg[&(pll + 8)], 100);
            if self.fault != if pll == SYS { "sys_pll" } else { "usb_pll" } {
                *self.reg.get_mut(&pll).unwrap() |= 1 << 31;
            }
        } else if addr == WD + 0x2c && self.fault != "tick" {
            self.reg.insert(addr, value | 1 << 10);
        } else if addr == WD + 4 {
            assert_eq!(value, 4_000_000);
            self.loads.push(self.ticks);
            if self.loads.len() == self.stop_at_feed {
                self.request_stop = true;
            }
        } else if addr == SIO + 24 {
            self.scans += usize::from(value == 256);
            self.pins &= !value;
            if select {
                assert!(self.selected.is_none());
                self.selected = Some(value.trailing_zeros());
                self.tx.clear();
                self.received = 0;
            }
        } else if addr == SIO + 20 {
            self.pins |= value;
            return self.selected.is_some_and(|pin| value == 1 << pin);
        } else if addr == SPI + 8 {
            assert!(self.selected.is_some());
            self.tx.push(value.try_into().unwrap());
        } else if [DMA + 12, DMA + 76, DMA + 140].contains(&addr) {
            let channel = addr - 12;
            let count = self.reg.insert(channel + 8, 0).unwrap();
            if channel == DMA {
                assert_eq!(self.reg[&(DMA + 76)] & (1 << 21), 0);
                self.dma_end = Some(self.ticks + 800);
                self.tx.extend(uc.read(self.reg[&channel], 200));
            } else if channel == DMA + 128 {
                assert!(self.ticks - self.strip_start.unwrap() >= 1000);
                assert_eq!(count, 53);
                assert_eq!(self.reg[&(channel + 4)], PIO + 16);
                let frame = uc.read(self.reg[&channel], 4 * count as usize);
                assert!(frame.iter().all(|&v| v <= self.strip_limit / 2));
                self.strips.push(frame);
            }
        }
        false
    }

    fn stop_if_requested(&mut self, uc: &mut Unicorn<'_, ()>) {
        if std::mem::take(&mut self.request_stop) {
            uc.emu_stop().unwrap();
        }
    }
}

pub struct Board<H> {
    pub b: Replay,
    pub h: H,
}

pub struct Session<H> {
    pub uc: Cpu,
    pub pc: u32,
    pub halt: u32,
    pub panic: u32,
    pub state: Rc<RefCell<Board<H>>>,
}

impl<H> Session<H> {
    pub fn run(&mut self, count: usize) {
        self.uc.run(self.pc, self.halt - 1, count);
        self.pc = self.uc.reg(PC) | 1;
    }

    pub fn advance(&mut self, end: u32) {
        self.state.borrow_mut().b.limit = Some(end);
        self.state.borrow_mut().b.stepping = true;
        self.run(200000);
        let ticks = self.state.borrow().b.ticks;
        assert_eq!(ticks, end, "stalled at {:#x}", self.pc);
    }

    pub fn stopped(&mut self, reason: u32) {
        let writes = self.state.borrow().b.writes;
        let sp = self.uc.reg(SP);
        self.uc.run(self.halt, FLASH, 128);
        assert_eq!(self.uc.reg(PC), self.halt + 1);
        assert_eq!(self.uc.reg(R0), reason);
        assert_eq!(self.uc.reg(PRIMASK), 1);
        assert_eq!(self.uc.reg(SP), sp);
        assert_eq!(self.state.borrow().b.writes, writes);
    }

    fn exceptions(&mut self) {
        let context = self.uc.context_init().unwrap();
        let writes = self.state.borrow().b.writes;
        let table = self.uc.word(0xe000ed08);
        for number in [2, 3, 11].into_iter().chain(14..48).chain([0]) {
            let target = if number == 0 {
                self.panic
            } else {
                self.uc.word(table + number * 4)
            };
            self.uc.set(IPSR, number);
            self.uc.set(PRIMASK, 0);
            self.uc.set(LR, 0xfffffff9);
            self.uc.set(SP, RAM + 0x3c000);
            self.uc.ctl_flush_tb().unwrap();
            self.uc.run(target, self.halt - 1, 16);
            assert_eq!(self.uc.reg(PC), self.halt - 1);
            self.stopped(if number == 0 { 255 } else { 64 + number });
            assert_eq!(self.uc.reg(SP), RAM + 0x3c000);
            assert_eq!(self.state.borrow().b.writes, writes);
            self.state.borrow_mut().b.handler_count += 1;
        }
        self.uc.context_restore(&context).unwrap();
        self.uc.ctl_flush_tb().unwrap();
    }
}

impl<H: Hooks + 'static> Board<H> {
    pub fn new(b: Replay, h: H) -> Self {
        Self { b, h }
    }

    pub fn start(
        mut self,
        loader: &[u8],
        elf: &[u8],
        inject: bool,
        strip: u8,
        command: bool,
    ) -> Session<H> {
        let mut uc = cpu();
        uc.write(RAM, &vec![0xa5; 0x42000]);
        uc.write(FLASH, loader);
        let layout = scanner::inspect(elf).unwrap();
        let entry = layout.entry;
        let bss = layout.bss;
        let meta = layout.metadata.unwrap();
        let [pc, halt, panic] =
            [192, 196, 200].map(|i| u32::from_le_bytes(meta[i..i + 4].try_into().unwrap()));
        self.b.strip_limit = if self.b.keys_only { 0 } else { strip };
        let current = if self.b.keys_only {
            0
        } else {
            key_current(strip)
        };
        self.b.package = layout.build(current, strip).unwrap();
        validate(&mut uc, &self.b.package);
        let state = Rc::new(RefCell::new(self));
        {
            let state_ref = state.borrow();
            let wait = [0xbf, 0xf3, 0x4f, 0x8f, 0x30, 0xbf];
            let mut sites = 0;
            for (i, _) in state_ref
                .b
                .package
                .windows(wait.len())
                .enumerate()
                .filter(|(_, w)| *w == wait)
            {
                let wfi = u64::from(FLASH + 0x5000 + i as u32 + 4);
                let s = state.clone();
                uc.add_code_hook(wfi, wfi, move |uc, addr, size| {
                    let Board { b, h } = &mut *s.borrow_mut();
                    b.wait(uc, addr as u32, size);
                    h.after_wait(b);
                    b.stop_if_requested(uc);
                })
                .unwrap();
                sites += 1;
            }
            assert_eq!(sites, state_ref.b.wait_sites, "unexpected DSB WFI count");
        }
        uc.map(0xe000e000, 4096, Prot::ALL);
        uc.map(RESET + 0x2000, 4096, Prot::ALL);
        uc.set(SP, RAM + 0x41000);
        let stop = (entry & !1) - FLASH;
        if command {
            jump(&mut uc, 0x6000, stop)
        } else {
            execute(&mut uc, 0x9cc, stop, 200)
        }
        assert_eq!(uc.word(0xe000ed08), FLASH + 0x6100);
        assert_eq!(uc.reg(SP), RAM + 0x40000);
        assert_eq!(uc.word(RESET + 0x2000) & 0x1ffffff, MASK);
        uc.mem_unmap(u64::from(RESET + 0x2000), 4096).unwrap();
        for (base, len) in [(0x40000000, 0x60000), (SIO, 4096), (DMA, 4096), (PIO, 4096)] {
            let r = state.clone();
            let w = state.clone();
            uc.mmio_map(
                u64::from(base),
                len,
                Some(move |uc: &mut Unicorn<'_, ()>, offset: u64, size: usize| {
                    let Board { b, h } = &mut *r.borrow_mut();
                    let addr = base + offset as u32;
                    let v = h.read(b, addr).unwrap_or_else(|| b.read(addr, size));
                    b.stop_if_requested(uc);
                    u64::from(v)
                }),
                Some(
                    move |uc: &mut Unicorn<'_, ()>, offset: u64, size: usize, value: u64| {
                        let Board { b, h } = &mut *w.borrow_mut();
                        let addr = base + offset as u32;
                        let value = value as u32;
                        if !h.write(b, addr, value) {
                            if b.write(uc, base, addr, size, value) && !h.finish(b) {
                                b.finish();
                                h.after_finish(b);
                            }
                            h.after_write(b);
                        }
                        b.stop_if_requested(uc);
                    },
                ),
            )
            .unwrap();
        }
        uc.mem_protect(0x2003b000, 4096, Prot::NONE).unwrap();
        let mut session = Session {
            uc,
            pc,
            halt,
            panic,
            state,
        };
        if inject {
            session.exceptions();
        }
        let uc = &mut session.uc;
        uc.run(entry, pc - 1, bss as usize + 20);
        assert_eq!(uc.reg(PC), pc - 1);
        assert_eq!(
            (uc.reg(R0), uc.reg(R1)),
            (u32::from(current), u32::from(strip))
        );
        assert_eq!(uc.reg(SP), RAM + 0x40000);
        assert_eq!(uc.reg(PRIMASK), 1);
        assert_eq!(uc.read(RAM, 192), [0xa5; 192]);
        assert_eq!(uc.read(RAM + 192, bss as usize), vec![0; bss as usize]);
        assert_eq!(uc.read(RAM + 192 + bss, 32), [0xa5; 32]);
        if let Some(pairing) = session.state.borrow().b.pairing {
            uc.map(0x101ff000, 4096, Prot::READ);
            uc.write(0x101ff000, &[255; 4096]);
            uc.put(0x101ff000, pairing);
        }
        session
    }

    pub fn run(
        self,
        loader: &[u8],
        elf: &[u8],
        expected: u32,
        inject: bool,
        strip: u8,
        command: bool,
    ) -> Session<H> {
        let mut session = self.start(loader, elf, inject, strip, command);
        session.run(30_000_000);
        if expected != 0 {
            assert_eq!(session.uc.reg(PC), session.halt - 1, "missed stop");
            session.stopped(expected);
            let state = session.state.borrow();
            let b = &state.b;
            assert!(b.pages.is_empty() && b.rows.is_empty());
            assert_eq!(b.loads.len(), usize::from(expected == 8));
            if expected == 1 {
                assert_eq!(b.writes, 0);
            }
        } else {
            session.state.borrow().b.check_runtime(strip);
            if inject {
                session.exceptions();
            }
            let stack = session.uc.read(0x2003c000, 16384);
            let used = stack.len() - stack.iter().take_while(|&&v| v == 0xa5).count();
            assert!(used < 16384);
        }
        session
    }
}
impl Replay {
    fn check_runtime(&self, strip: u8) {
        assert_eq!(self.loads.len(), 2);
        assert!((100000..110000).contains(&(self.loads[1] - self.loads[0])));
        assert_eq!(self.reg[&(SYS + 12)], 0x54000);
        assert_eq!(self.reg[&(USB + 12)], 0x55000);
        assert_eq!(self.reg[&(CLK + 0x48)], 0x840);
        assert_eq!(self.dma_wakes == 0, self.keys_only);
        if self.switches.is_some() {
            assert_eq!(
                self.rows,
                [
                    [0; 5],
                    [1, 0, 0, 0, 0],
                    [1, 1, 0, 0, 0],
                    [0, 1, 0, 0, 0],
                    [0; 5]
                ]
            );
            for (t, sent) in [17500, 23500, 31000, 41000]
                .into_iter()
                .zip(&self.edges[1..])
            {
                let min = if t == 17500 { 4000 } else { 3000 };
                assert!((min..min + 3000).contains(&(sent - t)));
            }
            assert!(self.scans < 40);
        } else if let Some(t) = self.press {
            assert_eq!(self.rows, [[0; 5], [1, 0, 0, 0, 0], [0; 5]]);
            assert!(self.wakes == 1 && self.scans < 32 && self.slept > 60000);
            assert!((3000..6000).contains(&(self.edges[1] - t)));
            assert!((3000..6000).contains(&(self.edges[2] - t - 15000)));
        } else {
            assert_eq!(self.rows, [[0; 5]]);
            assert_eq!((self.scans, self.wakes), (1, 0));
        }
        if self.sleep_case || (self.keys_only && self.press.is_none()) {
            assert!((6001..=8000).contains(&self.longest));
        } else {
            assert!(self.longest <= 1000);
        }
        if self.keys_only {
            assert!(self.pages.is_empty() && self.strips.is_empty());
        } else {
            assert_eq!(&self.pages.last().unwrap()[..6], &[80, 1, 0, 1, 2, 3]);
            assert_eq!(self.strips.is_empty(), strip == 0);
            let startup = [
                vec![0x52, 0, 0x28],
                vec![0x52, 2, 0xb3],
                vec![0x52, 1, key_current(strip)],
                [&[0x51, 1][..], &[255; 198]].concat(),
                [&[0x50, 1][..], &[0; 198]].concat(),
                vec![0x52, 0, 0x29],
            ];
            assert_eq!(self.pages[..6], startup);
            assert!(
                self.pages[6..]
                    .iter()
                    .all(|p| p.starts_with(&[0x50, 1]) && p.len() == 200)
            );
        }
    }
}
