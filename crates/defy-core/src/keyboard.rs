use crate::{
    Matrix,
    layout::{Layer, default_code},
};
use defy_protocol::ROWS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Keyboard([u8; 30]),
    Consumer([u8; 9]),
    NextEffect,
}

#[derive(Default)]
pub struct Keyboard {
    map: Keymap,
    pub(crate) combos: crate::combos::Combos,
    combo: Option<u16>,
    combo_shift: bool,
    pub(crate) shift: crate::shift::Shift,
    pub(crate) playback: crate::macros::Playback,
    pub(crate) now: u32,
    previous: [u16; ROWS],
    held: [[u16; 16]; ROWS],
    momentary: [u16; ROWS],
    keys: [u8; 29],
    consumer: [u16; 4],
}

const TOGGLE: u16 = 0x4400;
const SHIFT: u16 = TOGGLE + 42;
const MOVE: u16 = TOGGLE + 84;
const LAYERS: usize = 12;

struct Keymap {
    custom: Option<[u16; 800]>,
    only_custom: bool,
    order: [u8; LAYERS],
    count: usize,
    active: u32,
    shifted: [u8; LAYERS],
}

impl Default for Keymap {
    fn default() -> Self {
        Self {
            custom: None,
            only_custom: false,
            order: [0; LAYERS],
            count: 1,
            active: 1,
            shifted: [0; LAYERS],
        }
    }
}

impl Keymap {
    fn limit(&self) -> u8 {
        if self.only_custom { 10 } else { 12 }
    }

    fn top(&self) -> u8 {
        self.order[self.count.saturating_sub(1)]
    }

    fn activate(&mut self, layer: u8) {
        if layer < self.limit() && self.active & (1 << layer) == 0 {
            self.order[self.count] = layer;
            self.count += 1;
            self.active |= 1 << layer;
        }
    }

    fn deactivate(&mut self, layer: u8) {
        if let Some(i) = self.order[..self.count].iter().position(|&l| l == layer) {
            self.order.copy_within(i + 1..self.count, i);
            self.count -= 1;
            self.order[self.count] = 0;
            self.active &= !(1 << layer);
        }
    }

    fn custom_code(&self, index: usize) -> u16 {
        self.custom
            .as_ref()
            .map_or_else(|| default_code(index), |map| map[index])
    }

    fn lookup(&self, position: usize) -> u16 {
        for &layer in self.order[..self.count].iter().rev() {
            let index = layer as usize * 80 + position;
            if !self.only_custom && layer < 2 {
                return default_code(index);
            }
            let index = if self.only_custom { index } else { index - 160 };
            let code = self.custom_code(index);
            if code != 0xffff {
                return code;
            }
        }
        if self.only_custom {
            self.custom_code(position)
        } else {
            default_code(position)
        }
    }

    fn press_layer(&mut self, code: u16) -> bool {
        if code >= MOVE {
            let target = (code - MOVE) as u8;
            self.count = 0;
            self.active = 0;
            self.activate(if target < self.limit() { target } else { 0 });
        } else if code >= SHIFT {
            match (code - SHIFT) as u8 {
                33 => self.deactivate(self.top()),
                34 => self.activate(self.top() + 1),
                target if target < self.limit() => {
                    self.shifted[target as usize] += 1;
                    self.activate(target);
                }
                _ => return false,
            }
            return true;
        } else {
            let target = (code - TOGGLE) as u8;
            if target > 0 && target < self.limit() && self.active & (1 << target) != 0 {
                self.deactivate(target);
            } else {
                self.activate(target);
            }
        }
        false
    }

    fn release_shift(&mut self, code: u16) {
        match (code - SHIFT) as u8 {
            33 => self.activate(self.top() + 1),
            34 => self.deactivate(self.top()),
            target if target < LAYERS as u8 => {
                let held = &mut self.shifted[target as usize];
                *held -= 1;
                if *held == 0 {
                    self.deactivate(target);
                }
            }
            _ => {}
        }
    }
}

