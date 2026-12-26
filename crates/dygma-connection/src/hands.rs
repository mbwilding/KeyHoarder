//! Track the active link and pressed keys for each half across transport changes.
use dygma_protocol::{Error, Packet, ROWS, Side};

#[derive(Default)]
pub struct Hands {
    pub connections: [[u8; 3]; 2],
    pub rows: [[u8; ROWS]; 2],
}

fn index(side: Side) -> usize {
    match side {
        Side::Left => 0,
        Side::Right => 1,
    }
}

const RELAY: usize = 0;
const CABLE: usize = 1;
const RF: usize = 2;

fn route(device: u8) -> Option<(usize, usize)> {
    match device {
        1 | 2 => Some((usize::from(device - 1), CABLE)),
        3 | 4 => Some((usize::from(device - 3), RF)),
        9 | 10 => Some((usize::from(device - 9), RELAY)),
        _ => None,
    }
}

impl Hands {
    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pub fn matrix(&self) -> dygma_split_link::Matrix {
        let mut matrix = dygma_split_link::Matrix::default();
        for side in [Side::Left, Side::Right] {
            matrix.update(side, self.rows(side));
        }
        matrix
    }

    pub fn connected(&mut self, device: u8, ble: bool) {
        if let Some((hand, slot)) = route(device) {
            self.connections[hand][slot] = if slot == CABLE && ble {
                device + 8
            } else {
                device
            };
        }
    }

    pub fn preferred(&self, side: Side) -> Option<u8> {
        self.connections[index(side)]
            .iter()
            .copied()
            .find(|id| *id != 0)
    }

    pub fn disconnected(&mut self, device: u8) -> [bool; 2] {
        if let Some((hand, slot)) = route(device) {
            self.connections[hand][slot] = 0;
            if slot == RELAY {
                self.connections[hand][CABLE] = 0;
            }
        }
        core::array::from_fn(|hand| self.release_unconnected(hand))
    }

    fn release_unconnected(&mut self, hand: usize) -> bool {
        if self.connections[hand] != [0; 3] || self.rows[hand] == [0; ROWS] {
            return false;
        }
        self.rows[hand] = [0; ROWS];
        true
    }

    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pub fn detach_rf(&mut self, side: Side) -> bool {
        let hand = index(side);
        if self.connections[hand][RF] == 0 {
            return false;
        }
        self.connections[hand][RF] = 0;
        self.release_unconnected(hand)
    }

    pub fn keys(&mut self, packet: Packet<'_>) -> Result<bool, Error> {
        self.keys_after_handover(packet, &mut [0; ROWS])
    }

    pub fn keys_after_handover(
        &mut self,
        packet: Packet<'_>,
        released: &mut [u8; ROWS],
    ) -> Result<bool, Error> {
        let (side, mut rows) = packet.key_state()?;
        for (latched, row) in released.iter_mut().zip(&mut rows) {
            *latched &= *row;
            *row &= !*latched;
        }
        let saved = &mut self.rows[index(side)];
        let changed = *saved != rows;
        *saved = rows;
        Ok(changed)
    }

    pub fn rows(&self, side: Side) -> [u8; ROWS] {
        self.rows[index(side)]
    }
}

#[cfg(any(feature = "host-model", feature = "rf-replay"))]
impl keyboard_links::Radio<ROWS> for Hands {
    fn preferred(&self, side: Side) -> Option<keyboard_links::Link> {
        use keyboard_links::Link;
        match route(self.preferred(side)?)?.1 {
            CABLE => Some(Link::Cable),
            RF => Some(Link::Radio),
            RELAY => Some(Link::Bluetooth),
            _ => None,
        }
    }
    fn rows(&self) -> [u16; ROWS] {
        self.matrix().rows()
    }
}
