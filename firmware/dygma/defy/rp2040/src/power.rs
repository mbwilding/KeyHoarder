//! Read-only battery telemetry from the Defy coprocessor. See docs/devices/dygma/defy.md#hardware-reference.
use crate::Battery;
use dygma_protocol::Error;

const MODE: u16 = 0x25;
const STATUS: u16 = 0x22;
const VOLTAGE: u16 = 0x21;
const QUERIES: [u16; 3] = [MODE, STATUS, VOLTAGE];
const PERIOD_MS: u32 = 1000;
pub(super) const TIMEOUT_MS: u32 = 200;
const SAMPLES: usize = 60;

#[derive(Default)]
pub struct Monitor {
    started: Option<u32>,
    pending: Option<(u16, u32)>,
    discard_reply: bool,
    remaining: u8,
    events: u8,
    mode: Option<u8>,
    status: Option<u8>,
    history: Option<History>,
    voltage: Option<u16>,
    discharging: Option<u8>,
    age: [u8; 3],
}

impl Monitor {
    #[cfg(any(
        test,
        all(feature = "shared-spi", target_arch = "arm", target_os = "none")
    ))]
    pub(super) fn expired_query(&self, now: u32) -> Option<u16> {
        let (cmd, sent) = self.pending?;
        (now.wrapping_sub(sent) >= TIMEOUT_MS).then_some(cmd)
    }

    pub fn wake_in_ms(&self, now_ms: u32) -> u32 {
        let next = self.refresh_in_ms(now_ms);
        if let Some((_, sent)) = self.pending {
            next.min(TIMEOUT_MS.saturating_sub(now_ms.wrapping_sub(sent)))
        } else if self.remaining == 0 {
            next
        } else {
            0
        }
    }

    pub(super) fn refresh_in_ms(&self, now_ms: u32) -> u32 {
        self.started.map_or(0, |start| {
            PERIOD_MS.saturating_sub(now_ms.wrapping_sub(start))
        })
    }

    pub(super) fn refresh(&mut self, now_ms: u32) {
        let elapsed = self
            .started
            .map_or(PERIOD_MS, |start| now_ms.wrapping_sub(start));
        if elapsed >= PERIOD_MS {
            for age in &mut self.age {
                *age = age.saturating_add((elapsed / PERIOD_MS).min(255) as u8);
            }
            if self.age[1] >= 3 {
                self.status = None;
            }
            if self.age[2] >= 3 {
                self.history = None;
                self.voltage = None;
            }
            self.started = Some(now_ms);
            self.remaining = if elapsed < 2 * PERIOD_MS {
                7 & !self.events
            } else {
                7
            };
            self.events = 0;
            self.pending = None;
        }
    }

    /// Call when a command can be sent immediately with an empty payload.
    pub fn request(&mut self, now_ms: u32) -> Option<u16> {
        self.refresh(now_ms);
        if let Some((_, sent)) = self.pending
            && now_ms.wrapping_sub(sent) < TIMEOUT_MS
        {
            return None;
        }
        self.pending = None;
        let i = self.remaining.trailing_zeros() as usize;
        let command = *QUERIES.get(i)?;
        self.remaining &= !(1 << i);
        self.events &= !(1 << i);
        self.discard_reply = false;
        self.pending = Some((command, now_ms));
        Some(command)
    }

    pub fn accept(&mut self, command: u16, payload: &[u8]) -> Result<(), Error> {
        let kind = command & 0x3fff;
        let outstanding = self.pending.is_some_and(|(expected, _)| expected == kind);
        let reply = match command >> 14 {
            1 => false,
            2 if outstanding => true,
            _ => return Err(Error::UnexpectedCommand),
        };
        let stale = reply && self.discard_reply;
        let bit = match (kind, payload) {
            (MODE, &[mode @ (1..=3 | 255)]) => {
                if !stale {
                    if self.mode.is_some_and(|previous| previous != mode) {
                        self.clear_voltage();
                    }
                    self.mode = Some(mode);
                    self.age[0] = 0;
                }
                1
            }
            (STATUS, &[status @ (0..=3 | 255)]) => {
                if !stale {
                    if matches!(status, 1 | 2) {
                        self.discharging = None;
                    } else if matches!(self.status, Some(1 | 2)) {
                        self.clear_voltage();
                    }
                    self.status = Some(status);
                    self.age[1] = 0;
                }
                2
            }
            (VOLTAGE, &[low, high]) => {
                let mv = u16::from_le_bytes([low, high]);
                if mv <= 2700 || stale {
                    if reply {
                        self.pending = None;
                    }
                    return Ok(());
                }
                self.voltage = Some(mv);
                let history = self.history.get_or_insert_with(|| History::new(mv));
                let filtered = history.insert(mv);
                if self.status == Some(0) && history.ready() {
                    let level = percent(filtered);
                    self.discharging = Some(self.discharging.unwrap_or(level).min(level));
                }
                self.age[2] = 0;
                4
            }
            (MODE | STATUS | VOLTAGE, _) => return Err(Error::InvalidLength),
            _ => return Err(Error::UnexpectedCommand),
        };
        if reply {
            self.pending = None;
        } else {
            self.discard_reply |= outstanding;
            self.events |= bit;
        }
        Ok(())
    }

    fn clear_voltage(&mut self) {
        self.discard_reply |= matches!(self.pending, Some((VOLTAGE, _)));
        self.history = None;
        self.voltage = None;
        self.events &= !4;
    }

    pub fn status(&self) -> Option<u8> {
        self.status
    }

    pub fn level(&self) -> Option<u8> {
        if self.mode.is_some() && self.age[0] >= 3 {
            return None;
        }
        let level = percent(self.history.as_ref()?.mean());
        Some(if self.status == Some(0) {
            level.min(self.discharging.unwrap_or(level))
        } else {
            level
        })
    }

    pub fn millivolts(&self) -> Option<u16> {
        self.level().and(self.voltage)
    }

    pub(super) fn report(&self) -> Option<[u8; 3]> {
        let [lo, hi] = self.voltage?.to_le_bytes();
        Some([self.level()?, lo, hi])
    }

    pub fn battery(&self) -> Option<Battery> {
        match self.status? {
            0 => self.level().map(Battery::Level),
            1 => Some(Battery::Charging),
            2 => Some(Battery::Full),
            _ => None,
        }
    }
}

