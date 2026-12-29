use keyboard_bluetooth::{
    bonds::COUNT,
    menu::{Choice, Mapping, Menu},
};

#[derive(Default)]
pub struct Slots;

impl Mapping for Slots {
    const COLUMNS: u16 = 0x3e;
    const EXIT: u16 = 0;
    const REJOIN_MS: u32 = 60;

    fn slot(column: u8) -> Option<u8> {
        column.checked_sub(1).filter(|&i| i < 5)
    }
}

pub const THUMBS: [u16; 4] = [0, 0, 0, 0x38];

pub struct Picker {
    menu: Menu<Slots, 4>,
    start: u32,
    released: bool,
    shortcut: Shortcut,
}

impl Picker {
    pub fn new(start: u32) -> Self {
        Self {
            menu: Menu::default(),
            start,
            released: false,
            shortcut: Shortcut::default(),
        }
    }

    pub fn sample(
        &mut self,
        keys: [u16; 4],
        occupied: [bool; COUNT],
        powered: bool,
        now: u32,
    ) -> Option<Choice> {
        if self.shortcut.pressed(keys, now) {
            *self = Self::new(now);
            return None;
        }
        self.released |= keys == [0; 4];
        if now.wrapping_sub(self.start) >= 30000 || (self.released && keys[3] != 0 && powered) {
            return powered.then_some(Choice::Exit);
        }
        self.menu.sample(keys, Slots::COLUMNS, occupied, now)
    }
}

#[derive(Default)]
pub struct Shortcut(Option<u32>);

impl Shortcut {
    pub fn pressed(&mut self, rows: [u16; 4], now: u32) -> bool {
        if rows != THUMBS {
            self.0 = None;
            return false;
        }
        now.wrapping_sub(*self.0.get_or_insert(now)) >= 1000
    }
}

#[derive(Default)]
pub struct Passkey {
    digits: [u8; 6],
    count: usize,
    released: bool,
}

impl Drop for Passkey {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.digits);
    }
}

impl Passkey {
    pub fn sample(&mut self, [top, home, bottom, thumbs]: [u16; 4]) -> Option<[u8; 6]> {
        if top | home | bottom | thumbs == 0 {
            self.released = true;
            return (self.count == 6).then_some(self.digits);
        }
        if !core::mem::take(&mut self.released) || bottom | thumbs != 0 {
            return None;
        }
        let column = match (top, home) {
            (bit, 0) if bit.is_power_of_two() && bit & 0x7fe != 0 => bit.trailing_zeros(),
            (0, bit) if bit.is_power_of_two() && bit & 0x3e != 0 => 5 + bit.trailing_zeros(),
            _ => return None,
        };
        if self.count < 6 {
            self.digits[self.count] = b'0' + (column % 10) as u8;
            self.count += 1;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_slots_only_pair_on_release_inside_the_menu_window() {
        let mut menu = Picker::new(u32::MAX - 5);
        let mut sample = |keys, time| menu.sample(keys, [false; 5], false, time);
        assert_eq!(sample(THUMBS, 0), None);
        assert_eq!(sample([0; 4], 10), None);
        assert_eq!(sample([2, 0, 0, 0], 30000), None);
        assert_eq!(sample([0; 4], 30050), None);
        assert_eq!(sample(THUMBS, 30055), None);
        assert_eq!(sample(THUMBS, 31055), None);
        assert_eq!(sample([0; 4], 31100), None);
        assert_eq!(sample([32, 0, 0, 0], 31150), None);
        assert_eq!(sample([0; 4], 31200), Some(Choice::Pair(4)));
    }

    #[test]
    fn cabled_picker_requires_a_fresh_thumb_press_to_exit() {
        let mut menu = Picker::new(0);
        let mut sample = |keys, time| menu.sample(keys, [true; 5], true, time);
        assert_eq!(sample(THUMBS, 0), None);
        assert_eq!(sample([0, 0, 0, 8], 12), None);
        assert_eq!(sample([0; 4], 20), None);
        assert_eq!(sample([0, 0, 0, 8], 55), Some(Choice::Exit));
        assert_eq!(sample([0; 4], 30000), Some(Choice::Exit));
    }

    #[test]
    fn slots_require_release_and_forget_requires_a_continuous_hold() {
        for i in 0..5 {
            let mut menu = Menu::<Slots, 4>::default();
            let bit = 2 << i;
            let mut sample =
                |top, below, time| menu.sample([top, below, 0, 0], 0x3e, [true; 5], time);
            assert_eq!(sample(bit, 0, 1), None);
            assert_eq!(sample(0, 0, 2), None);
            assert_eq!(sample(bit, 0, 10), None);
            assert_eq!(sample(0, 0, 20), Some(Choice::Reconnect(i)));
            assert_eq!(sample(0, bit, 100), None);
            assert_eq!(sample(0, bit, 1099), None);
            assert_eq!(sample(0, bit, 1100), Some(Choice::Forget(i)));
        }
    }

    #[test]
    fn digits_require_release_and_can_be_entered_on_the_left_alone() {
        let mut pad = Passkey::default();
        for (i, key) in [2, 2, 8, 16, 32, 32].into_iter().enumerate() {
            assert_eq!(pad.sample([0; 4]), None);
            let rows = if i < 3 {
                [key, 0, 0, 0]
            } else {
                [0, key, 0, 0]
            };
            assert_eq!(pad.sample(rows), None);
            assert_eq!(pad.sample(rows), None);
        }
        assert_eq!(pad.sample([0; 4]), Some(*b"113900"));
    }

    #[test]
    fn shortcut_requires_all_three_left_thumbs() {
        let mut s = Shortcut::default();
        assert!(!s.pressed([0, 0, 0, 0x38], 0));
        assert!(!s.pressed([0, 0, 0, 0x30], 990));
        assert!(!s.pressed([0, 0, 0, 0x38], 1000));
        assert!(s.pressed([0, 0, 0, 0x38], 2000));
    }
}
