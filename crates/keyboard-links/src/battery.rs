/// Disconnected in the configuration protocol.
pub const DISCONNECTED: u8 = 4;

#[derive(Clone, Copy)]
pub struct Policy {
    pub count_first: bool,
    pub status_samples: u8,
    pub refresh: bool,
    pub grace_ms: u32,
    pub request_ms: u32,
}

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
    pub fn observe(&mut self, policy: Policy, status: Option<u8>) -> bool {
        let Some(status) = status else {
            *self = Self::default();
            return true;
        };
        if self.last != status {
            self.last = status;
            self.count = 0;
            if !policy.count_first {
                return false;
            }
        }
        self.count += 1;
        if self.count >= policy.status_samples {
            self.count = 0;
            true
        } else {
            false
        }
    }
}

pub struct Battery {
    pub level: u8,
    pub status: Option<u8>,
    pub millivolts: u16,
    measured: bool,
    filter: Filter,
    disconnect: Option<u32>,
    requested: Option<u32>,
}

impl Default for Battery {
    fn default() -> Self {
        Self {
            level: 100,
            status: Some(DISCONNECTED),
            millivolts: 0,
            measured: false,
            filter: Filter::default(),
            disconnect: None,
            requested: None,
        }
    }
}

impl Battery {
    pub fn readings(&self) -> (Option<u8>, Option<u8>) {
        (self.measured.then_some(self.level), self.status)
    }

    pub fn level_sample(&mut self, level: u8, millivolts: u16) {
        self.millivolts = if level <= 100 { millivolts } else { 0 };
        self.measured = level <= 100;
        self.level = level;
        self.disconnect = None;
    }
    pub fn status_sample(&mut self, policy: Policy, status: Option<u8>) {
        if self.filter.observe(policy, status) {
            self.status = status;
        }
        self.disconnect = None;
        self.requested = None;
    }
    pub fn disconnected(&mut self, now: u32) {
        self.millivolts = 0;
        self.measured = false;
        self.level = 100;
        self.filter = Filter::default();
        self.disconnect = Some(now);
        // Keep a pending status request eligible for refresh after disconnect.
        if self.requested.is_some() {
            self.requested = Some(0);
        }
    }
    pub fn request_status(&mut self, now: u32) -> Option<u8> {
        self.requested = Some(now);
        self.status
    }
    pub fn tick(&mut self, policy: Policy, now: u32) -> bool {
        if self
            .disconnect
            .is_some_and(|start| now.wrapping_sub(start) >= policy.grace_ms)
        {
            self.status = Some(DISCONNECTED);
            self.disconnect = None;
        }
        if policy.refresh
            && self
                .requested
                .is_some_and(|start| now.wrapping_sub(start) >= policy.request_ms)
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

    const POLICY: Policy = Policy {
        count_first: true,
        status_samples: 1,
        refresh: true,
        grace_ms: 30,
        request_ms: 20,
    };

    #[test]
    fn an_immediate_battery_sensor_can_have_its_own_refresh_deadline() {
        let mut b = Battery::default();
        b.level_sample(75, 3935);
        assert_eq!(b.millivolts, 3935);
        b.status_sample(POLICY, Some(1));
        assert_eq!(b.readings(), (Some(75), Some(1)));
        b.request_status(u32::MAX - 4);
        assert!(!b.tick(POLICY, 14));
        assert!(b.tick(POLICY, 15));
        assert!(!b.tick(POLICY, 16));
        b.disconnected(17);
        assert_eq!(b.millivolts, 0);
        assert_eq!(b.readings(), (None, Some(1)));
        assert!(!b.tick(POLICY, 47));
        assert_eq!(b.readings(), (None, Some(DISCONNECTED)));
    }

    #[test]
    fn an_unavailable_reading_resets_the_filter_and_preserves_other_measurements() {
        let mut battery = Battery::default();
        let policy = Policy {
            status_samples: 2,
            ..POLICY
        };
        battery.level_sample(58, 0);
        battery.status_sample(policy, Some(2));
        battery.status_sample(policy, None);
        assert_eq!(battery.readings(), (Some(58), None));
        battery.status_sample(policy, Some(2));
        assert_eq!(battery.readings(), (Some(58), None));
        battery.status_sample(policy, Some(2));
        battery.level_sample(101, 0);
        assert_eq!(battery.readings(), (None, Some(2)));
        battery.level_sample(0, 0);
        assert_eq!(battery.readings(), (Some(0), Some(2)));
    }

    #[test]
    fn a_rejoining_sensor_cancels_grace_and_can_disable_refresh() {
        let mut battery = Battery::default();
        let policy = Policy {
            count_first: false,
            refresh: false,
            grace_ms: 65_000,
            ..POLICY
        };
        battery.status_sample(policy, Some(1));
        assert_eq!(battery.readings().1, Some(DISCONNECTED));
        battery.status_sample(policy, Some(1));
        battery.disconnected(100);
        assert!(!battery.tick(policy, 65_099));
        battery.level_sample(42, 0);
        battery.request_status(65_100);
        assert!(!battery.tick(policy, 200_000));
        assert_eq!(battery.readings(), (Some(42), Some(1)));
    }
}
