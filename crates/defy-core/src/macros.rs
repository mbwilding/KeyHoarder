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
struct Frame {
    pos: u16,
    interval: u16,
    sequence: u8,
    id: u8,
    explicit: bool,
    tap: bool,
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

impl Frame {
    fn byte(&mut self, map: &[u8]) -> Option<u8> {
        let b = *map.get(self.pos as usize)?;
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

const PROGRAMS: usize = COUNT as usize;

pub struct Player {
    frame: Frame,
    callers: [Frame; PROGRAMS - 1],
    depth: u8,
    active: [u32; 4],
    ends: [u16; PROGRAMS],
    indexed: u8,
    index: Frame,
    exhausted: bool,
    pending: Option<u8>,
    started: u32,
    due: u32,
    release: Option<u16>,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            frame: Frame::default(),
            callers: [Frame::default(); PROGRAMS - 1],
            depth: 0,
            active: [0; 4],
            ends: [0; PROGRAMS],
            indexed: 0,
            index: Frame::default(),
            exhausted: false,
            pending: None,
            started: 0,
            due: 0,
            release: None,
        }
    }
}

impl Player {
    pub fn active(&self) -> bool {
        self.depth != 0
    }

    pub fn cancel(&mut self) {
        self.depth = 0;
        self.active = [0; 4];
        self.pending = None;
        self.release = None;
    }

    fn offset(&self, id: u8) -> u16 {
        if id == 0 {
            0
        } else {
            self.ends[id as usize - 1]
        }
    }

    fn index_step(&mut self, map: &[u8]) {
        match self.index.step(map) {
            None => self.exhausted = true,
            Some(Step::End) => {
                if self.indexed != 0 && self.index.pos == self.offset(self.indexed) + 1 {
                    self.exhausted = true;
                    return;
                }
                self.ends[self.indexed as usize] = self.index.pos;
                self.indexed += 1;
            }
            _ => {}
        }
    }

    fn enter(&mut self, id: u8) -> bool {
        if id >= self.indexed {
            return false;
        }
        let pos = self.offset(id);
        let word = &mut self.active[id as usize / 32];
        let bit = 1 << (id % 32);
        if *word & bit != 0 {
            return false;
        }
        *word |= bit;
        if self.depth != 0 {
            self.callers[self.depth as usize - 1] = self.frame;
        }
        self.depth += 1;
        self.frame = Frame {
            id,
            pos,
            ..Frame::default()
        };
        true
    }

    pub fn start(&mut self, map: &[u8], id: u8, now: u32) -> bool {
        if self.active() || map.len() > STORAGE || u16::from(id) >= COUNT {
            return false;
        }
        self.indexed = 0;
        self.index = Frame::default();
        self.exhausted = false;
        while self.indexed <= id && !self.exhausted {
            self.index_step(map);
        }
        self.started = now;
        self.due = now;
        self.enter(id)
    }

    fn finish_call(&mut self, id: u8, now: u32) -> Event {
        let code = FIRST + u16::from(id);
        if self.frame.tap {
            self.release = Some(code);
        } else {
            self.due = now.wrapping_add(self.frame.interval.into());
        }
        Event::Key {
            code,
            pressed: true,
            report: self.frame.tap || !self.frame.explicit,
        }
    }

