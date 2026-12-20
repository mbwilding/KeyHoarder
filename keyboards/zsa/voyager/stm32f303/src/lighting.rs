//! The two IS31FL3731 LED drivers. Lighting is not driven yet, so both are put into software
//! shutdown, which also clears whatever a previous firmware left lit.

use crate::Bus;

pub const LEFT: u8 = 0x74;
pub const RIGHT: u8 = 0x77;

const COMMAND: u8 = 0xfd;
const FUNCTION_PAGE: u8 = 0x0b;
const SHUTDOWN: u8 = 0x0a;

pub fn shut_down(bus: &mut impl Bus, address: u8) -> bool {
    bus.write(address, &[COMMAND, FUNCTION_PAGE]) && bus.write(address, &[SHUTDOWN, 0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::Wires;

    #[test]
    fn shutdown_selects_the_function_page_first() {
        let wires = Wires::default();
        assert!(shut_down(&mut &wires, LEFT));
        assert_eq!(wires.leds.get(), [Some(false), None]);
        wires.unplugged.set(true);
        assert!(!shut_down(&mut &wires, RIGHT));
        wires.unplugged.set(false);
        assert!(shut_down(&mut &wires, RIGHT));
        assert_eq!(wires.leds.get(), [Some(false); 2]);
    }
}
