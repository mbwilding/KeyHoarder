//! The one notification every message uses. It stays up for a few seconds with a bar that runs
//! down, waits while the pointer is on it, and a long task shows it as busy until it ends.

use super::{State, Tone};

const SECS: f64 = 4.0;
const SECS_BAD: f64 = 8.0;

pub struct Clock {
    pub hover: bool,
    pub remaining: f32,
    since: Option<f64>,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            hover: false,
            remaining: 1.0,
            since: None,
        }
    }
}

impl State {
    /// Shows a message for a few seconds.
    pub fn notify(&mut self, tone: Tone, text: impl Into<String>) {
        let text = text.into();
        self.show(tone, text, false);
    }

    /// Shows a message until the work it names ends, replaced by the next one.
    pub fn working(&mut self, text: impl Into<String>) {
        self.show(Tone::Info, text.into(), true);
    }

    fn show(&mut self, tone: Tone, text: String, busy: bool) {
        self.notice = Some((tone, text));
        self.notice_busy = busy;
        self.notice_clock = Clock::default();
    }

    pub fn dismiss_notice(&mut self) {
        self.notice = None;
        self.notice_busy = false;
        self.notice_clock = Clock::default();
    }

    /// How long the notice shown now stays up.
    pub fn notice_secs(&self) -> f64 {
        match self.notice {
            Some((Tone::Bad, _)) => SECS_BAD,
            _ => SECS,
        }
    }

    pub fn notice_tick(&mut self, t: f64) -> (bool, Option<f64>) {
        if self.notice.is_none() || self.notice_busy {
            return (false, None);
        }
        let due = self.notice_secs();
        let clock = &mut self.notice_clock;
        if clock.hover {
            let changed = clock.since.take().is_some();
            clock.remaining = 1.0;
            return (changed, None);
        }
        let since = *clock.since.get_or_insert(t);
        if t >= since + due {
            self.dismiss_notice();
            return (true, None);
        }
        clock.remaining = (1.0 - (t - since) / due) as f32;
        (true, Some(since + due))
    }
}