struct History {
    values: [u16; SAMPLES],
    sum: u32,
    cursor: usize,
    count: usize,
}

impl History {
    fn new(mv: u16) -> Self {
        Self {
            values: [mv; SAMPLES],
            sum: u32::from(mv) * SAMPLES as u32,
            cursor: 0,
            count: 0,
        }
    }

    fn insert(&mut self, mv: u16) -> u16 {
        let old = core::mem::replace(&mut self.values[self.cursor], mv);
        self.sum = self.sum + u32::from(mv) - u32::from(old);
        self.cursor = (self.cursor + 1) % SAMPLES;
        self.count = (self.count + 1).min(SAMPLES);
        self.mean()
    }

    fn ready(&self) -> bool {
        self.count == SAMPLES
    }

    fn mean(&self) -> u16 {
        ((self.sum + SAMPLES as u32 / 2) / SAMPLES as u32) as u16
    }
}

fn percent(mv: u16) -> u8 {
    const THRESHOLDS: [u16; 99] = [
        3233, 3294, 3342, 3381, 3414, 3443, 3468, 3491, 3512, 3531, 3548, 3564, 3579, 3593, 3606,
        3619, 3630, 3642, 3652, 3662, 3672, 3681, 3690, 3699, 3707, 3715, 3723, 3730, 3737, 3744,
        3751, 3757, 3764, 3770, 3776, 3782, 3787, 3793, 3798, 3804, 3809, 3814, 3819, 3823, 3828,
        3833, 3837, 3842, 3846, 3850, 3854, 3858, 3862, 3866, 3870, 3874, 3878, 3881, 3885, 3889,
        3892, 3896, 3899, 3902, 3906, 3909, 3912, 3915, 3918, 3921, 3924, 3927, 3930, 3933, 3936,
        3939, 3942, 3944, 3947, 3950, 3952, 3955, 3958, 3960, 3963, 3965, 3968, 3970, 3973, 3975,
        3977, 3980, 3982, 3984, 3987, 3989, 3991, 3993, 3995,
    ];
    1 + THRESHOLDS.partition_point(|&threshold| threshold <= mv) as u8
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    #[test]
    fn lighting_load_changes_voltage_without_added_charge() {
        for mode in [1, 2] {
            let mut m = Monitor::default();
            m.accept(0x4025, &[mode]).unwrap();
            m.accept(0x4022, &[0]).unwrap();
            let sample = |m: &mut Monitor, mv: u16| {
                m.accept(0x4021, &mv.to_le_bytes()).unwrap();
                assert_eq!(m.millivolts(), Some(mv));
                m.level().unwrap()
            };
            for _ in 0..SAMPLES {
                assert_eq!(sample(&mut m, 3984), 95);
            }
            let mut last = 95;
            for _ in 0..SAMPLES {
                let level = sample(&mut m, 3972);
                assert!(level <= last && last - level <= 1);
                last = level;
            }
            assert_eq!(last, 89);
            for _ in 0..SAMPLES {
                assert_eq!(sample(&mut m, 3984), 89);
            }
            m.accept(0x4022, &[1]).unwrap();
            for _ in 0..SAMPLES {
                sample(&mut m, 4200);
            }
            assert_eq!(m.level(), Some(100));
            m.accept(0x4022, &[0]).unwrap();
            assert_eq!(m.report(), None);
            assert_eq!(sample(&mut m, 3984), 95);
        }
    }

    #[test]
    fn thresholds_match_the_inverse_curve() {
        for mv in 2701..=4155 {
            let exponent =
                (f64::from(mv) * f64::from(0.4163332_f32) / 1000.0 + f64::from(98.4_f32) - 100.0)
                    / f64::from(0.21_f32);
            let time = 20.0 - 10.0_f64.powf(exponent) / f64::from(0.1_f32);
            let level = (100.0 * (1.0 - time / f64::from(19.78_f32))).clamp(1.0, 100.0);
            assert_eq!(percent(mv), level as u8, "{mv} mV");
        }
    }

    #[test]
    fn mean_matches_recount_after_wrap_and_repeated_values() {
        let mut history = History::new(3800);
        let mut raw = [3800; SAMPLES];
        for i in 0..1000 {
            let mv = 3800 + ((i * i + i * 7) % 53) as u16;
            raw[i % SAMPLES] = mv;
            let sum = raw.iter().map(|&v| u32::from(v)).sum::<u32>();
            assert_eq!(u32::from(history.insert(mv)), (sum + 30) / 60);
        }
    }

    #[test]
    fn reads_and_events_do_not_consume_one_another() {
        let mut m = Monitor::default();
        assert_eq!(m.request(0), Some(MODE));
        m.accept(0x4022, &[1]).unwrap();
        assert!(matches!(m.battery(), Some(Battery::Charging)));
        assert_eq!(m.request(1), None);
        m.accept(0x8025, &[1]).unwrap();
        assert_eq!(m.request(2), Some(STATUS));
        m.accept(0x8022, &[0]).unwrap();
        assert!(m.battery().is_none());
        assert_eq!(m.request(3), Some(VOLTAGE));
        m.accept(0x8021, &3800_u16.to_le_bytes()).unwrap();
        assert!(matches!(m.battery(), Some(Battery::Level(40))));
        m.accept(0x4025, &[2]).unwrap();
        assert_eq!(m.level(), None);
        m.accept(0x4021, &3800_u16.to_le_bytes()).unwrap();
        assert_eq!(m.level(), Some(40));
        m.accept(0x4022, &[2]).unwrap();
        assert!(matches!(m.battery(), Some(Battery::Full)));
        m.accept(0x4022, &[0]).unwrap();
        assert!(m.level().is_none());
        m.accept(0x4021, &3900_u16.to_le_bytes()).unwrap();
        assert_eq!(m.level(), Some(64));
        m.accept(0x4025, &[1]).unwrap();
        assert_eq!(m.level(), None);
        m.accept(0x4021, &3900_u16.to_le_bytes()).unwrap();
        assert_eq!(m.level(), Some(64));
        assert_eq!(m.request(999), None);
        assert_eq!(m.wake_in_ms(999), 1);
        assert_eq!(m.request(1000), None);
        assert_eq!(m.wake_in_ms(1000), 1000);
        m.accept(0x4025, &[1]).unwrap();
        assert_eq!(m.request(2000), Some(STATUS));
        assert_eq!(m.wake_in_ms(2000), 200);
        m.accept(0x8022, &[0]).unwrap();
        assert_eq!(m.wake_in_ms(2001), 0);
        assert_eq!(m.request(2001), Some(VOLTAGE));
    }

    #[test]
    fn a_provider_event_supersedes_an_outstanding_read() {
        let mut m = Monitor::default();
        assert_eq!(m.request(0), Some(MODE));
        m.accept(0x4025, &[2]).unwrap();
        m.accept(0x4021, &3900u16.to_le_bytes()).unwrap();
        assert_eq!(m.accept(0x8025, &[0]), Err(Error::InvalidLength));
        m.accept(0x8025, &[1]).unwrap();
        assert_eq!(m.level(), Some(64));
        assert_eq!(m.request(1), Some(STATUS));
        m.accept(0x4022, &[0]).unwrap();
        m.accept(0x8022, &[1]).unwrap();
        assert_eq!(m.status(), Some(0));
        assert_eq!(m.request(2), Some(VOLTAGE));
        m.accept(0x4021, &3900u16.to_le_bytes()).unwrap();
        m.accept(0x8021, &3800u16.to_le_bytes()).unwrap();
        assert_eq!(m.history.as_ref().unwrap().cursor, 2);
        assert_eq!(m.request(1000), None);
        assert_eq!(m.request(2000), Some(MODE));
        m.accept(0x8025, &[1]).unwrap();
        assert_eq!(m.level(), None);
    }

    #[test]
    fn provider_change_waits_for_a_new_measurement() {
        for (old, new) in [(2, 3), (3, 1), (1, 255), (255, 2)] {
            let mut m = Monitor::default();
            m.accept(0x4025, &[old]).unwrap();
            m.accept(0x4021, &3800_u16.to_le_bytes()).unwrap();
            m.accept(0x4025, &[old]).unwrap();
            assert_eq!(m.voltage, Some(3800));
            m.accept(0x4025, &[new]).unwrap();
            m.accept(0x4021, &[0, 0]).unwrap();
            assert_eq!(m.level(), None);
            assert_eq!(m.request(0), Some(STATUS));
            m.accept(0x8022, &[0]).unwrap();
            assert_eq!(m.request(1), Some(VOLTAGE));
            m.accept(0x8021, &3900_u16.to_le_bytes()).unwrap();
            assert_eq!(m.voltage, Some(3900));
        }
    }

    #[test]
    fn delayed_voltage_reply_cannot_replace_a_fresh_event() {
        for (command, value) in [(0x4025, 3), (0x4022, 0)] {
            let mut m = Monitor::default();
            m.accept(0x4025, &[2]).unwrap();
            m.accept(0x4022, &[1]).unwrap();
            assert_eq!(m.request(0), Some(VOLTAGE));
            m.accept(command, &[value]).unwrap();
            m.accept(0x4021, &3900_u16.to_le_bytes()).unwrap();
            m.accept(0x8021, &3800_u16.to_le_bytes()).unwrap();
            assert_eq!(m.history.as_ref().unwrap().cursor, 1);
            assert_eq!(m.level(), Some(64));
            assert_eq!(m.request(1), None);
            assert_eq!(m.wake_in_ms(1), 999);
        }
    }

    #[test]
    fn expired_provider_does_not_change_the_voltage_curve() {
        let mut m = Monitor::default();
        m.accept(0x4025, &[1]).unwrap();
        for now in [0, 1000, 2000] {
            m.accept(0x4021, &3900_u16.to_le_bytes()).unwrap();
            m.request(now);
            assert_eq!(m.level(), if now == 2000 { None } else { Some(64) });
        }
        m.accept(0x4025, &[2]).unwrap();
        assert_eq!(m.level(), None);
        m.accept(0x4021, &3800_u16.to_le_bytes()).unwrap();
        assert_eq!(m.level(), Some(40));
    }

    #[test]
    fn missing_replies_expire_across_timer_wrap() {
        let mut m = Monitor::default();
        let start = u32::MAX - 100;
        assert_eq!(m.request(start), Some(MODE));
        assert_eq!(m.request(98), None);
        assert_eq!(m.request(99), Some(STATUS));
        assert_eq!(m.accept(0x8025, &[2]), Err(Error::UnexpectedCommand));
        assert_eq!(m.request(299), Some(VOLTAGE));
        assert_eq!(m.request(499), None);
        assert_eq!(m.accept(0x8021, &[0, 15]), Err(Error::UnexpectedCommand));
        m.accept(0x4022, &[0]).unwrap();
        m.accept(0x4021, &[0, 15]).unwrap();
        assert!(m.battery().is_some());
        assert_eq!(m.request(2899), Some(MODE));
        assert!(m.battery().is_none());
        assert!(m.status().is_none());
        assert!(m.level().is_none());
        assert_eq!(m.millivolts(), None);
    }

    #[test]
    fn malformed_samples_do_not_advance_the_sequence() {
        let mut m = Monitor::default();
        assert_eq!(m.request(0), Some(MODE));
        for (command, data) in [
            (0x8025, &[0][..]),
            (0x4022, &[4]),
            (0x4021, &[1]),
            (0x4021, &[1, 2, 3]),
            (0x4025, &[]),
        ] {
            assert_eq!(m.accept(command, data), Err(Error::InvalidLength));
        }
        assert_eq!(m.request(1), None);
        assert_eq!(m.accept(0x0021, &[0, 15]), Err(Error::UnexpectedCommand));
        assert_eq!(m.accept(0xc021, &[0, 15]), Err(Error::UnexpectedCommand));
        m.accept(0x4021, &2700_u16.to_le_bytes()).unwrap();
        assert_eq!(m.level(), None);
        m.accept(0x4021, &4200_u16.to_le_bytes()).unwrap();
        assert_eq!(m.millivolts(), Some(4200));
        assert_eq!(m.level(), Some(100));
    }
}
