use super::{Calculation, KeyMode, Keys, Speed, SpeedMode};
use crate::app::Keyboard;
use crate::model::keycode::{self as kc, Action};
use config_protocol::KEY_BYTES;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

mod speed;
pub(crate) use speed::Graph;
#[cfg(test)]
mod tests;

const MODIFIERS: [(u16, u8); 5] = [
    (kc::CTRL, 224),
    (kc::SHIFT, 225),
    (kc::ALT, 226),
    (kc::RIGHT_ALT, 230),
    (kc::GUI, 227),
];

fn modifier(code: u16) -> u16 {
    match kc::decode(code) {
        Action::Key { usage, mods } if usage >= kc::FIRST_MODIFIER => {
            mods | match usage {
                224 | 228 => kc::CTRL,
                225 | 229 => kc::SHIFT,
                226 => kc::ALT,
                230 => kc::RIGHT_ALT,
                _ => kc::GUI,
            }
        }
        _ => 0,
    }
}

struct Stroke {
    mods: u16,
    code: u16,
    position: Option<usize>,
    released: Option<Instant>,
}

impl Stroke {
    fn expires(&self, options: Keys) -> Option<Instant> {
        self.released
            .map(|at| at + Duration::from_millis(options.timeout_ms.into()))
    }

    fn codes(&self) -> Vec<u16> {
        MODIFIERS
            .iter()
            .filter(|(flag, _)| self.mods & flag != 0)
            .map(|&(_, usage)| u16::from(usage))
            .chain((self.code != kc::NO_KEY).then_some(self.code))
            .collect()
    }
}

struct Held {
    position: usize,
    since: Instant,
    tap: u16,
    hold: u16,
}

#[derive(Default)]
pub(crate) struct Input {
    meter: speed::Meter,
    held: Vec<Held>,
    last_key: Option<Instant>,
    strokes: VecDeque<Stroke>,
}

impl Input {
    pub(crate) fn speed(&self, now: Instant, options: Speed) -> Option<Graph> {
        self.meter.graph(now, options)
    }

    pub(crate) fn last_typing(&self) -> Option<Instant> {
        self.meter.last
    }

    pub(crate) fn clear_speed(&mut self) {
        self.meter = speed::Meter::default();
    }

    pub(crate) fn last_key(&self) -> Option<Instant> {
        self.last_key
    }

    pub(crate) fn clear_keys(&mut self) {
        self.strokes.clear();
        self.last_key = None;
    }

    pub(crate) fn keys(&self, now: Instant, options: Keys) -> Option<Vec<Vec<u16>>> {
        if options.mode == KeyMode::Off {
            return None;
        }
        let strokes: Vec<_> = self
            .strokes
            .iter()
            .filter(|s| s.expires(options).is_none_or(|end| now < end))
            .map(Stroke::codes)
            .collect();
        (!strokes.is_empty()).then_some(strokes)
    }

    pub(crate) fn expire(&mut self, now: Instant, keys: Keys) {
        self.strokes
            .retain(|s| s.expires(keys).is_none_or(|end| now < end));
        self.trim(keys);
        if self.strokes.is_empty() {
            self.last_key = None;
        }
    }

    fn trim(&mut self, keys: Keys) {
        let limit = if keys.mode == KeyMode::Off {
            0
        } else {
            usize::from(keys.limit)
        };
        self.strokes
            .drain(..self.strokes.len().saturating_sub(limit));
    }

    pub(crate) fn wake(&self, now: Instant, speed: Speed, keys: Keys) -> Option<Duration> {
        self.meter
            .wake(now, speed)
            .into_iter()
            .chain(
                self.strokes
                    .iter()
                    .filter(|_| keys.mode != KeyMode::Off)
                    .filter_map(|s| s.expires(keys)?.checked_duration_since(now)),
            )
            .min()
    }

    fn modifiers(&self) -> u16 {
        self.held
            .iter()
            .filter(|h| h.tap == kc::NO_KEY)
            .fold(0, |mods, h| mods | modifier(h.hold))
    }