fn add_usage(raw: u16, keys: &mut [u8; 29], media: &mut core::slice::IterMut<'_, u16>) {
    match raw {
        raw @ 0..=0x1fff => {
            if raw > 0xff {
                let flags = (raw >> 8) as u8;
                keys[0] |= (flags & 1)
                    | ((flags & 2) << 1)
                    | ((flags & 4) << 4)
                    | ((flags & 8) >> 2)
                    | ((flags & 16) >> 1);
            }
            match raw as u8 {
                code @ 0xe0..=0xe7 => keys[0] |= 1 << (code - 0xe0),
                code @ 4..=0xdd => keys[1 + usize::from(code / 8)] |= 1 << (code % 8),
                _ => {}
            }
        }
        code @ 0x4800..=0x4bff => {
            if let Some(slot) = media.next() {
                *slot = code & 0x03ff;
            }
        }
        _ => {}
    }
}

impl Keyboard {
    pub fn tick(&mut self, now: u32) -> bool {
        self.now = now;
        let mut changed = self.playback.tick(now);
        if self.shift.pending()
            && let Some((position, code)) = self.shift.tick(now)
        {
            self.held[position / 16][position % 16] = code;
            changed = true;
        }
        changed || self.combos.pending()
    }

    pub fn configure_keymap(&mut self, custom: &[u16; 800], only_custom: bool) {
        self.map.custom = Some(*custom);
        self.map.only_custom = only_custom;
        self.set_active_layers(self.active_layers());
    }

    pub fn set_active_layers(&mut self, mask: u32) {
        for layer in 0..LAYERS as u8 {
            if layer < self.map.limit() && mask & (1 << layer) != 0 {
                self.map.activate(layer);
            } else {
                self.map.deactivate(layer);
            }
        }
    }

    pub fn active_layers(&self) -> u32 {
        self.map.active
    }

    pub fn set_layer(&mut self, layer: Layer) {
        self.set_active_layers(match layer {
            Layer::Qwerty => 1,
            Layer::Numpad => 2,
        });
    }

    pub fn layer(&self) -> Layer {
        if self.map.top() == 1 {
            Layer::Numpad
        } else {
            Layer::Qwerty
        }
    }

    pub fn scan(&mut self, matrix: &Matrix, emit: impl FnMut(Output)) {
        self.scan_rows(matrix.rows(), || {}, emit);
    }

    /// Service other work every 16 held positions or momentary releases.
    pub fn scan_rows(
        &mut self,
        rows: [u16; ROWS],
        mut service: impl FnMut(),
        mut emit: impl FnMut(Output),
    ) {
        let (effective, combo) = self
            .combos
            .update_mapped(rows, self.map.top(), self.now, |pos| self.map.lookup(pos));
        while let Some((prior, action)) = self.combos.take_deferred() {
            self.process(prior, action, &mut service, &mut emit);
        }
        self.process(effective, combo, service, emit);
    }

    fn tap(&mut self, code: u16, emit: &mut impl FnMut(Output)) {
        let original = self.keys;
        let original_media = self.consumer;
        let mut keys = original;
        let mut consumer = original_media;
        add_usage(code, &mut keys, &mut consumer.iter_mut());
        self.update_keys(keys, emit);
        self.update_keys(original, emit);
        if consumer != original_media {
            self.consumer = consumer;
            emit(self.consumer_report());
            self.consumer = original_media;
            emit(self.consumer_report());
        }
    }

