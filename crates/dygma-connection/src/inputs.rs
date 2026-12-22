//! Combine accepted callbacks before scanning the simulated keyboard.
use dygma_protocol::{ROWS, Side};
use dygma_split_link::{
    battery::Battery,
    controller::Controller,
    wired::{Info, Port, Sample, Telemetry},
};

#[derive(Default)]
pub struct Inputs {
    cable: Telemetry,
    radio: Option<[Option<u8>; 2]>,
    sockets: [Option<usize>; 2],
    rows: [u16; ROWS],
    pub battery: [Battery; 2],
    now: u32,
}

impl Inputs {
    pub fn registered(&self) -> [bool; 2] {
        [self.cable.left.connected, self.cable.right.connected]
    }

    pub fn plugged_in(&self, connectors: [bool; 2]) -> [bool; 2] {
        let registered = self.registered();
        core::array::from_fn(|i| registered[i] && self.sockets[i].is_none_or(|p| connectors[p]))
    }

    pub fn wired(&mut self, controller: &mut Controller, rows: [u16; ROWS]) -> [u16; ROWS] {
        self.cable = controller.telemetry();
        let ports = [Port::One, Port::Two].map(|p| controller.connected(p));
        self.sockets = [Side::Left, Side::Right].map(|s| ports.iter().position(|&p| p == Some(s)));
        let (now, samples) = controller.take_samples();
        self.now = now;
        for (i, sample) in samples.into_iter().enumerate() {
            match sample {
                Some(Sample::Level(level)) => self.battery[i].level_sample(level),
                Some(Sample::Status(status)) => {
                    self.battery[i].status_sample([Side::Left, Side::Right][i], status)
                }
                Some(Sample::Disconnect) => self.battery[i].disconnected(now),
                _ => (),
            }
        }
        if self.radio.is_none() {
            self.rows = rows;
            return rows;
        }
        self.merge(rows, samples.map(|s| matches!(s, Some(Sample::Keys))))
    }

    pub fn request(&mut self, side: Side) {
        self.battery[usize::from(side == Side::Right)].request_status(self.now);
    }

    pub fn before_reporting(&mut self, now: u32) -> bool {
        self.now = now;
        self.battery[0].tick(Side::Left, now) | self.battery[1].tick(Side::Right, now)
    }

    pub fn radio(&mut self, hands: &super::hands::Hands, samples: [bool; 2]) -> [u16; ROWS] {
        self.radio = Some([Side::Left, Side::Right].map(|s| hands.preferred(s)));
        self.merge(hands.matrix().rows(), samples)
    }

    fn merge(&mut self, rows: [u16; ROWS], samples: [bool; 2]) -> [u16; ROWS] {
        let radio = self.radio.unwrap_or_default();
        for (i, device) in radio.into_iter().enumerate() {
            let mask = 0xffu16 << (8 * i);
            if self.sockets[i].is_none() && device.is_none() {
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
        let [left, right] = core::array::from_fn(|i| {
            let mut info = if self.sockets[i].is_some() {
                [self.cable.left, self.cable.right][i]
            } else {
                Info {
                    wireless_device: radio[i],
                    connected: radio[i].is_some(),
                    ..Info::default()
                }
            };
            info.level = Some(self.battery[i].level);
            info.status = Some(self.battery[i].status);
            info
        });
        Telemetry { left, right }
    }
}
