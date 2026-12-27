use crate::{
    Info, Link, Port, Sample, Side, Telemetry,
    battery::{Battery, Policy},
};

pub trait Wired {
    fn telemetry(&self) -> Telemetry;
    fn connected(&self, port: Port) -> Option<Side>;
    fn take_samples(&mut self) -> (u32, [Option<Sample>; 2]);
    fn battery_policy(&self, side: Side) -> Policy;
}

pub trait Radio<const ROWS: usize> {
    fn preferred(&self, side: Side) -> Option<Link>;
    fn rows(&self) -> [u16; ROWS];
}

pub struct Inputs<const ROWS: usize, const COLUMNS: usize> {
    cable: Telemetry,
    radio: Option<[Option<Link>; 2]>,
    sockets: [Option<usize>; 2],
    retiring_cable: [bool; 2],
    rows: [u16; ROWS],
    pub battery: [Battery; 2],
    now: u32,
}

impl<const ROWS: usize, const COLUMNS: usize> Default for Inputs<ROWS, COLUMNS> {
    fn default() -> Self {
        const {
            assert!(COLUMNS > 0 && COLUMNS <= 16 && COLUMNS.is_multiple_of(2));
        }
        Self {
            cable: Telemetry::new(),
            radio: None,
            sockets: [None; 2],
            retiring_cable: [false; 2],
            rows: [0; ROWS],
            battery: Default::default(),
            now: 0,
        }
    }
}

impl<const ROWS: usize, const COLUMNS: usize> Inputs<ROWS, COLUMNS> {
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

    pub fn wired(&mut self, controller: &mut impl Wired, rows: [u16; ROWS]) -> [u16; ROWS] {
        self.cable = controller.telemetry();
        let ports = [Port::One, Port::Two].map(|p| controller.connected(p));
        self.sockets = [Side::Left, Side::Right].map(|s| ports.iter().position(|&p| p == Some(s)));
        let (now, samples) = controller.take_samples();
        self.now = now;
        for (i, sample) in samples.into_iter().enumerate() {
            let Some(sample) = sample else { continue };
            let retiring = core::mem::take(&mut self.retiring_cable[i]);
            match sample {
                Sample::Level(level, mv) => self.battery[i].level_sample(level, mv),
                Sample::Status(status) => self.battery[i].status_sample(
                    controller.battery_policy([Side::Left, Side::Right][i]),
                    status,
                ),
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

    pub fn before_reporting(&mut self, now: u32, policies: [Policy; 2]) -> bool {
        self.now = now;
        self.battery[0].tick(policies[0], now) | self.battery[1].tick(policies[1], now)
    }

    pub fn radio(&mut self, hands: &impl Radio<ROWS>, samples: [bool; 2]) -> [u16; ROWS] {
        self.radio = Some([Side::Left, Side::Right].map(|s| hands.preferred(s)));
        self.merge(hands.rows(), samples)
    }

    fn merge(&mut self, rows: [u16; ROWS], samples: [bool; 2]) -> [u16; ROWS] {
        let radio = self.radio.unwrap_or_default();
        for (i, device) in radio.into_iter().enumerate() {
            let mask = ((1u16 << (COLUMNS / 2)) - 1) << ((COLUMNS / 2) * i);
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
                    link: radio[i].unwrap_or_default(),
                    connected: radio[i].is_some(),
                    ..Info::default()
                }
            };
            (info.level, info.status) = self.battery[i].readings();
            #[cfg(feature = "voltage")]
            {
                info.millivolts = self.battery[i].millivolts;
            }
            info
        });
        Telemetry { left, right }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLICY: Policy = Policy {
        count_first: true,
        status_samples: 1,
        refresh: true,
        grace_ms: 30,
        request_ms: 20,
    };

    struct Cable;
    impl Wired for Cable {
        fn telemetry(&self) -> Telemetry {
            let mut t = Telemetry::default();
            t.left.connected = true;
            t
        }
        fn connected(&self, port: Port) -> Option<Side> {
            (port == Port::Two).then_some(Side::Left)
        }
        fn take_samples(&mut self) -> (u32, [Option<Sample>; 2]) {
            (42, [Some(Sample::Keys), None])
        }
        fn battery_policy(&self, _: Side) -> Policy {
            POLICY
        }
    }

    struct Remote(Option<Link>);
    impl Radio<4> for Remote {
        fn preferred(&self, side: Side) -> Option<Link> {
            if side == Side::Right { self.0 } else { None }
        }
        fn rows(&self) -> [u16; 4] {
            [0xfff; 4]
        }
    }

    #[test]
    fn narrow_split_preserves_the_other_hand_on_takeover_and_loss() {
        let mut inputs = Inputs::<4, 12>::default();
        assert_eq!(inputs.wired(&mut Cable, [1; 4]), [1; 4]);
        assert_eq!(inputs.plugged_in([false, true]), [true, false]);
        assert_eq!(
            inputs.radio(&Remote(Some(Link::Radio)), [false, true]),
            [0xfc1; 4]
        );
        assert_eq!(inputs.wired(&mut Cable, [2; 4]), [0xfc2; 4]);
        assert_eq!(inputs.telemetry().right.link, Link::Radio);
        assert_eq!(inputs.radio(&Remote(None), [false; 2]), [2; 4]);
        assert!(!inputs.telemetry().right.connected);
    }

    #[test]
    fn a_delayed_disconnect_does_not_drop_the_replacement_links_battery() {
        struct Detached;
        impl Wired for Detached {
            fn telemetry(&self) -> Telemetry {
                Telemetry::new()
            }
            fn connected(&self, _: Port) -> Option<Side> {
                None
            }
            fn take_samples(&mut self) -> (u32, [Option<Sample>; 2]) {
                (44, [None, Some(Sample::Disconnect)])
            }
            fn battery_policy(&self, _: Side) -> Policy {
                POLICY
            }
        }
        let mut inputs = Inputs::<4, 12>::default();
        inputs.rf_takeover(1, 42);
        inputs.radio(&Remote(Some(Link::Bluetooth)), [false, true]);
        inputs.battery[1].level_sample(41, 3805);
        inputs.wired(&mut Detached, [0; 4]);
        assert_eq!(inputs.telemetry().right.level, Some(41));
        assert_eq!(inputs.telemetry().right.link, Link::Bluetooth);
        inputs.wired(&mut Detached, [0; 4]);
        assert_eq!(inputs.telemetry().right.level, None);
        inputs.radio(&Remote(None), [false; 2]);
        assert!(!inputs.telemetry().right.connected);
    }
}