    fn process(
        &mut self,
        rows: [u16; ROWS],
        combo: Option<u16>,
        mut service: impl FnMut(),
        mut emit: impl FnMut(Output),
    ) {
        let mut keys = [0; 29];
        let mut consumer = [0; 4];
        let mut media = consumer.iter_mut();
        let mut processed = 0;
        for (row, &now) in rows.iter().enumerate() {
            let mut released = self.previous[row] & !now;
            let shifted = self.momentary[row];
            self.momentary[row] &= now;
            while released != 0 {
                let col = released.trailing_zeros() as usize;
                self.shift.release(row * 16 + col, self.now);
                if let Some(tap) = self.shift.take_tap() {
                    self.tap(tap, &mut emit);
                }
                if shifted & (1 << col) != 0 {
                    self.map.release_shift(self.held[row][col]);
                }
                released &= released - 1;
                processed += 1;
                if processed == 16 {
                    service();
                    processed = 0;
                }
            }
        }
        for (row, mut bits) in rows.into_iter().enumerate() {
            while bits != 0 {
                let column = bits.trailing_zeros() as usize;
                bits &= bits - 1;

                let mask = 1 << column;
                if self.previous[row] & mask == 0 {
                    let position = row * 16 + column;
                    self.shift.set_role_pending(false);
                    let action =
                        self.shift
                            .transform(self.map.lookup(position), position, self.now);
                    if let Some(tap) = self.shift.take_tap() {
                        self.tap(tap, &mut emit);
                    }
                    self.held[row][column] = action;
                    match action {
                        0x4400..=0x44ff => {
                            if self.map.press_layer(action) {
                                self.momentary[row] |= mask;
                            }
                        }
                        0x4300 => emit(Output::NextEffect),
                        raw if crate::macros::macro_id(raw).is_some() => self
                            .playback
                            .start(crate::macros::macro_id(raw).unwrap(), self.now),
                        _ => {}
                    }
                }
                add_usage(self.held[row][column], &mut keys, &mut media);
                processed += 1;
                if processed == 16 {
                    service();
                    processed = 0;
                }
            }
        }
        if self.combo != combo {
            if let Some(old) = self.combo
                && self.combo_shift
            {
                self.map.release_shift(old);
            }
            self.combo_shift = false;
            self.combo = combo;
            if let Some(code) = combo {
                if (0x4400..=0x44ff).contains(&code) {
                    self.combo_shift = self.map.press_layer(code);
                }
                if let Some(id) = crate::macros::macro_id(code) {
                    self.playback.start(id, self.now);
                }
            }
        }
        if let Some(code) = combo {
            add_usage(code, &mut keys, &mut media);
        }
        for &key in self.playback.visible() {
            add_usage(key, &mut keys, &mut media);
        }
        self.previous = rows;

        if self.keys[0] != keys[0] {
            // Release old usages before changing modifiers, then add new usages.
            let mut retained = self.keys;
            for (old, new) in retained[1..].iter_mut().zip(&keys[1..]) {
                *old &= new;
            }
            self.update_keys(retained, &mut emit);
            retained[0] = keys[0];
            self.update_keys(retained, &mut emit);
        }
        self.update_keys(keys, &mut emit);
        if self.consumer != consumer {
            self.consumer = consumer;
            emit(self.consumer_report());
        }
    }

    pub fn reconnect(&mut self, mut emit: impl FnMut(Output)) {
        self.playback.cancel();
        self.shift.reset();
        self.combos.reset();
        self.keys = [0; 29];
        self.consumer = [0; 4];
        emit(self.keyboard_report());
        emit(self.consumer_report());
    }

    fn update_keys(&mut self, keys: [u8; 29], emit: &mut impl FnMut(Output)) {
        if keys != self.keys {
            self.keys = keys;
            emit(self.keyboard_report());
        }
    }

    fn keyboard_report(&self) -> Output {
        let mut bytes = [0; 30];
        bytes[0] = 1;
        bytes[1..].copy_from_slice(&self.keys);
        Output::Keyboard(bytes)
    }

