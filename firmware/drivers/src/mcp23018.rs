//! MCP23018 matrix scanning with seven strobes and six inputs.

use crate::Bus;

pub const ADDRESS: u8 = 0x20;
pub const RETRY_MS: u32 = 100;
pub const VERIFY_MS: u32 = 100;

const GPIOA: u8 = 0x12;
const GPIOB: u8 = 0x13;
/// Registers 0x00 to 0x0d: port A all outputs, port B's six sense lines inputs with pull-ups,
/// no inversion and no interrupts.
const SETUP: [u8; 14] = [0x00, 0x3f, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x00, 0x3f];

#[derive(Default)]
pub struct Expander<const A7_HIGH: bool> {
    up: bool,
    due: u32,
    status: u8,
}

impl<const A7_HIGH: bool> Expander<A7_HIGH> {
    const RELEASED: u8 = if A7_HIGH { 0xff } else { 0x7f };
    pub fn status(&mut self, bus: &mut impl Bus, now: u32, bits: u8) {
        if self.up && self.status != bits {
            let pins = !bits.reverse_bits() & 0xc0;
            if bus.write(ADDRESS, &[GPIOB, pins]) {
                self.status = bits;
            } else {
                self.fail(now);
            }
        }
    }

    pub fn up(&self) -> bool {
        self.up
    }

    pub fn fail(&mut self, now_ms: u32) {
        self.up = false;
        self.status = 0;
        self.due = now_ms.wrapping_add(RETRY_MS);
    }

    fn verified(bus: &mut impl Bus) -> bool {
        let mut read = [0xff; SETUP.len()];
        bus.read(ADDRESS, 0, &mut read) && read == SETUP
    }

    fn set_up(bus: &mut impl Bus) -> bool {
        let mut setup = [0; SETUP.len() + 1];
        setup[1..].copy_from_slice(&SETUP);
        bus.write(ADDRESS, &[GPIOA, Self::RELEASED, 0xc0])
            && bus.write(ADDRESS, &setup)
            && Self::verified(bus)
    }

    /// Run once before each scan. Sets the expander up when it is absent and a retry is due,
    /// and checks its configuration now and then while it is present.
    pub fn service(&mut self, bus: &mut impl Bus, now_ms: u32) -> bool {
        if now_ms.wrapping_sub(self.due) < u32::MAX / 2 {
            let ok = if self.up {
                Self::verified(bus)
            } else {
                Self::set_up(bus)
            };
            if ok {
                self.up = true;
                self.due = now_ms.wrapping_add(VERIFY_MS);
            } else {
                self.fail(now_ms);
            }
        }
        self.up
    }

    /// Pulls one strobe line low. False when the half is absent, so nothing was sent.
    pub fn select(&mut self, bus: &mut impl Bus, now_ms: u32, strobe: usize) -> bool {
        if self.up && !bus.write(ADDRESS, &[GPIOA, Self::RELEASED & !(1 << strobe)]) {
            self.fail(now_ms);
        }
        self.up
    }

    pub fn sense(&mut self, bus: &mut impl Bus, now_ms: u32) -> Option<u8> {
        if !self.up {
            return None;
        }
        let mut port = [0xff];
        if bus.read(ADDRESS, GPIOB, &mut port) {
            Some(port[0])
        } else {
            self.fail(now_ms);
            None
        }
    }
}
