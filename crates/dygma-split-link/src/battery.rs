//! Battery callbacks and Focus refresh timing from the wireless Neuron.
use dygma_protocol::{BATTERY_UNAVAILABLE, Side};

pub fn reading(value: u8) -> Option<u8> {
    (value != BATTERY_UNAVAILABLE).then_some(value)
}

const DISCONNECTED: u8 = 4;
const GRACE_MS: u32 = 3000;
const REQUEST_MS: u32 = 1500;

#[derive(Clone, Copy)]
pub struct Filter {
    last: u8,
    count: u8,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            last: DISCONNECTED,
            count: 0,
        }
    }
}

impl Filter {
    pub fn observe(&mut self, side: Side, status: u8) -> Option<u8> {
        if status == BATTERY_UNAVAILABLE {
            *self = Self::default();
            return Some(status);
        }
        if self.last != status {
            self.last = status;
            self.count = u8::from(side == Side::Right);
            return None;
        }
        self.count += 1;
        if self.count == 4 {
            self.count = 0;
            Some(status)
        } else {
            None
        }
    }
}

pub struct Battery {
    pub level: u8,
    pub status: u8,
    measured: bool,
    filter: Filter,
    disconnect: Option<u32>,
    requested: Option<u32>,
}

impl Default for Battery {
    fn default() -> Self {
        Self {
            level: 100,
            status: DISCONNECTED,
            measured: false,
            filter: Filter::default(),
            disconnect: None,
            requested: None,
        }
    }
}

impl Battery {
    pub fn readings(&self) -> (Option<u8>, Option<u8>) {
        (self.measured.then_some(self.level), reading(self.status))
    }

    pub fn level_sample(&mut self, level: u8) {
        self.measured = level <= 100;
        self.level = level;
        self.disconnect = None;
    }
    pub fn status_sample(&mut self, side: Side, status: u8) {
        if let Some(value) = self.filter.observe(side, status) {
            self.status = value;
        }
        self.disconnect = None;
        self.requested = None;
    }
    pub fn disconnected(&mut self, now: u32) {
        self.measured = false;
        self.level = 100;
        self.filter = Filter::default();
        self.disconnect = Some(now);
        // Stock resets the timestamp without clearing the pending request.
        if self.requested.is_some() {
            self.requested = Some(0);
        }
    }
    pub fn request_status(&mut self, now: u32) -> u8 {
        self.requested = Some(now);
        self.status
    }
    pub fn tick(&mut self, side: Side, now: u32) -> bool {
        if self
            .disconnect
            .is_some_and(|start| now.wrapping_sub(start) >= GRACE_MS)
        {
            self.status = DISCONNECTED;
            self.disconnect = None;
        }
        if side == Side::Left
            && self
                .requested
                .is_some_and(|start| now.wrapping_sub(start) >= REQUEST_MS)
        {
            self.requested = None;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_sample_counts_immediately_only_on_right() {
        for (side, required) in [(Side::Left, 5), (Side::Right, 4)] {
            let mut battery = Battery::default();
            for value in [0, 1, 2, 0] {
                for _ in 1..required {
                    battery.status_sample(side, value);
                    assert_ne!(battery.status, value);
                }
                battery.status_sample(side, value);
                assert_eq!(battery.status, value);
            }
        }
    }

    #[test]
    fn repeated_reads_postpone_only_the_left_broadcast() {
        for side in [Side::Left, Side::Right] {
            let mut b = Battery::default();
            b.request_status(0);
            b.request_status(1499);
            assert!(!b.tick(side, 1500));
            assert!(!b.tick(side, 2998));
            assert_eq!(b.tick(side, 2999), side == Side::Left);
            assert!(!b.tick(side, 4499));
            b.request_status(4500);
            b.status_sample(side, 0);
            assert!(!b.tick(side, 6000));
        }
    }

    #[test]
    fn a_level_sample_cancels_grace_but_not_a_refresh() {
        let mut b = Battery::default();
        for _ in 0..5 {
            b.status_sample(Side::Left, 1);
        }
        b.disconnected(100);
        assert_eq!((b.level, b.status), (100, 1));
        b.request_status(200);
        b.level_sample(72);
        assert!(b.tick(Side::Left, 1700));
        assert!(!b.tick(Side::Left, 3100));
        assert_eq!((b.level, b.status), (72, 1));
        b.request_status(3200);
        b.disconnected(3201);
        assert!(b.tick(Side::Left, 3201));
        assert!(!b.tick(Side::Left, 6200));
        assert_eq!(b.status, 1);
        assert!(!b.tick(Side::Left, 6201));
        assert_eq!(b.status, 4);
    }
}