    pub(crate) fn update(
        &mut self,
        kb: &Keyboard,
        held: [u8; KEY_BYTES],
        now: Instant,
        speed: Speed,
        keys: Keys,
    ) {
        if speed.mode == SpeedMode::Off && keys.mode == KeyMode::Off {
            return;
        }
        self.expire(now, keys);
        let down = |i| {
            config_protocol::key_bit(kb.device.rows, kb.device.columns, i)
                .is_some_and(|(byte, mask)| held[byte] & mask != 0)
        };
        let earlier = self.modifiers();
        for stroke in &mut self.strokes {
            if stroke.released.is_none() && stroke.position.is_some_and(|i| !down(i)) {
                stroke.released = Some(now);
            }
        }
        let timing = kb.settings.tap_hold;
        let pending = Duration::from_millis(timing.hold_ms.into());
        let mut taps = Vec::new();
        self.held.retain(|key| {
            if down(key.position) {
                return true;
            }
            if key.tap != kc::NO_KEY && now.duration_since(key.since) < pending {
                taps.push(key.tap);
            }
            false
        });
        for tap in taps {
            self.record(tap, earlier, None, now, speed, keys);
        }

        let layer = kb.active_layer.unwrap_or(kb.default_layer);
        let mut pressed = Vec::new();
        for position in 0..kb.positions() {
            if !down(position) || kb.is_held(position) {
                continue;
            }
            let mut code = kb.key(layer, position);
            if code == kc::TRANSPARENT {
                code = kb.key(0, position);
            }
            let [tap, hold, ..] = kb.slots(code);
            if hold != kc::NO_KEY {
                self.held.push(Held {
                    position,
                    since: now,
                    tap,
                    hold,
                });
            } else if modifier(tap) != 0 {
                self.held.push(Held {
                    position,
                    since: now,
                    tap: kc::NO_KEY,
                    hold: tap,
                });
            } else {
                pressed.push((position, tap));
            }
        }

        // The matrix reports physical keys. Resolve tap or hold using the keyboard's own timings.
        for key in &mut self.held {
            if key.tap == kc::NO_KEY {
                continue;
            }
            let elapsed = now.duration_since(key.since);
            let used = !pressed.is_empty()
                && elapsed >= Duration::from_millis(timing.minimum_hold_ms.into())
                && (modifier(key.hold) != 0
                    || matches!(kc::decode(key.hold), Action::LayerShift(_)));
            if elapsed >= pending || used {
                key.tap = kc::NO_KEY;
                if modifier(key.hold) == 0 {
                    pressed.push((key.position, key.hold));
                }
            }
        }
        let mods = self.modifiers();
        if keys.mode != KeyMode::Off && mods != earlier {
            if let Some(last) = self.strokes.back_mut()
                && last.code == kc::NO_KEY
                && last.released.is_none()
            {
                if mods == 0 {
                    last.released = Some(now);
                } else {
                    last.mods = mods;
                }
            }
            if mods & !earlier != 0 {
                self.push(
                    Stroke {
                        mods,
                        code: kc::NO_KEY,
                        position: None,
                        released: None,
                    },
                    now,
                    keys,
                );
            }
        }
        for (position, code) in pressed {
            self.record(code, mods, Some(position), now, speed, keys);
        }
    }

    fn record(
        &mut self,
        code: u16,
        held: u16,
        position: Option<usize>,
        now: Instant,
        speed: Speed,
        keys: Keys,
    ) {
        if code == hid_reports::names::OVERLAY {
            return;
        }
        let action = match kc::decode(code) {
            Action::AutoShift(usage) => Action::Key { usage, mods: 0 },
            action => action,
        };
        let (mods, code, typing) = match action {
            Action::None | Action::Transparent | Action::Unknown(_) => return,
            Action::Key { usage, mods } => {
                let flags = held | mods;
                let printable = matches!(usage, 4..=39 | 44..=56 | 84..=87 | 89..=100 | 103);
                (
                    flags,
                    u16::from(usage),
                    printable && flags & !kc::SHIFT == 0,
                )
            }
            _ => (held, code, false),
        };
        if typing && speed.mode != SpeedMode::Off {
            self.meter.press(now, speed);
        }
        if keys.mode == KeyMode::Off || (typing && keys.mode == KeyMode::Shortcuts) {
            return;
        }
        self.push(
            Stroke {
                mods,
                code,
                position,
                released: position.is_none().then_some(now),
            },
            now,
            keys,
        );
    }

    fn push(&mut self, stroke: Stroke, now: Instant, options: Keys) {
        if self
            .strokes
            .back()
            .is_some_and(|s| s.code == kc::NO_KEY && s.released.is_none())
        {
            self.strokes.pop_back();
        }
        self.strokes.push_back(stroke);
        self.last_key = Some(now);
        self.trim(options);
    }
}
