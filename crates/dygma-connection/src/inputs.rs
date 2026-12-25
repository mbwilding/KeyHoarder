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
    retiring_cable: [bool; 2],
    rows: [u16; ROWS],
    pub battery: [Battery; 2],
    now: u32,
}

impl Inputs {
    pub fn now_ms(&self) -> u32 {
        self.now
    }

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
            let Some(sample) = sample else { continue };
            let retiring = core::mem::take(&mut self.retiring_cable[i]);
            match sample {
                Sample::Level(level) => self.battery[i].level_sample(level),
                Sample::Status(status) => {
                    self.battery[i].status_sample([Side::Left, Side::Right][i], status)
                }
                Sample::Disconnect if !retiring => self.battery[i].disconnected(now),
                _ => (),
            }
        }
        if self.radio.is_none() {
            self.rows = rows;
            return rows;
        }
        self.merge(rows, samples.map(|s| matches!(s, Some(Sample::Keys))))
    }

    pub fn rf_takeover(&mut self, i: usize, now: u32) {
        self.retiring_cable[i] = true;
        self.battery[i].disconnected(now);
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
            (info.level, info.status) = self.battery[i].readings();
            info
        });
        Telemetry { left, right }
    }
}

#[test]
fn rf_clears_missing_samples_and_resets_the_charge_filter_on_loss() {
    use crate::{hands::Hands, samples};
    use dygma_protocol::{BATTERY_UNAVAILABLE, Packet};
    use dygma_split_link::wired::{BATTERY_LEVEL, BATTERY_STATUS};

    let mut inputs = Inputs::default();
    let mut hands = Hands::default();
    hands.connected(3, false);
    hands.connected(4, false);
    inputs.radio(&hands, [false; 2]);
    assert_eq!(inputs.telemetry().right.level, None);
    let send = |inputs: &mut Inputs, command, value| {
        samples::apply(
            inputs.now,
            Side::Right,
            &mut inputs.battery[1],
            Packet {
                command,
                device: 4,
                more: false,
                payload: &[value],
            },
        )
        .unwrap();
    };
    inputs.battery[0].level_sample(87);
    send(&mut inputs, BATTERY_LEVEL, 100);
    for _ in 0..4 {
        send(&mut inputs, BATTERY_STATUS, 1);
    }
    assert_eq!(inputs.telemetry().right.status, Some(1));
    send(&mut inputs, BATTERY_LEVEL, BATTERY_UNAVAILABLE);
    assert_eq!(inputs.telemetry().right.level, None);
    assert_eq!(inputs.telemetry().right.status, Some(1));
    send(&mut inputs, BATTERY_STATUS, BATTERY_UNAVAILABLE);
    send(&mut inputs, BATTERY_LEVEL, 100);
    for _ in 0..3 {
        send(&mut inputs, BATTERY_STATUS, 0);
        assert_eq!(inputs.telemetry().right.status, None);
    }
    send(&mut inputs, BATTERY_STATUS, 0);
    let t = inputs.telemetry();
    assert!(t.right.connected);
    assert_eq!(
        (t.left.level, t.right.level, t.right.status),
        (Some(87), Some(100), Some(0))
    );
    inputs.battery[1].disconnected(100);
    assert_eq!(inputs.telemetry().right.level, None);
}
