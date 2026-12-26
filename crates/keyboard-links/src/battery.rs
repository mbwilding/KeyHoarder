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

    pub fn level_sample(&mut self, level: u8) {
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
        self.measured = false;
        self.level = 100;
        self.filter = Filter::default();
        self.disconnect = Some(now);
        // Stock resets the timestamp without clearing the pending request.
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
