//! Combine accepted callbacks before scanning the simulated keyboard.
use defy_core::{
    controller::Controller,
    wired::{Info, Port, Telemetry},
};
use defy_protocol::{ROWS, Side};

#[derive(Default)]
pub(crate) struct Inputs {
    cable: Telemetry,
    radio: Option<Telemetry>,
    connected: [bool; 2],
    rows: [u16; ROWS],
}

impl Inputs {
    pub fn wired(&mut self, controller: &mut Controller) -> [u16; ROWS] {
        self.cable = controller.telemetry();
        let ports = [Port::One, Port::Two].map(|p| controller.connected(p));
        self.connected = [Side::Left, Side::Right].map(|s| ports.contains(&Some(s)));
        self.merge(controller.matrix().rows(), controller.take_samples())
    }

    pub fn radio(&mut self, info: Telemetry, rows: [u16; ROWS], samples: [bool; 2]) -> [u16; ROWS] {
        self.radio = Some(info);
        self.merge(rows, samples)
    }

    fn merge(&mut self, rows: [u16; ROWS], samples: [bool; 2]) -> [u16; ROWS] {
        let radio = self.radio.unwrap_or_default();
        for (i, online) in [radio.left.connected, radio.right.connected]
            .into_iter()
            .enumerate()
        {
            let mask = 0xffu16 << (8 * i);
            if !self.connected[i] && !online {
                for row in &mut self.rows {
                    *row &= !mask;
                }
            } else if samples[i] {
                for (saved, row) in self.rows.iter_mut().zip(rows) {
                    *saved = (*saved & !mask) | (row & mask);
                }
            }
        }
        self.rows
    }

    pub fn telemetry(&self) -> Telemetry {
        let Some(radio) = self.radio else {
            return self.cable;
        };
        let preferred = |cable: Info, radio: Info, connected: bool| {
            if connected {
                Info {
                    level: cable.level.or(radio.level),
                    status: cable.status.or(radio.status),
                    ..cable
                }
            } else {
                radio
            }
        };
        Telemetry {
            left: preferred(self.cable.left, radio.left, self.connected[0]),
            right: preferred(self.cable.right, radio.right, self.connected[1]),
        }
    }
}
