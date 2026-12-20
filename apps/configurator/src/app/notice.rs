//! The one notification every message uses. It stays up for a few seconds with a bar that runs
//! down, waits while the pointer is on it, and a long task shows it as busy until it ends.

use super::{State, Tone};

const SECS: f64 = 4.0;
const SECS_BAD: f64 = 8.0;

#[derive(Default)]
pub struct Clock {
    /// Changes with each notice and each restart of the bar, so the bar is built afresh.
    pub id: u64,
    pub hover: bool,
    since: Option<f64>,
    pub running: bool,
}

impl State {
    /// Shows a message for a few seconds. It is also kept in the Keyboard Manager's events.
    pub fn notify(&mut self, tone: Tone, text: impl Into<String>) {
        let text = text.into();
        self.note(text.clone());
        self.show(tone, text, false);
    }

    /// Shows a message until the work it names ends, replaced by the next one.
    pub fn working(&mut self, text: impl Into<String>) {
        self.show(Tone::Info, text.into(), true);
    }

    fn show(&mut self, tone: Tone, text: String, busy: bool) {
        self.notice = Some((tone, text));
        self.notice_busy = busy;
        self.notice_clock = Clock {
            id: self.notice_clock.id + 1,
            ..Clock::default()
        };
    }

    pub fn dismiss_notice(&mut self) {
        self.notice = None;
        self.notice_busy = false;
    }

    /// How long the notice shown now stays up.
    pub fn notice_secs(&self) -> f64 {
        match self.notice {
            Some((Tone::Bad, _)) => SECS_BAD,
            _ => SECS,
        }
    }

    /// Moves the timer to the time `t`. Returns whether the view changed and when to look
    /// again. The bar starts on the frame after the notice appears, and starts over each time
    /// the pointer leaves.
    pub fn notice_tick(&mut self, t: f64) -> (bool, Option<f64>) {
        let due = self.notice_secs();
        let timed = self.notice.is_some() && !self.notice_busy;
        let clock = &mut self.notice_clock;
        if !timed {
            let changed = clock.running;
            *clock = Clock {
                id: clock.id,
                hover: clock.hover && self.notice.is_some(),
                ..Clock::default()
            };
            return (changed, None);
        }
        if clock.hover {
            let was = clock.running;
            clock.since = Some(t);
            clock.running = false;
            if was {
                clock.id += 1;
            }
            return (was, None);
        }
        let Some(since) = clock.since.filter(|_| clock.running) else {
            clock.since = Some(t);
            clock.running = true;
            return (true, Some(t + due));
        };
        if t - since < due {
            return (false, Some(since + due));
        }
        self.dismiss_notice();
        (true, None)
    }
}
