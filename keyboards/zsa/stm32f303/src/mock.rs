//! The switches, the expander and the LED drivers as the firmware sees them, for tests.

use crate::{
    Bus, expander, lighting,
    scan::Left,
    wiring::{ELECTRICAL, ELECTRICAL_COLUMNS, ELECTRICAL_ROWS, KEYS},
};
use core::cell::Cell;

const REGISTERS: usize = 0x16;
const POWER_ON: [u8; REGISTERS] = {
    let mut registers = [0; REGISTERS];
    registers[0] = 0xff;
    registers[1] = 0xff;
    registers
};

pub struct Wires {
    /// Closed switches, one bit per key in the vendor's key order.
    pub pressed: Cell<u128>,
    pub unplugged: Cell<bool>,
    /// Pulls the cable after this many more transfers.
    pub fail_after: Cell<Option<u32>>,
    pub transfers: Cell<u32>,
    pub settles: Cell<u32>,
    /// Whether each LED driver is running, once it has been told.
    pub leds: Cell<[Option<bool>; 2]>,
    pub pwm: Cell<[[u8; 144]; 2]>,
    pages: Cell<[u8; 2]>,
    registers: Cell<[u8; REGISTERS]>,
    row: Cell<Option<usize>>,
}

impl Default for Wires {
    fn default() -> Self {
        Self {
            pressed: Cell::default(),
            unplugged: Cell::default(),
            fail_after: Cell::default(),
            transfers: Cell::default(),
            settles: Cell::default(),
            leds: Cell::default(),
            pwm: Cell::new([[0; 144]; 2]),
            pages: Cell::default(),
            registers: Cell::new(POWER_ON),
            row: Cell::default(),
        }
    }
}

impl Wires {
    /// Reconnects the right half, which powers up with its reset values.
    pub fn plug_in(&self) {
        self.unplugged.set(false);
        self.registers.set(POWER_ON);
        let mut pwm = self.pwm.get();
        pwm[1].fill(0);
        self.pwm.set(pwm);
        let mut leds = self.leds.get();
        leds[1] = None;
        self.leds.set(leds);
    }

    pub fn status_pins(&self) -> u8 {
        self.registers.get()[0x15] & 0xc0
    }

    pub fn status_leds_off(&self) -> bool {
        let registers = self.registers.get();
        registers[1] & 0xc0 == 0 && registers[0x15] & 0xc0 == 0xc0
    }

    pub fn is_set_up(&self) -> bool {
        self.registers.get()[..14] == [0, 0x3f, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x3f]
    }

    /// Turns the strobe lines into inputs, as a glitch on the bus might.
    pub fn corrupt_direction(&self) {
        let mut registers = self.registers.get();
        registers[0] = 0xff;
        self.registers.set(registers);
    }

    fn answers(&self, address: u8) -> bool {
        self.transfers.set(self.transfers.get() + 1);
        match self.fail_after.get() {
            Some(0) => {
                self.fail_after.set(None);
                self.unplugged.set(true);
            }
            Some(left) => self.fail_after.set(Some(left - 1)),
            None => {}
        }
        address == lighting::LEFT || !self.unplugged.get()
    }

    fn port_b(&self) -> u8 {
        let registers = self.registers.get();
        let (direction, pull_ups, latch) = (registers[1], registers[0x0d], registers[0x15]);
        let mut value = latch & !direction | pull_ups & direction;
        for (key, &(row, column)) in ELECTRICAL.iter().enumerate().skip(KEYS / 2) {
            let line = ELECTRICAL_ROWS - 1 - usize::from(row);
            let strobe = ELECTRICAL_COLUMNS - 1 - usize::from(column);
            let low = (registers[0] | registers[0x14]) & 1 << strobe == 0;
            if self.pressed.get() & 1 << key != 0 && low {
                value &= !(direction & 1 << line);
            }
        }
        value
    }
}

impl Bus for &Wires {
    fn write(&mut self, address: u8, bytes: &[u8]) -> bool {
        if !self.answers(address) {
            return false;
        }
        let (&register, data) = bytes.split_first().unwrap();
        if address == expander::ADDRESS {
            let mut registers = self.registers.get();
            for (i, &byte) in data.iter().enumerate() {
                let register = (usize::from(register) + i) % REGISTERS;
                registers[register + 2 * usize::from(register >> 1 == 9)] = byte;
            }
            self.registers.set(registers);
            return true;
        }
        let chip = usize::from(address == lighting::RIGHT);
        let mut pages = self.pages.get();
        if register == 0xfd {
            pages[chip] = data[0];
            self.pages.set(pages);
        } else if pages[chip] == 0 && (0x24..=0xb3).contains(&register) {
            let at = usize::from(register - 0x24);
            let mut pwm = self.pwm.get();
            pwm[chip][at..at + data.len()].copy_from_slice(data);
            self.pwm.set(pwm);
        } else if (pages[chip], register) == (0x0b, 0x0a) {
            let mut leds = self.leds.get();
            leds[chip] = Some(data[0] != 0);
            self.leds.set(leds);
        }
        true
    }

    fn read(&mut self, address: u8, register: u8, out: &mut [u8]) -> bool {
        assert_eq!(address, expander::ADDRESS);
        if !self.answers(address) {
            return false;
        }
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = match (usize::from(register) + i) % REGISTERS {
                0x13 => self.port_b(),
                register => self.registers.get()[register],
            };
        }
        true
    }
}

impl Left for &Wires {
    fn drive(&mut self, row: usize, high: bool) {
        assert_eq!(self.row.get().is_some(), !high, "one row at a time");
        self.row.set(high.then_some(row));
    }

    fn columns(&mut self) -> u8 {
        let row = self.row.get().expect("a row is driven while reading");
        ELECTRICAL[..KEYS / 2]
            .iter()
            .enumerate()
            .filter(|&(key, &(r, _))| usize::from(r) == row && self.pressed.get() & 1 << key != 0)
            .fold(0, |columns, (_, &(_, column))| columns | 1 << column)
    }

    fn settle(&mut self) {
        self.settles.set(self.settles.get() + 1);
    }
}
