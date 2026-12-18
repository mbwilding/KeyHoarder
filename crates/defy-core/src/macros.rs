mod keyboard;
use keyboard::MacroKeyboard;

const FIRST: u16 = 53_852;
const COUNT: u16 = 128;
const STORAGE: usize = 2048;

pub fn macro_id(code: u16) -> Option<u8> {
    let id = code.checked_sub(FIRST)?;
    (id < COUNT).then_some(id as u8)
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum Event {
    Key {
        code: u16,
        pressed: bool,
        report: bool,
    },
    Report,
    End,
}

#[derive(Default, Clone, Copy)]
struct Cursor {
    pos: usize,
    sequence: u8,
}

enum Step {
    Interval(u16),
    Wait(u16),
    Key(u16, bool),
    Tap(u16),
    Explicit(bool),
    Report,
    SequenceEnd,
    End,
}

impl Cursor {
    fn byte(&mut self, map: &[u8]) -> Option<u8> {
        let b = *map.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    fn word(&mut self, map: &[u8]) -> Option<u16> {
        Some(u16::from_be_bytes([self.byte(map)?, self.byte(map)?]))
    }

    fn step(&mut self, map: &[u8]) -> Option<Step> {
        let op = if self.sequence == 0 {
            self.byte(map)?
        } else {
            self.sequence
        };
        Some(match op {
            0 => Step::End,
            1 => Step::Interval(self.word(map)?),
            2 => Step::Wait(self.word(map)?),
            3 | 4 => Step::Key(self.word(map)?, op == 3),
            5 => Step::Tap(self.word(map)?),
            6 | 7 => Step::Key(self.byte(map)?.into(), op == 6),
            8 => Step::Tap(self.byte(map)?.into()),
            9 | 10 => Step::Explicit(op == 9),
            11 => Step::Report,
            12 | 13 => {
                let code = if op == 12 {
                    self.word(map)?
                } else {
                    self.byte(map)?.into()
                };
                if code == 0 {
                    self.sequence = 0;
                    Step::SequenceEnd
                } else {
                    self.sequence = op;
                    Step::Tap(code)
                }
            }
            _ => return None,
        })
    }
}

#[derive(Default)]
pub struct Player {
    cursor: Cursor,
    end: usize,
    explicit: bool,
    interval: u16,
    started: u32,
    due: u32,
    release: Option<u16>,
}

impl Player {
    pub fn active(&self) -> bool {
        self.end != 0
    }

    pub fn cancel(&mut self) {
        *self = Self::default();
    }

    pub fn start(&mut self, map: &[u8], id: u8, now: u32) -> bool {
        if self.active() || map.len() > STORAGE || u16::from(id) >= COUNT {
            return false;
        }
        let mut cursor = Cursor::default();
        for index in 0..=id {
            let start = cursor;
            loop {
                match cursor.step(map) {
                    None => return false,
                    Some(Step::End) => break,
                    _ => {}
                }
            }
            if cursor.pos == start.pos + 1 && (index != 0 || index == id) {
                return false;
            }
            if index == id {
                *self = Self {
                    cursor: start,
                    end: cursor.pos,
                    started: now,
                    due: now,
                    ..Self::default()
                };
            }
        }
        true
    }

    pub fn poll(&mut self, map: &[u8], now: u32) -> Option<Event> {
        if !self.active() || (now.wrapping_sub(self.due) as i32) < 0 {
            return None;
        }
        if let Some(code) = self.release.take() {
            self.due = now.wrapping_add(self.interval.into());
            return Some(Event::Key {
                code,
                pressed: false,
                report: true,
            });
        }
        let program = map.get(..self.end).unwrap_or_default();
        for _ in 0..8 {
            let mut delay = u32::from(self.interval);
            let mut event = None;
            match self.cursor.step(program) {
                Some(Step::Interval(ms)) => {
                    self.interval = ms;
                    delay = ms.into();
                }
                Some(Step::Wait(ms)) => delay += u32::from(ms),
                Some(Step::Explicit(value)) => self.explicit = value,
                Some(Step::Report) => event = Some(Event::Report),
                Some(Step::Key(code, pressed)) => {
                    event = Some(Event::Key {
                        code,
                        pressed,
                        report: !self.explicit,
                    });
                }
                Some(Step::Tap(code)) => {
                    self.release = Some(code);
                    return Some(Event::Key {
                        code,
                        pressed: true,
                        report: true,
                    });
                }
                Some(Step::SequenceEnd) => {
                    // Stock injects the zero terminator before checking it.
                    event = Some(Event::Key {
                        code: 0,
                        pressed: true,
                        report: true,
                    });
                    delay *= 2;
                }
                Some(Step::End) | None => {
                    self.cancel();
                    return Some(Event::End);
                }
            }
            self.due = now.wrapping_add(delay);
            if event.is_some() || delay != 0 {
                return event;
            }
        }
        None
    }
}

#[repr(align(4))]
struct MacroMap([u8; STORAGE]);

#[derive(Clone, Copy, Default, PartialEq)]
struct Auxiliary {
    consumer: [u16; 4],
    buttons: u8,
    released: u8,
}

impl Auxiliary {
    fn edge(&mut self, code: u16, pressed: bool) {
        match code {
            0x5041..=0x505f => {
                let bits = code as u8 & 0x1f;
                if pressed {
                    self.buttons |= bits;
                    self.released &= !bits;
                } else {
                    self.buttons &= !bits;
                    self.released |= bits;
                }
            }
            // The stock consumer handler only presses. Runtime clears it after playback.
            0x4801..=0x4bff if pressed => {
                if let Some(slot) = self.consumer.iter_mut().find(|v| **v == 0) {
                    *slot = code & 0x03ff;
                }
            }
            _ => {}
        }
    }
}

#[derive(Default)]
pub(crate) struct Playback {
    map: Option<MacroMap>,
    player: Player,
    working: Auxiliary,
    shown: Auxiliary,
    overlay: u8,
    pub(crate) activity: bool,
    pub(crate) led_press: Option<u16>,
    release: bool,
    pub(crate) keyboard: MacroKeyboard,
}

impl Playback {
    pub fn replace(&mut self, bytes: &[u8; STORAGE]) {
        self.cancel();
        self.map = Some(MacroMap(*bytes));
    }
    pub fn start(&mut self, id: u8, now: u32) {
        if let Some(map) = &self.map {
            self.player.start(&map.0, id, now);
        }
    }
    pub fn cancel(&mut self) {
        self.player.cancel();
        self.release |= self.keyboard.active();
        self.keyboard = MacroKeyboard::default();
        self.activity = false;
        self.led_press = None;
        self.release |= self.shown != Auxiliary::default() || self.overlay != 0;
        self.overlay = 0;
        self.working = Auxiliary::default();
        self.shown = Auxiliary::default();
    }
    pub fn active(&self) -> bool {
        self.player.active()
    }
    pub fn pending(&self) -> bool {
        self.release || self.active()
    }
    pub fn overlay(&self) -> u8 {
        self.overlay
    }
    pub fn consumer(&self) -> &[u16; 4] {
        &self.shown.consumer
    }

    pub fn buttons(&mut self, physical: u8) -> u8 {
        self.working.released &= physical;
        self.shown.released &= physical;
        (physical & !self.shown.released) | self.shown.buttons
    }

    pub fn tick(
        &mut self,
        now: u32,
        allowed: u8,
        physical: u8,
        shift: &mut crate::shift::Shift,
    ) -> bool {
        if core::mem::take(&mut self.release) {
            self.keyboard = MacroKeyboard::default();
            self.shown = Auxiliary::default();
            return true;
        }
        if !self.player.active() {
            return false;
        }
        match self.player.poll(&self.map.as_ref().unwrap().0, now) {
            None => return self.activity,
            Some(Event::End) => {
                self.overlay = 0;
                if !self.keyboard.dirty() && self.working == self.shown {
                    self.keyboard = MacroKeyboard::default();
                    self.working = Auxiliary::default();
                    self.shown = Auxiliary::default();
                    return true;
                }
                self.release = true;
            }
            Some(Event::Key {
                code: code @ 54112..=54114,
                pressed,
                report,
            }) => {
                let bit = 1 << (code - 54112);
                if pressed {
                    self.overlay |= bit;
                } else {
                    self.overlay &= !bit;
                }
                if !report {
                    return true;
                }
            }
            Some(Event::Key {
                code,
                pressed,
                report,
            }) if crate::keyboard::led_control(code) => {
                if pressed {
                    self.led_press = Some(code);
                }
                if !report {
                    return pressed || self.activity;
                }
            }
            Some(Event::Key {
                code,
                pressed,
                report,
            }) => {
                self.activity = true;
                if code < 0x4000 {
                    let code = if pressed {
                        shift.macro_press(code, self.player.started, now)
                    } else {
                        code
                    };
                    if code != 0 {
                        self.keyboard.edge(code, pressed, allowed);
                    }
                } else {
                    self.working.edge(code, pressed);
                }
                if !report {
                    return true;
                }
            }
            Some(Event::Report) => {}
        }
        self.keyboard.send(allowed, physical);
        self.shown = self.working;
        if self.release {
            self.working = Auxiliary::default();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: u16, pressed: bool, report: bool) -> Option<Event> {
        Some(Event::Key {
            code,
            pressed,
            report,
        })
    }

    #[test]
    fn stock_keycodes_and_typed_operands_select_the_correct_program() {
        assert_eq!(macro_id(53851), None);
        assert_eq!(macro_id(53852), Some(0));
        assert_eq!(macro_id(53979), Some(127));
        assert_eq!(macro_id(53980), None);
        let map = [2, 0, 0, 12, 0, 7, 0, 0, 13, 8, 0, 0, 5, 1, 4, 0, 0];
        let mut p = Player::default();
        assert!(p.start(&map, 1, 10));
        assert!(!p.start(&map, 0, 10));
        assert_eq!(p.poll(&map, 10), key(0x104, true, true));
        assert_eq!(p.poll(&map, 10), key(0x104, false, true));
        assert_eq!(p.poll(&map, 10), Some(Event::End));
        assert!(!p.active());
        assert_eq!(p.poll(&map, 10), None);
        assert!(!p.start(&map, 2, 10));
    }

    #[test]
    fn final_macro_is_reachable_but_double_end_stops_lookup() {
        let mut map = [11; 256];
        for pair in map.as_chunks_mut::<2>().0 {
            pair[1] = 0;
        }
        let mut p = Player::default();
        assert!(p.start(&map, 127, 0));
        assert_eq!(p.poll(&map, 0), Some(Event::Report));
        assert_eq!(p.poll(&map, 0), Some(Event::End));
        assert!(p.start(&[0, 8, 4, 0], 1, 0));
        p.cancel();
        assert!(!p.start(&[0, 0, 8, 4, 0], 2, 0));
        assert!(!p.start(&[8, 4, 0, 0, 8, 5, 0], 2, 0));
    }

    #[test]
    fn sequence_terminator_forces_a_report_and_preserves_interval() {
        let map = [1, 0, 1, 13, 4, 0, 11, 0];
        let mut p = Player::default();
        assert!(p.start(&map, 0, 0));
        assert_eq!(p.poll(&map, 0), None);
        assert_eq!(p.poll(&map, 1), key(4, true, true));
        assert_eq!(p.poll(&map, 1), key(4, false, true));
        assert_eq!(p.poll(&map, 2), key(0, true, true));
        assert_eq!(p.poll(&map, 3), None);
        assert_eq!(p.poll(&map, 4), Some(Event::Report));
        assert_eq!(p.poll(&map, 5), Some(Event::End));
    }

    #[test]
    fn explicit_reporting_buffers_down_and_up_but_always_reports_taps() {
        let map = [9, 3, 1, 4, 6, 5, 11, 8, 6, 4, 1, 4, 10, 7, 5, 0];
        let mut p = Player::default();
        assert!(p.start(&map, 0, 0));
        for expected in [
            key(0x104, true, false),
            key(5, true, false),
            Some(Event::Report),
            key(6, true, true),
            key(6, false, true),
            key(0x104, false, false),
            key(5, false, true),
            Some(Event::End),
        ] {
            assert_eq!(p.poll(&map, 0), expected);
        }
    }

    #[test]
    fn waits_and_intervals_use_big_endian_milliseconds_across_wrap() {
        let map = [1, 0, 5, 2, 1, 0, 8, 4, 0];
        let mut p = Player::default();
        assert!(p.start(&map, 0, u32::MAX - 2));
        assert_eq!(p.poll(&map, u32::MAX - 2), None);
        assert_eq!(p.poll(&map, 1), None);
        assert_eq!(p.poll(&map, 2), None);
        assert_eq!(p.poll(&map, 262), None);
        assert_eq!(p.poll(&map, 263), key(4, true, true));
        assert_eq!(p.poll(&map, 263), key(4, false, true));
        assert_eq!(p.poll(&map, 267), None);
        assert_eq!(p.poll(&map, 268), Some(Event::End));
    }

    #[test]
    fn sequences_consume_their_own_terminators() {
        let map = [12, 0, 5, 1, 6, 0, 0, 13, 7, 8, 0, 0];
        let mut p = Player::default();
        assert!(p.start(&map, 0, 0));
        for sequence in [[5, 0x106], [7, 8]] {
            for code in sequence {
                assert_eq!(p.poll(&map, 0), key(code, true, true));
                assert_eq!(p.poll(&map, 0), key(code, false, true));
            }
            assert_eq!(p.poll(&map, 0), key(0, true, true));
        }
        assert_eq!(p.poll(&map, 0), Some(Event::End));
    }

    #[test]
    fn rejects_invalid_programs_before_any_injection() {
        let mut p = Player::default();
        for map in [
            &[][..],
            &[255],
            &[0, 0],
            &[6, 4, 99, 0],
            &[5, 0],
            &[12, 1, 2, 0],
            &[13, 1, 0],
            &[11; STORAGE + 1],
        ] {
            assert!(!p.start(map, 0, 0));
            assert_eq!(p.poll(map, 0), None);
        }
        let mut map = [9; STORAGE];
        map[STORAGE - 1] = 0;
        assert!(!p.start(&map, 128, 0));
        assert!(p.start(&map, 0, 0));
        assert_eq!(p.poll(&map, 0), None);
        assert!(p.active());
        p.cancel();
        assert_eq!(p.poll(&map, 0), None);
    }
}
