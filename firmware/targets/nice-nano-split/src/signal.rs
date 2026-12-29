use split_radio::LINK_TIMEOUT_MS;

const WINDOW_MS: u64 = 250;

#[derive(Clone, Copy, Default)]
pub(super) struct Signal {
    last_ms: u64,
    start_ms: u64,
    sum: u32,
    count: u16,
    percent: Option<u8>,
}

impl Signal {
    pub(super) fn received(mut self, now: u64, raw_lqi: u8) -> Self {
        if self.percent(now).is_none() {
            self = Self::default();
        }
        self.last_ms = now;
        // The nRF52840 reports IEEE 802.15.4 LQI in steps of four.
        self.sum += u32::from(raw_lqi.saturating_mul(4));
        self.count += 1;
        if self.percent.is_none() || now - self.start_ms >= WINDOW_MS || self.count == u16::MAX {
            let max = u32::from(self.count) * 255;
            let percent = (100 * self.sum + max / 2) / max;
            self.percent = Some((2 * percent).min(100) as u8);
            self.start_ms = now;
            self.sum = 0;
            self.count = 0;
        }
        self
    }

    pub(super) fn percent(self, now: u64) -> Option<u8> {
        if now.saturating_sub(self.last_ms) < u64::from(LINK_TIMEOUT_MS) {
            self.percent
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubles_the_original_percentage_and_caps_at_full() {
        for (raw, percent) in [
            (0, 0),
            (1, 4),
            (16, 50),
            (24, 76),
            (25, 78),
            (26, 82),
            (31, 98),
            (32, 100),
            (48, 100),
            (255, 100),
        ] {
            let signal = Signal::default().received(40, raw);
            assert_eq!(signal.percent(40), Some(percent));
        }
    }

    #[test]
    fn averages_before_scaling_and_capping_each_window() {
        let mut signal = Signal::default().received(0, 0);
        for t in 1..250 {
            signal = signal.received(t, if t % 2 == 0 { 26 } else { 25 });
            assert_eq!(signal.percent(t), Some(0));
        }
        signal = signal.received(250, 26);
        assert_eq!(signal.percent(250), Some(80));
        for t in 251..=500 {
            signal = signal.received(t, if t % 2 == 0 { 0 } else { 48 });
        }
        assert_eq!(signal.percent(500), Some(76));
    }

    #[test]
    fn missing_polls_expire_and_reconnection_discards_old_samples() {
        let mut signal = Signal::default();
        assert_eq!(signal.percent(0), None);
        signal = signal.received(0, 0).received(10, 0);
        assert_eq!(signal.percent(69), Some(0));
        assert_eq!(signal.percent(70), None);
        signal = signal.received(70, 64);
        assert_eq!(signal.percent(70), Some(100));
        for t in (120..=320).step_by(50) {
            signal = signal.received(t, 64);
        }
        assert_eq!(signal.percent(320), Some(100));
    }
}