    fn consumer_report(&self) -> Output {
        let mut bytes = [0; 9];
        bytes[0] = 3;
        for (pair, code) in bytes[1..]
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(self.consumer)
        {
            *pair = code.to_le_bytes();
        }
        Output::Consumer(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(keyboard: &mut Keyboard, bits: u16) {
        keyboard.scan_rows([bits, 0, 0, 0, 0], || {}, |_| {});
    }

    #[test]
    fn extended_and_custom_only_layers_follow_activation_order() {
        let mut k = Keyboard::default();
        assert_eq!(k.active_layers(), 1);
        k.set_active_layers(1 << 3);
        assert_eq!(k.map.lookup(1), 0x3a);
        k.set_active_layers(1);
        let mut map = [0xffff; 800];
        map[0] = 4;
        map[80] = 5;
        map[720] = 6;
        k.configure_keymap(&map, false);
        assert_eq!(k.map.lookup(0), 0x29);
        k.set_active_layers(1 << 11);
        assert_eq!(k.map.lookup(0), 6);
        k.set_active_layers((1 << 11) | (1 << 2));
        assert_eq!(k.map.lookup(0), 4);
        assert_eq!(k.map.lookup(1), 0x1e);
        k.configure_keymap(&map, true);
        assert_eq!(k.active_layers(), 1 << 2);
        assert_eq!(k.map.lookup(0), 4);
        k.set_active_layers(u32::MAX);
        assert_eq!(k.active_layers(), 0x3ff);
        assert_eq!(k.map.lookup(0), 6);
        k.set_active_layers(3);
        assert_eq!(k.map.lookup(0), 5);
    }

    #[test]
    fn toggle_and_move_are_edges_and_transparent_differs_from_empty() {
        let mut k = Keyboard::default();
        let mut map = [0xffff; 800];
        map[..4].copy_from_slice(&[TOGGLE + 1, 4, 5, MOVE + 2]);
        map[81] = 0;
        map[163] = MOVE;
        k.configure_keymap(&map, true);
        scan(&mut k, 1);
        scan(&mut k, 1);
        assert_eq!(k.active_layers(), 3);
        scan(&mut k, 6);
        assert_eq!(k.keys[1], 1 << 5);
        scan(&mut k, 1);
        assert_eq!(k.active_layers(), 1);
        scan(&mut k, 8);
        assert_eq!(k.active_layers(), 4);
        scan(&mut k, 0);
        scan(&mut k, 8);
        assert_eq!(k.active_layers(), 1);
    }

    #[test]
    fn duplicate_shifts_and_held_keys_survive_remapping() {
        let mut k = Keyboard::default();
        let mut map = [0xffff; 800];
        map[..4].copy_from_slice(&[SHIFT + 1, SHIFT + 1, 4, 5]);
        map[82] = 6;
        map[83] = 7;
        k.configure_keymap(&map, true);
        scan(&mut k, 3);
        scan(&mut k, 6);
        assert_eq!(k.active_layers(), 3);
        assert_eq!(k.keys[1], 1 << 6);
        map[2] = 7;
        k.configure_keymap(&map, true);
        scan(&mut k, 12);
        assert_eq!(k.active_layers(), 1);
        assert_eq!(k.keys[1], (1 << 5) | (1 << 6));
        scan(&mut k, 0);
        assert_eq!(k.keys, [0; 29]);
        scan(&mut k, 4);
        assert_eq!(k.keys[1], 1 << 7);
    }

    #[test]
    fn chords_and_ten_bit_consumer_codes_release_independently() {
        let mut k = Keyboard::default();
        let mut map = [0; 800];
        map[..4].copy_from_slice(&[0x0904, 0x1605, 0x4a23, 0xe4]);
        k.configure_keymap(&map, true);
        scan(&mut k, 15);
        assert_eq!(k.keys[..2], [0x5f, 0x30]);
        assert_eq!(k.consumer, [0x223, 0, 0, 0]);
        scan(&mut k, 1);
        assert_eq!(k.keys[..2], [3, 0x10]);
        assert_eq!(k.consumer, [0; 4]);
        scan(&mut k, 0);
        assert_eq!(k.keys, [0; 29]);
    }

    #[test]
    fn unavailable_shift_is_ignored_across_mode_changes() {
        let mut k = Keyboard::default();
        let mut map = [0; 800];
        map[0] = SHIFT + 11;
        k.configure_keymap(&map, true);
        scan(&mut k, 1);
        assert_eq!(k.active_layers(), 1);
        k.configure_keymap(&map, false);
        k.set_active_layers(1 << 11);
        scan(&mut k, 0);
        assert_eq!(k.active_layers(), 1 << 11);
    }
}