    pub fn poll(&mut self, map: &[u8], now: u32) -> Option<Event> {
        if !self.active() || (now.wrapping_sub(self.due) as i32) < 0 {
            return None;
        }
        if let Some(code) = self.release.take() {
            self.due = now.wrapping_add(self.frame.interval.into());
            return Some(Event::Key {
                code,
                pressed: false,
                report: true,
            });
        }
        for _ in 0..8 {
            if let Some(id) = self.pending {
                if id >= self.indexed && !self.exhausted {
                    self.index_step(&map[..map.len().min(STORAGE)]);
                    continue;
                }
                self.pending = None;
                if !self.enter(id) {
                    return Some(self.finish_call(id, now));
                }
            }
            let frame = &mut self.frame;
            let program = map
                .get(..self.ends[frame.id as usize] as usize)
                .unwrap_or_default();
            let mut delay = u32::from(frame.interval);
            let mut event = None;
            match frame.step(program) {
                Some(Step::Interval(ms)) => {
                    frame.interval = ms;
                    delay = ms.into();
                }
                Some(Step::Wait(ms)) => delay += u32::from(ms),
                Some(Step::Explicit(value)) => frame.explicit = value,
                Some(Step::Report) => event = Some(Event::Report),
                Some(step @ (Step::Key(code, true) | Step::Tap(code)))
                    if macro_id(code).is_some() =>
                {
                    frame.tap = matches!(step, Step::Tap(_));
                    self.pending = macro_id(code);
                    continue;
                }
                Some(Step::Key(code, pressed)) => {
                    event = Some(Event::Key {
                        code,
                        pressed,
                        report: !frame.explicit,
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
                    let id = frame.id;
                    self.active[id as usize / 32] &= !(1 << (id % 32));
                    self.depth -= 1;
                    if self.depth == 0 {
                        return Some(Event::End);
                    }
                    self.frame = self.callers[self.depth as usize - 1];
                    return Some(self.finish_call(id, now));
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

pub(crate) enum Control {
    Led(u16),
    Layer(crate::layout::LayerAction, bool),
}

#[derive(Default)]
pub(crate) struct Playback {
    map: Option<MacroMap>,
    player: Player,
    working: Auxiliary,
    shown: Auxiliary,
    overlay: u8,
    pub(crate) published: bool,
    pub(crate) activity: bool,
    pub(crate) control: Option<Control>,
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
        self.release |= self.keyboard.active() || self.published;
        self.keyboard = MacroKeyboard::default();
        self.published = false;
        self.activity = false;
        self.control = None;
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
        restore_modifiers: bool,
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
                self.published = false;
                if !restore_modifiers && !self.keyboard.dirty() && self.working == self.shown {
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
                    self.control = Some(Control::Led(code));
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
                } else if let Some(action) = crate::layout::LayerAction::decode(code) {
                    self.control = Some(Control::Layer(action, pressed));
                } else {
                    self.working.edge(code, pressed);
                }
                if !report {
                    return true;
                }
            }
            Some(Event::Report) => {}
        }
        self.published = self.active();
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
        let mut empty = Player::default();
        assert!(empty.start(&[0, 0], 0, 0));
        assert_eq!(empty.poll(&[0, 0], 0), Some(Event::End));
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
    fn nested_waits_intervals_and_report_modes_are_local() {
        let [hi, lo] = (FIRST + 1).to_be_bytes();
        let map = [
            9, 1, 0, 5, 3, hi, lo, 4, hi, lo, 11, 0, 6, 4, 1, 0, 2, 2, 0, 9, 9, 7, 4, 0,
        ];
        let mut p = Player::default();
        assert!(p.start(&map, 0, 0));
        assert_eq!(p.poll(&map, 0), None);
        assert_eq!(p.poll(&map, 5), key(4, true, true));
        assert_eq!(p.poll(&map, 5), None);
        assert_eq!(p.poll(&map, 7), None);
        assert_eq!(p.poll(&map, 17), None);
        assert_eq!(p.poll(&map, 18), None);
        assert_eq!(p.poll(&map, 20), key(4, false, false));
        assert_eq!(p.poll(&map, 22), key(FIRST + 1, true, false));
        assert_eq!(p.poll(&map, 26), None);
        assert_eq!(p.poll(&map, 27), key(FIRST + 1, false, false));
        assert_eq!(p.poll(&map, 32), Some(Event::Report));
        assert_eq!(p.poll(&map, 37), Some(Event::End));
    }

    #[test]
    fn nested_sequence_taps_resume_and_can_call_the_same_child_again() {
        let [hi, lo] = FIRST.to_be_bytes();
        let map = [9, 6, 4, 0, 9, 12, hi, lo, hi, lo, 0, 5, 0, 0, 6, 6, 0];
        let mut p = Player::default();
        assert!(p.start(&map, 1, 0));
        for _ in 0..2 {
            assert_eq!(p.poll(&map, 0), key(4, true, false));
            assert_eq!(p.poll(&map, 0), key(FIRST, true, true));
            assert_eq!(p.poll(&map, 0), key(FIRST, false, true));
        }
        assert_eq!(p.poll(&map, 0), key(5, true, true));
        assert_eq!(p.poll(&map, 0), key(5, false, true));
        assert_eq!(p.poll(&map, 0), key(0, true, true));
        assert_eq!(p.poll(&map, 0), key(6, true, false));
        assert_eq!(p.poll(&map, 0), Some(Event::End));
    }

    #[test]
    fn forward_lookup_yields_and_bad_children_do_not_inject_partial_programs() {
        let [hi, lo] = (FIRST + 1).to_be_bytes();
        let mut map = [9; STORAGE];
        map[..6].copy_from_slice(&[3, hi, lo, 6, 5, 0]);
        map[6..8].copy_from_slice(&[6, 4]);
        let mut p = Player::default();
        assert!(p.start(&map, 0, 0));
        assert_eq!(p.poll(&map, 0), None);
        assert_eq!(p.index.pos, 14);
        p.cancel();
        assert!(!p.active());
        assert!(p.start(&map, 0, 0));
        for _ in 0..255 {
            assert_eq!(p.poll(&map, 0), None);
        }
        assert_eq!(p.poll(&map, 0), key(FIRST + 1, true, true));
        assert_eq!(p.poll(&map, 0), key(5, true, true));
        assert_eq!(p.poll(&map, 0), Some(Event::End));
    }

    #[test]
    fn full_depth_cycle_skips_the_recursive_call_and_unwinds_in_order() {
        let mut map = [0; PROGRAMS * 4];
        for (i, program) in map.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let [hi, lo] = (FIRST + (i as u16 + 1) % COUNT).to_be_bytes();
            program.copy_from_slice(&[3, hi, lo, 0]);
        }
        let mut p = Player::default();
        assert!(p.start(&map, 0, 0));
        for _ in 0..PROGRAMS {
            if let Some(event) = p.poll(&map, 0) {
                assert_eq!(Some(event), key(FIRST, true, true));
                break;
            }
        }
        assert_eq!(p.depth as usize, PROGRAMS);
        for id in (1..COUNT).rev() {
            assert_eq!(p.poll(&map, 0), key(FIRST + id, true, true));
        }
        assert_eq!(p.poll(&map, 0), Some(Event::End));
        assert!(!p.active());
    }

    #[test]
    fn rejects_invalid_programs_before_any_injection() {
        let mut p = Player::default();
        for map in [
            &[][..],
            &[255],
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
