#[cfg(any(has_audio, test))]
mod audio;
pub mod idle;
mod macro_layers;
#[cfg(test)]
mod macro_reports;
mod oneshot;

use crate::geometry::{CAPACITY, COLUMNS, KEYS, LAYERS, POSITIONS, ROWS};
#[cfg(test)]
use crate::layout::{MOVE, SHIFT, TOGGLE};
use crate::{
    entries::{Entries, first_column},
    hid::{KEYBOARD_REPORT_BYTES, KEYBOARD_REPORT_ID},
    layout::{Action, Layer, LayerAction, default_code},
    lighting::Direction,
    macros::Control,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Keyboard([u8; KEYBOARD_REPORT_BYTES]),
    Consumer([u8; 9]),
    System(hid_reports::SystemControl),
    Effect(Direction),
    LightControl(u16),
    LightingEnabled(bool),
    Sleep(bool),
    Layer(u8),
    Overlay { toggle: bool, held: bool },
}

#[cfg(feature = "pairing-key")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BluetoothRequest {
    pub action: u8,
    pub position: Option<u8>,
}

#[derive(Default)]
pub struct Keyboard {
    pub gestures: crate::gestures::Gestures,
    /// The matrix as last scanned; `previous` is what the gestures have let through.
    target: [u16; ROWS],
    resolved: Option<u16>,
    overlay_held: bool,
    #[cfg(feature = "loader-key")]
    loader_press: Option<u8>,
    #[cfg(feature = "pairing-key")]
    pairing_request: Option<BluetoothRequest>,
    map: Keymap,
    oneshot: oneshot::OneShot,
    mouse_positions: [u16; ROWS],
    pub pointer: crate::pointer::Pointer,
    pub chords: crate::chords::Chords,
    chord: Option<u16>,
    chord_shift: bool,
    pub idle: idle::Idle,
    #[cfg(has_audio)]
    pub audio: audio::Audio,
    pending_effect: Option<Direction>,
    pub shift: crate::shift::Shift,
    pub entries: Entries,
    pub(crate) playback: crate::macros::Playback,
    pub(crate) now: u32,
    previous: [u16; ROWS],
    held: [[u16; COLUMNS]; ROWS],
    momentary: [u16; ROWS],
    restore_layers: bool,
    keys: [u8; 29],
    injected_modifiers: u8,
    allowed_flags: u8,
    requested_flags: u8,
    direct_modifiers: u8,
    last_usage: u8,
    consumer: [u16; 4],
}

pub(crate) fn led_control(code: u16) -> bool {
    code >> 8 == Action::NextEffect.code() >> 8
        || (hid_reports::names::LAYER_RED..=hid_reports::names::HUE_UP).contains(&code)
}

fn reaches_idle(code: u16) -> bool {
    !led_control(code)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transparency([u16; CAPACITY.keys.div_ceil(16)]);

impl Default for Transparency {
    fn default() -> Self {
        Self::new()
    }
}

impl Transparency {
    pub const FACTORY: Self = Self::for_board(&keyboards::BOARD);

    pub const fn for_board(board: &keyboards::Keyboard) -> Self {
        let mut mask = Self::new();
        let mut i = 0;
        while i < crate::geometry::LAYERS * board.positions() {
            mask.set(i, board.factory_code(i));
            i += 1;
        }
        mask
    }

    pub const fn new() -> Self {
        Self([0; CAPACITY.keys.div_ceil(16)])
    }

    pub const fn set(&mut self, index: usize, code: u16) {
        let bit = 1 << (index % 16);
        let row = &mut self.0[index / 16];
        if code == Action::Trans.code() {
            *row |= bit;
        } else {
            *row &= !bit;
        }
    }

    fn contains(&self, index: usize) -> bool {
        self.0[index / 16] & (1 << (index % 16)) != 0
    }
}

struct Keymap {
    transparency: Transparency,
    frozen: Option<Transparency>,
    custom: Option<[u16; KEYS]>,
    order: [u8; LAYERS],
    count: usize,
    active: u32,
    shifted: [u8; LAYERS],
    temporary: macro_layers::Temporary,
}

impl Default for Keymap {
    fn default() -> Self {
        Self {
            transparency: Transparency::FACTORY,
            frozen: None,
            custom: None,
            order: [0; LAYERS],
            count: 1,
            active: 1,
            shifted: [0; LAYERS],
            temporary: macro_layers::Temporary::default(),
        }
    }
}

impl Keymap {
    fn top(&self) -> u8 {
        self.order[self.count.saturating_sub(1)]
    }

    pub fn activate(&mut self, layer: u8, emit: &mut impl FnMut(Output)) {
        if layer < LAYERS as u8 && self.active & (1 << layer) == 0 {
            self.temporary.reactivated(layer);
            self.order[self.count] = layer;
            self.count += 1;
            self.frozen = None;
            self.active |= 1 << layer;
            emit(Output::Layer(layer));
        }
    }

    pub fn deactivate(&mut self, layer: u8, emit: &mut impl FnMut(Output)) {
        if let Some(i) = self.order[..self.count].iter().position(|&l| l == layer) {
            self.order.copy_within(i + 1..self.count, i);
            self.count -= 1;
            self.order[self.count] = 0;
            self.frozen = None;
            self.active &= !(1 << layer);
            self.temporary.added &= !(1 << layer);
            emit(Output::Layer(self.top()));
        }
    }

    fn custom_code(&self, index: usize) -> u16 {
        self.custom
            .as_ref()
            .map_or_else(|| default_code(index), |map| map[index])
    }

    fn lookup(&self, position: usize) -> u16 {
        for &layer in self.order[..self.count].iter().rev() {
            let index = layer as usize * POSITIONS + position;
            let code = self.custom_code(index);
            let transparent = match &self.frozen {
                None => code == Action::Trans.code(),
                Some(mask) => mask.contains(index),
            };
            if !transparent {
                return code;
            }
        }
        self.custom_code(position)
    }

    pub fn move_to(&mut self, layer: u8, emit: &mut impl FnMut(Output)) {
        self.temporary.clear();
        self.count = 0;
        self.active = 0;
        self.activate(if layer < LAYERS as u8 { layer } else { 0 }, emit);
    }

    fn layer_edge(&mut self, action: LayerAction, pressed: bool, emit: &mut impl FnMut(Output)) {
        use LayerAction::*;
        match (action, pressed) {
            (Move(layer), true) => self.move_to(layer, emit),
            (Toggle(layer), true) => {
                if layer > 0 && layer < LAYERS as u8 && self.active & (1 << layer) != 0 {
                    self.deactivate(layer, emit);
                } else {
                    self.activate(layer, emit);
                }
            }
            (Move(_) | Toggle(_), false) => {}
            (Previous, true) | (Next, false) => self.deactivate(self.top(), emit),
            (Next, true) | (Previous, false) => self.activate(self.top() + 1, emit),
            (Shift(layer), true) => self.activate(layer, emit),
            (Shift(layer), false) => self.deactivate(layer, emit),
        }
    }

    fn press_layer(&mut self, action: LayerAction, emit: &mut impl FnMut(Output)) -> bool {
        if let LayerAction::Shift(target) = action {
            if target >= LAYERS as u8 {
                return false;
            }
            self.shifted[target as usize] += 1;
        }
        self.layer_edge(action, true, emit);
        !matches!(action, LayerAction::Move(_) | LayerAction::Toggle(_))
    }

    fn release_shift(&mut self, code: u16, emit: &mut impl FnMut(Output)) {
        if let Some(action) = LayerAction::decode(code) {
            self.release_layer(action, emit);
        }
    }

    fn release_layer(&mut self, action: LayerAction, emit: &mut impl FnMut(Output)) {
        if let LayerAction::Shift(target) = action {
            let held = &mut self.shifted[target as usize];
            *held -= 1;
            if *held != 0 {
                return;
            }
        }
        self.layer_edge(action, false, emit);
    }
}

pub(crate) fn hid_modifiers(flags: u8) -> u8 {
    (flags & 1) | ((flags & 2) << 1) | ((flags & 4) << 4) | ((flags & 8) >> 2) | ((flags & 16) >> 1)
}

fn press_usage(usage: u8, keys: &mut [u8; 29]) {
    match usage {
        code @ 0xe0..=0xe7 => keys[0] |= 1 << (code - 0xe0),
        code @ 4..=0xdd => keys[1 + usize::from(code / 8)] |= 1 << (code % 8),
        _ => {}
    }
}

fn add_usage(raw: u16, keys: &mut [u8; 29], media: &mut core::slice::IterMut<'_, u16>) {
    let mut flags = 0;
    add_held(raw, keys, media, &mut flags);
    keys[0] |= hid_modifiers(flags);
}

fn add_held(
    raw: u16,
    keys: &mut [u8; 29],
    media: &mut core::slice::IterMut<'_, u16>,
    requested: &mut u8,
) {
    match raw {
        raw @ 0..=0x1fff => {
            if raw > 0xff {
                let flags = (raw >> 8) as u8;
                if (0xe0..=0xe7).contains(&(raw as u8)) {
                    keys[0] |= hid_modifiers(flags);
                } else {
                    *requested |= flags;
                }
            }
            press_usage(raw as u8, keys);
        }
        code if hid_reports::is_consumer(code) => {
            if let Some(slot) = media.next() {
                *slot = code & 0x03ff;
            }
        }
        _ => {}
    }
}

impl Keyboard {
    pub fn uses_custom_map(&self) -> bool {
        self.map.custom.is_some()
    }

    pub fn gesture_edge(&self, position: usize) -> bool {
        self.gestures.pending()
            || crate::gestures::gesture(&self.entries.entry(self.map.lookup(position)))
    }

    pub fn mouse_report(&mut self, changed: bool) -> Option<[u8; 6]> {
        if !changed && !self.pointer.moving() {
            return None;
        }
        let held = self
            .held
            .iter()
            .zip(self.mouse_positions)
            .flat_map(|(row, mut bits)| {
                core::iter::from_fn(move || {
                    if bits == 0 {
                        return None;
                    }
                    let col = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    Some(row[col])
                })
            });
        self.pointer
            .update_with_buttons(self.now, held.chain(self.chord), |buttons| {
                self.playback.buttons(buttons)
            })
    }

    pub fn tick(&mut self, now: u32) -> bool {
        self.tick_with_macro_ready(now, |_| true)
    }

    /// The readiness callback receives whether unpublished keyboard edits are waiting.
    pub fn tick_with_macro_ready(&mut self, now: u32, ready: impl FnOnce(bool) -> bool) -> bool {
        self.now = now;
        let mut changed = false;
        if self.shift.pending()
            && let Some((position, code)) = self.shift.tick(now, self.playback.active())
        {
            self.held[position / COLUMNS][position % COLUMNS] = code;
            self.track_modifiers(code);
            self.idle.press(position);
            changed = true;
        }
        if self.playback.pending() && ready(self.playback.keyboard.dirty()) {
            let playing = self.playback.active();
            changed |= self.playback.tick(
                now,
                self.allowed_flags,
                self.requested_flags,
                &mut self.shift,
                self.oneshot.modifiers() != 0,
            );
            if playing && !self.playback.active() {
                self.map.temporary.clear();
                self.oneshot.macro_end();
            }
        }
        changed
            || self.injected_modifiers != 0
            || self.chords.pending()
            || self.gestures.pending()
            || self.oneshot.pending(now, self.playback.active())
            || (self.restore_layers && !self.playback.active())
    }

    pub fn configure_keymap(&mut self, custom: &[u16; KEYS]) {
        let mut transparency = Transparency::default();
        for (index, &code) in custom.iter().enumerate() {
            transparency.set(index, code);
        }
        self.install_keymap(custom, transparency);
    }

    pub fn install_keymap(&mut self, custom: &[u16; KEYS], transparency: Transparency) {
        // Stock refreshes the source layer for each position only on a layer change.
        if self.map.active > 1 && self.map.frozen.is_none() {
            self.map.frozen = Some(self.map.transparency);
        }
        self.map.transparency = transparency;
        self.map.custom = Some(*custom);
        self.set_active_layers(self.active_layers());
    }

    pub fn set_active_layers(&mut self, mask: u32) {
        for layer in 0..LAYERS as u8 {
            if layer < LAYERS as u8 && mask & (1 << layer) != 0 {
                self.map.activate(layer, &mut |_| {});
            } else {
                self.map.deactivate(layer, &mut |_| {});
            }
        }
    }

    pub fn activate(&mut self, layer: u8, mut emit: impl FnMut(Output)) {
        self.map.activate(layer, &mut emit);
    }

    pub fn deactivate(&mut self, layer: u8, mut emit: impl FnMut(Output)) {
        self.map.deactivate(layer, &mut emit);
    }

    pub fn move_to(&mut self, layer: u8, mut emit: impl FnMut(Output)) {
        self.map.move_to(layer, &mut emit);
    }

    #[cfg(feature = "host-model")]
    pub fn replay_keymap(&self) -> [u16; POSITIONS] {
        core::array::from_fn(|position| self.map.lookup(position))
    }

    pub fn top_layer(&self) -> u8 {
        self.map.top()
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

    /// Service other work every eight held positions or releases.
    pub fn scan_rows(
        &mut self,
        rows: [u16; ROWS],
        mut service: impl FnMut(),
        mut emit: impl FnMut(Output),
    ) {
        if core::mem::take(&mut self.playback.activity) {
            self.idle.input(self.now, &mut emit);
        }
        match self.playback.control.take() {
            Some(Control::Led(code)) => {
                self.action(code, &mut emit);
            }
            Some(Control::Layer(action, pressed)) => {
                self.restore_layers |= self.map.inject_layer(action, pressed, &mut emit);
            }
            None => {}
        }
        if self.restore_layers && !self.playback.active() {
            self.restore_held_layers(&rows, &mut service, &mut emit);
        }
        let (effective, chord) = self
            .chords
            .update_mapped(rows, self.map.top(), self.now, |pos| self.map.lookup(pos));
        if self.chords.owned_release() {
            self.idle.input(self.now, &mut emit);
        }
        while let Some((prior, action)) = self.chords.take_deferred() {
            self.feed(prior, action, &mut service, &mut emit);
        }
        self.feed(effective, chord, &mut service, &mut emit);
    }

    fn tap(&mut self, code: u16, emit: &mut impl FnMut(Output)) {
        if reaches_idle(code) {
            self.idle.input(self.now, emit);
        }
        if self.action(code, emit) {
            self.map.release_shift(code, emit);
        }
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

    pub fn enable_lighting(&mut self, mut emit: impl FnMut(Output)) {
        self.idle.enable(&mut emit);
    }

    pub fn half_connected(&mut self, now: u32, mut emit: impl FnMut(Output)) {
        self.idle.reset(now, &mut emit);
        self.idle.enable(&mut emit);
    }

    pub fn tick_idle(&mut self, now: u32, both_wired: bool, mut emit: impl FnMut(Output)) {
        self.idle.tick(now, both_wired, &mut emit);
    }

    fn action(&mut self, code: u16, emit: &mut impl FnMut(Output)) -> bool {
        if let Some(action) = LayerAction::decode(code) {
            return self.map.press_layer(action, emit);
        }
        #[cfg(has_audio)]
        if self.audio.control(code) {
            return false;
        }
        if matches!(code, 0x5181 | 0x5182) {
            use hid_reports::SystemControl::*;
            emit(Output::System(if code == 0x5181 {
                PowerDown
            } else {
                Sleep
            }));
            emit(Output::System(Released));
            return false;
        }
        if led_control(code) {
            self.idle.reset(self.now, emit);
        }
        if code == Action::NextEffect.code() {
            self.pending_effect = Some(Direction::Next);
        } else if code == Action::PreviousEffect.code() {
            self.pending_effect = Some(Direction::Previous);
        } else if code == Action::ToggleLeds.code() {
            self.idle.toggle(emit);
        } else if crate::geometry::LIGHTING && led_control(code) {
            emit(Output::LightControl(code));
        } else if let Some(id) = crate::macros::macro_id(code) {
            self.trigger_macro(id);
        }
        false
    }

    pub fn replace_macros(&mut self, bytes: &[u8; 2048], emit: &mut impl FnMut(Output)) {
        self.map.cancel_layers(emit);
        if self.playback.active() {
            self.oneshot.macro_end();
            self.oneshot.finish(self.now, true, &mut self.map, emit);
        }
        self.playback.replace(bytes);
    }

    pub fn trigger_macro(&mut self, id: u8) {
        if !self.playback.active() {
            self.oneshot.macro_start();
            self.playback.start(id, self.now);
        }
    }

    #[cfg(feature = "loader-key")]
    pub fn take_loader_press(&mut self) -> Option<usize> {
        self.loader_press.take().map(usize::from)
    }

    #[cfg(feature = "pairing-key")]
    pub fn is_pairing_key(&self, position: usize) -> bool {
        self.bluetooth_tap(position).is_some()
    }

    #[cfg(feature = "pairing-key")]
    pub fn bluetooth_tap(&self, position: usize) -> Option<u8> {
        if position >= POSITIONS {
            return None;
        }
        hid_reports::names::bluetooth_action(self.entries.entry(self.map.lookup(position))[0])
    }

    #[cfg(feature = "pairing-key")]
    pub fn take_bluetooth(&mut self) -> Option<BluetoothRequest> {
        self.pairing_request.take()
    }

    fn track_modifiers(&mut self, code: u16) {
        // Releases never restore the previous press's flags.
        if (1..=0x1fff).contains(&code) {
            if self.last_usage == 0 {
                self.allowed_flags = 0;
            }
            self.allowed_flags |= (code >> 8) as u8;
            if !(0xe0..=0xe7).contains(&(code as u8)) {
                self.last_usage = code as u8;
            }
        }
    }

    fn hold(&mut self, position: usize, code: u16, emit: &mut impl FnMut(Output)) {
        #[cfg(feature = "pairing-key")]
        if let Some(action) = hid_reports::names::bluetooth_action(code) {
            self.pairing_request = Some(BluetoothRequest {
                action,
                position: Some(position as u8),
            });
        }
        #[cfg(feature = "loader-key")]
        if code == hid_reports::names::BOOTLOADER {
            self.loader_press = Some(position as u8);
        }
        let row = position / COLUMNS;
        let column = position % COLUMNS;
        #[cfg(has_audio)]
        let code = if self.audio.note(position, code) {
            0
        } else {
            code
        };
        self.held[row][column] = code;
        self.track_modifiers(code);
        if code != 0 && reaches_idle(code) {
            self.idle.press(position);
        }
        self.mouse_positions[row] &= !(1 << column);
        if code >> 8 == 0x50 {
            self.mouse_positions[row] |= 1 << column;
        }
        if matches!(code, 0xc001..=0xc010) {
            self.oneshot.press(code, self.now, &mut self.map, emit);
        } else if code > u8::MAX.into() && self.action(code, emit) {
            self.momentary[row] |= 1 << column;
        }
    }

    /// Passes a scan through the gestures, which let its edges through in order once each is
    /// decided.
    fn feed(
        &mut self,
        rows: [u16; ROWS],
        chord: Option<u16>,
        service: &mut dyn FnMut(),
        emit: &mut dyn FnMut(Output),
    ) {
        self.gestures.timing = self.entries.timing;
        let old = self.target;
        self.target = rows;
        if !self.gestures.pending() && old == self.previous {
            let plain = (0..ROWS).all(|row| {
                let mut pressed = rows[row] & !old[row];
                core::iter::from_fn(|| {
                    (pressed != 0).then(|| {
                        let col = pressed.trailing_zeros() as usize;
                        pressed &= pressed - 1;
                        row * COLUMNS + col
                    })
                })
                .all(|position| {
                    let entry = self.entries.entry(self.map.lookup(position));
                    let plain = !crate::gestures::gesture(&entry);
                    if plain {
                        self.gestures.typed(entry[0], self.now);
                    }
                    plain
                })
            });
            if plain {
                self.process(rows, chord, &mut *service, &mut *emit);
                return;
            }
        }
        let mut visible = self.previous;
        let mut ran = false;
        for row in 0..ROWS {
            let mut changes = rows[row] ^ old[row];
            while changes != 0 {
                let col = first_column(changes);
                let mask = 1 << col;
                changes &= !mask;
                let position = row * COLUMNS + col;
                let down = rows[row] & mask != 0;
                let code = if down {
                    self.map.lookup(position)
                } else {
                    self.held[row][col]
                };
                // A pending gesture must not extend a reported key into host repeat.
                if !down && visible[row] & mask != 0 && matches!(code, 4..=0xdd) {
                    visible[row] &= !mask;
                    continue;
                }
                let push = |g: &mut crate::gestures::Gestures, now| {
                    if down {
                        g.press(position as u8, now)
                    } else {
                        g.release(position as u8, now)
                    }
                };
                if !push(&mut self.gestures, self.now) {
                    ran |= self.drain(&mut visible, chord, service, emit);
                    push(&mut self.gestures, self.now);
                }
            }
        }
        ran |= self.drain(&mut visible, chord, service, emit);
        if !ran {
            self.process(visible, chord, &mut *service, &mut *emit);
        }
    }

    /// Handles every edge the gestures have settled. Returns whether there was any.
    fn drain(
        &mut self,
        visible: &mut [u16; ROWS],
        chord: Option<u16>,
        service: &mut dyn FnMut(),
        emit: &mut dyn FnMut(Output),
    ) -> bool {
        use crate::gestures::Out;
        let mut ran = false;
        loop {
            let (entries, map) = (&self.entries, &self.map);
            let Some(out) = self
                .gestures
                .next(self.now, |p| entries.entry(map.lookup(usize::from(p))))
            else {
                return ran;
            };
            ran = true;
            let (position, code, times) = match out {
                Out::Press { position, code } => (position, Some(code), 0),
                Out::Release { position } => (position, None, 0),
                Out::Tap {
                    position,
                    code,
                    twice,
                } => (position, Some(code), 1 + usize::from(twice)),
            };
            let position = usize::from(position);
            let (row, mask) = (position / COLUMNS, 1 << (position % COLUMNS));
            match code {
                None => {
                    visible[row] &= !mask;
                    self.process(*visible, chord, &mut *service, &mut *emit);
                }
                Some(code) => {
                    for tap in 0..times.max(1) {
                        if tap != 0 {
                            service();
                        }
                        visible[row] |= mask;
                        self.resolved =
                            Some(if times != 0 && code == hid_reports::names::OVERLAY {
                                emit(Output::Overlay {
                                    toggle: true,
                                    held: self.overlay_held,
                                });
                                0
                            } else {
                                code
                            });
                        self.process(*visible, chord, &mut *service, &mut *emit);
                        if times != 0 {
                            visible[row] &= !mask;
                            self.process(*visible, chord, &mut *service, &mut *emit);
                        }
                    }
                }
            }
            service();
        }
    }

    fn process(
        &mut self,
        rows: [u16; ROWS],
        chord: Option<u16>,
        mut service: impl FnMut(),
        mut emit: impl FnMut(Output),
    ) {
        let mut keys = [0; 29];
        let mut consumer = [0; 4];
        let mut media = consumer.iter_mut();
        let mut processed = 0;
        let mut requested = 0;
        let mut overlay_held = false;
        self.injected_modifiers = 0;
        for (row, &now) in rows.iter().enumerate() {
            let mut released = self.previous[row] & !now;
            while released != 0 {
                let col = first_column(released);
                #[cfg(has_audio)]
                self.audio.release(row * COLUMNS + col);
                self.shift.release(row * COLUMNS + col, self.now);
                if let Some(tap) = self.shift.take_tap() {
                    self.tap(tap, &mut emit);
                    self.oneshot.consume_tap(tap, &mut self.map, &mut emit);
                }
                if matches!(self.held[row][col], 0xc001..=0xc010) {
                    self.oneshot
                        .release(self.held[row][col], self.now, &mut self.map, &mut emit);
                } else if self.momentary[row] & (1 << col) != 0 {
                    self.momentary[row] &= !(1 << col);
                    self.map.release_shift(self.held[row][col], &mut emit);
                }
                self.mouse_positions[row] &= !(1 << col);
                released &= !(1 << col);
                processed += 1;
                if processed == 8 {
                    service();
                    processed = 0;
                }
            }
        }
        for (row, mut bits) in rows.into_iter().enumerate() {
            while bits != 0 {
                let column = first_column(bits);
                let mask = 1 << column;
                bits &= !mask;
                if self.previous[row] & mask == 0 {
                    let position = row * COLUMNS + column;
                    let mapped = self.resolved.take().unwrap_or_else(|| {
                        self.shift
                            .plain_key(self.map.lookup(position), self.keys[0])
                    });
                    self.shift.set_gesture_pending(self.gestures.pending());
                    let code = self.shift.transform(mapped, position, self.now);
                    if let Some(tap) = self.shift.take_tap() {
                        self.tap(tap, &mut emit);
                        self.oneshot.consume_tap(tap, &mut self.map, &mut emit);
                    }
                    if mapped == 0 && !self.gestures.pending() {
                        self.idle.press(position);
                    }
                    self.hold(position, code, &mut emit);
                }
                overlay_held |= self.held[row][column] == hid_reports::names::OVERLAY;
                if self.oneshot.armed() {
                    self.oneshot.ordinary(self.held[row][column]);
                }
                add_held(
                    self.held[row][column],
                    &mut keys,
                    &mut media,
                    &mut requested,
                );
                processed += 1;
                if processed == 8 {
                    service();
                    processed = 0;
                }
            }
        }
        if self.overlay_held != overlay_held {
            self.overlay_held = overlay_held;
            emit(Output::Overlay {
                toggle: false,
                held: overlay_held,
            });
        }
        if self.chord != chord {
            if let Some(old) = self.chord
                && self.chord_shift
            {
                self.map.release_shift(old, &mut emit);
            }
            #[cfg(feature = "pairing-key")]
            if let Some(action) = chord.and_then(hid_reports::names::bluetooth_action) {
                self.pairing_request.get_or_insert(BluetoothRequest {
                    action,
                    position: None,
                });
            }
            self.chord = chord;
            self.chord_shift = chord.is_some_and(|code| self.action(code, &mut emit));
        }
        if let Some(code) = chord {
            add_usage(code, &mut keys, &mut media);
        }
        if self.playback.published {
            keys[0] |= self.oneshot.macro_modifiers();
        }
        let macro_usage = if self.playback.keyboard.active() {
            self.playback
                .keyboard
                .apply(&mut keys, requested, &mut self.allowed_flags)
        } else {
            None
        };
        if self.playback.consumer()[0] != 0 {
            for (slot, code) in media.zip(self.playback.consumer()) {
                *slot = *code;
            }
        }
        if !self.playback.published {
            keys[0] |= self.oneshot.modifiers();
        }
        self.direct_modifiers = keys[0];
        self.requested_flags = requested;
        if requested != 0 {
            keys[0] |=
                hid_modifiers(requested & self.allowed_flags & !self.playback.keyboard.cancelled());
        }
        self.previous = rows;

        self.idle
            .scan(self.now, &rows, chord.is_some_and(reaches_idle), &mut emit);
        if self.idle.enabled()
            && let Some(direction) = self.pending_effect.take()
        {
            let shifted = keys[0] & 0x22 != 0;
            emit(Output::Effect(match (direction, shifted) {
                (Direction::Next, true) => Direction::Previous,
                (Direction::Previous, true) => Direction::Next,
                _ => direction,
            }));
        }

        keys[0] |= self.injected_modifiers;
        let usage = core::mem::take(&mut self.last_usage);
        if let Some(last @ 1..=0xdd) = macro_usage {
            let mut before = keys;
            before[1 + usize::from(last / 8)] &= !(1 << (last % 8));
            self.send_keys(before, 0, &mut emit);
            self.update_keys(keys, &mut emit);
        } else {
            self.send_keys(keys, usage, &mut emit);
        }
        if self.consumer != consumer {
            self.consumer = consumer;
            emit(self.consumer_report());
        }
        if self.oneshot.needs_finish() {
            self.oneshot
                .finish(self.now, self.playback.active(), &mut self.map, &mut emit);
        }
    }

    pub fn reconnect(&mut self, mut emit: impl FnMut(Output)) {
        self.gestures.reset();
        self.resolved = None;
        self.pointer.update(self.now, core::iter::empty());
        self.oneshot.reset(&mut self.map, &mut emit);
        self.map.cancel_layers(&mut emit);
        self.playback.cancel();
        #[cfg(has_audio)]
        self.audio.stop();
        self.shift.reset();
        self.injected_modifiers = 0;
        self.allowed_flags = 0;
        self.direct_modifiers = 0;
        self.requested_flags = 0;
        self.last_usage = 0;
        self.chords.reset();
        self.keys = [0; 29];
        self.consumer = [0; 4];
        emit(self.keyboard_report());
        emit(self.consumer_report());
    }

    fn send_keys(&mut self, keys: [u8; 29], usage: u8, emit: &mut impl FnMut(Output)) {
        if (4..=0xdd).contains(&usage) {
            let byte = 1 + usize::from(usage / 8);
            let bit = 1 << (usage % 8);
            if self.keys[byte] & keys[byte] & bit != 0 {
                self.keys[byte] &= !bit;
                emit(self.keyboard_report());
            }
        }
        if self.keys[0] != keys[0] {
            // Release old usages before changing modifiers, then add new usages.
            let mut retained = self.keys;
            for (old, new) in retained[1..].iter_mut().zip(&keys[1..]) {
                *old &= new;
            }
            self.update_keys(retained, emit);
            retained[0] = keys[0];
            self.update_keys(retained, emit);
        }
        self.update_keys(keys, emit);
    }

    fn update_keys(&mut self, keys: [u8; 29], emit: &mut impl FnMut(Output)) {
        if keys != self.keys {
            self.keys = keys;
            emit(self.keyboard_report());
        }
    }

    fn keyboard_report(&self) -> Output {
        let mut bytes = [0; KEYBOARD_REPORT_BYTES];
        bytes[0] = KEYBOARD_REPORT_ID;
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
fn first_row(bits: u16) -> [u16; crate::geometry::ROWS] {
    let mut rows = [0; crate::geometry::ROWS];
    rows[0] = bits;
    rows
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    fn scan(keyboard: &mut Keyboard, bits: u16) {
        keyboard.scan_rows(crate::keyboard::first_row(bits), || {}, |_| {});
    }

    fn entry_keyboard(actions: [u16; 5]) -> Keyboard {
        let mut keyboard = Keyboard::default();
        let mut map = [u16::MAX; KEYS];
        map[..3].copy_from_slice(&[53980, 5, 0xd367]);
        map[POSITIONS + 1] = 6;
        keyboard.configure_keymap(&map);
        let mut multi_actions = [u16::MAX; 774];
        multi_actions[..5].copy_from_slice(&actions);
        keyboard.entries.set_map(&multi_actions);
        keyboard
    }

    /// Scans at a time and returns the keyboard reports sent, as modifier and second key byte.
    fn reports(k: &mut Keyboard, time: u32, bits: u16) -> std::vec::Vec<[u8; 2]> {
        let mut sent = std::vec::Vec::new();
        k.tick(time);
        k.scan_rows(
            crate::keyboard::first_row(bits),
            || {},
            |out| {
                if let Output::Keyboard(_) = out {
                    sent.push(());
                }
            },
        );
        let count = sent.len();
        let mut out = std::vec![[0xff; 2]; count.saturating_sub(1)];
        if count != 0 {
            out.push([k.keys[0], k.keys[1]]);
        }
        out
    }

    fn press(k: &mut Keyboard, time: u32, position: Option<usize>) {
        let mut rows = [0; ROWS];
        if let Some(position) = position {
            rows[position / COLUMNS] = 1 << (position % COLUMNS);
        }
        k.tick(time);
        k.scan_rows(rows, || {}, |_| {});
    }

    #[cfg(feature = "loader-key")]
    #[test]
    fn flash_is_reported_once_at_each_mapped_switch() {
        let mut k = Keyboard::default();
        k.configure_keymap(&[hid_reports::names::BOOTLOADER; KEYS]);
        for key in keyboards::BOARD.keys {
            let pos = keyboards::BOARD.index(key);
            let now = pos as u32 * 10;
            press(&mut k, now, Some(pos));
            assert_eq!(k.take_loader_press(), Some(pos));
            assert_eq!(k.keys, [0; 29]);
            press(&mut k, now + 1, Some(pos));
            press(&mut k, now + 2, None);
            assert_eq!(k.take_loader_press(), None);
        }
    }

    #[cfg(feature = "loader-key")]
    #[test]
    fn loader_gestures_report_the_physical_position_once() {
        use hid_reports::names::BOOTLOADER;
        for (actions, time, down) in [
            ([4, BOOTLOADER, 1, 1, 1], 500, true),
            ([BOOTLOADER, 0xe0, 1, 1, 1], 20, false),
        ] {
            let mut k = entry_keyboard(actions);
            press(&mut k, 0, Some(0));
            press(&mut k, time, down.then_some(0));
            assert_eq!(k.take_loader_press(), Some(0), "{actions:?}");
            assert_eq!(k.keys, [0; 29]);
            press(&mut k, time + 10, None);
            assert_eq!(k.take_loader_press(), None);
        }
    }

    #[test]
    fn media_aliases_press_once_and_release_the_same_consumer_usage() {
        for (code, usage) in [
            (0x48e9, 0xe9),
            (23785, 0xe9),
            (0x48ea, 0xea),
            (23786, 0xea),
            (19682, 0xe2),
            (22733, 0xcd),
            (22709, 0xb5),
            (22710, 0xb6),
            (22711, 0xb7),
            (22712, 0xb8),
            (22713, 0xb9),
            (0x4a24, 0x224),
            (23663, 0x6f),
            (23664, 0x70),
            (18552, 0x78),
            (18834, 0x192),
        ] {
            let mut k = Keyboard::default();
            k.configure_keymap(&[code; KEYS]);
            let mut sent = std::vec::Vec::new();
            for down in [1, 1, 0] {
                let mut rows = [0; ROWS];
                rows[0] = down;
                k.scan_rows(
                    rows,
                    || {},
                    |out| {
                        if let Output::Consumer(data) = out {
                            assert_eq!(data[0], 3);
                            sent.push(u16::from_le_bytes([data[1], data[2]]));
                        }
                    },
                );
            }
            assert_eq!(sent, [usage, 0], "{code}");
            assert_eq!(k.keys, [0; 29]);
        }
    }

    #[test]
    fn light_and_system_controls_only_act_on_press() {
        use hid_reports::{SystemControl, names::*};
        for (key, expected) in [
            (0x5181, SystemControl::PowerDown),
            (0x5182, SystemControl::Sleep),
        ] {
            let mut k = Keyboard::default();
            let mut map = [0; KEYS];
            map[..2].copy_from_slice(&[key, LED_DIM]);
            k.configure_keymap(&map);
            let mut sent = std::vec::Vec::new();
            for bits in [1, 1, 0, 2, 2, 0] {
                let mut rows = [0; ROWS];
                rows[0] = bits;
                k.scan_rows(rows, || {}, |out| sent.push(out));
            }
            assert_eq!(
                sent[..2],
                [
                    Output::System(expected),
                    Output::System(SystemControl::Released)
                ]
            );
            if crate::geometry::LIGHTING {
                assert_eq!(sent[2..], [Output::LightControl(LED_DIM)]);
            } else {
                assert_eq!(sent.len(), 2);
            }
        }
    }

    #[test]
    fn the_factory_multi_actions_send_a_tap_or_hold_and_release() {
        for (index, &[tap, hold, a, b, c]) in keyboards::BOARD.multi_actions.iter().enumerate() {
            if [a, b, c] != [1; 3] {
                continue;
            }
            let action = hid_reports::names::MULTI_ACTION + index as u16;
            let pos = (0..KEYS)
                .find(|&i| keyboards::BOARD.factory_code(i) == action)
                .unwrap();
            for (duration, usage) in [(20, tap), (400, hold)] {
                let mut k = Keyboard::default();
                let mut rows = [0; ROWS];
                let key = pos % POSITIONS;
                k.move_to((pos / POSITIONS) as u8, |_| {});
                rows[key / COLUMNS] = 1 << (key % COLUMNS);
                let mut sent = std::vec::Vec::new();
                for (time, keys) in [(0, rows), (duration, rows), (duration + 1, [0; ROWS])] {
                    k.tick(time);
                    k.scan_rows(
                        keys,
                        || {},
                        |out| {
                            if let Output::Keyboard(report) = out {
                                sent.push(report[1..].to_vec());
                            }
                        },
                    );
                }
                if hid_reports::names::bluetooth_action(usage).is_some() {
                    assert!(sent.is_empty());
                    #[cfg(feature = "pairing-key")]
                    assert_eq!(
                        k.take_bluetooth().unwrap().action,
                        hid_reports::names::bluetooth_action(usage).unwrap()
                    );
                    continue;
                }
                let mut down = [0; 29];
                press_usage(usage as u8, &mut down);
                assert_eq!(sent, [down, [0; 29]]);
            }
        }
    }

    #[test]
    fn the_factory_layer_of_this_board_types_its_keys() {
        let mut plain = 0;
        for position in 0..POSITIONS {
            let code = keyboards::BOARD.factory_code(position);
            let mut k = Keyboard::default();
            if (4..0xe0).contains(&code) {
                press(&mut k, 0, Some(position));
                let usage = code as usize;
                assert_ne!(k.keys[1 + usage / 8] & (1 << (usage % 8)), 0, "{position}");
                press(&mut k, 10, None);
                assert_eq!(k.keys, [0; 29]);
                plain += 1;
            } else if (0xc011..0xc811).contains(&code) {
                let modifier = (code - 0xc011) >> 8;
                press(&mut k, 0, Some(position));
                assert_eq!(k.keys, [0; 29], "undecided at {position}");
                press(&mut k, 300, Some(position));
                assert_eq!(k.keys[0], 1 << modifier, "{position}");
                press(&mut k, 310, None);
                assert_eq!(k.keys, [0; 29]);
            }
        }
        assert!(plain >= keyboards::BOARD.keys.len() / 2);
    }

    #[test]
    fn an_earlier_letter_releases_during_a_pending_hold() {
        let mut k = entry_keyboard([4, 0xe1, 1, 1, 1]);
        k.entries.timing.hold_ms = 200;
        k.entries.timing.typing_protection_ms = 100;
        assert_eq!(reports(&mut k, 0, 2), [[0, 1 << 5]]);
        assert!(reports(&mut k, 110, 3).is_empty());
        assert_eq!(reports(&mut k, 120, 1), [[0, 0]]);
        assert!(reports(&mut k, 309, 1).is_empty());
        assert_eq!(reports(&mut k, 310, 1), [[2, 0]]);
        assert_eq!(reports(&mut k, 320, 0), [[0, 0]]);
    }

    #[test]
    fn releasing_a_queued_letter_preserves_its_press_and_release() {
        let mut k = entry_keyboard([4, 0xe1, 1, 1, 1]);
        assert!(reports(&mut k, 0, 1).is_empty());
        assert!(reports(&mut k, 10, 3).is_empty());
        assert!(reports(&mut k, 20, 1).is_empty());
        assert_eq!(reports(&mut k, 30, 0).len(), 4);
        assert_eq!(k.keys, [0; 29]);
    }

    #[test]
    fn auto_shift_preserves_assigned_holds_and_shortcuts() {
        let mut k = entry_keyboard([4, 0xe4, 1, 1, 1]);
        k.entries.timing.hold_ms = 200;
        k.shift.configure(
            crate::shift::AutoShift {
                enabled: true,
                hold_ms: 100,
            },
            Default::default(),
        );
        assert!(reports(&mut k, 0, 1).is_empty());
        assert!(reports(&mut k, 110, 1).is_empty());
        assert_eq!(reports(&mut k, 200, 1), [[16, 0]]);
        assert_eq!(reports(&mut k, 210, 3), [[16, 1 << 5]]);
        assert!(reports(&mut k, 320, 3).is_empty());
        reports(&mut k, 330, 0);
        assert_eq!(k.keys, [0; 29]);
        assert_eq!(k.shift.auto_state()[3], 0);
    }

    #[test]
    fn overlay_taps_toggle_and_holds_follow_the_resolved_action() {
        use hid_reports::names::OVERLAY;
        fn outputs(k: &mut Keyboard, time: u32, bits: u16) -> std::vec::Vec<Output> {
            let mut events = std::vec::Vec::new();
            k.tick(time);
            k.scan_rows(first_row(bits), || {}, |event| events.push(event));
            events
        }
        let tap = Output::Overlay {
            toggle: true,
            held: false,
        };
        let down = Output::Overlay {
            toggle: false,
            held: true,
        };
        let up = Output::Overlay {
            toggle: false,
            held: false,
        };
        let mut k = Keyboard::default();
        let mut map = [0; KEYS];
        map[..3].copy_from_slice(&[OVERLAY, OVERLAY, 4]);
        k.configure_keymap(&map);
        reports(&mut k, 0, 4);
        reports(&mut k, 20, 0);
        assert!(outputs(&mut k, 30, 1).is_empty());
        assert_eq!(outputs(&mut k, 60, 0), [tap]);
        assert!(outputs(&mut k, 500, 1).is_empty());
        assert_eq!(outputs(&mut k, 700, 1), [down]);
        assert!(outputs(&mut k, 800, 3).is_empty());
        assert!(outputs(&mut k, 1050, 3).is_empty());
        assert!(outputs(&mut k, 1100, 2).is_empty());
        assert_eq!(outputs(&mut k, 1200, 0), [up]);

        let mut k = entry_keyboard([4, OVERLAY, 1, 1, 1]);
        assert!(outputs(&mut k, 0, 1).is_empty());
        assert!(
            matches!(&outputs(&mut k, 20, 0)[..], [Output::Keyboard(a), Output::Keyboard(b)] if a[2] == 1 << 4 && b[2] == 0)
        );
        assert!(outputs(&mut k, 500, 1).is_empty());
        assert_eq!(outputs(&mut k, 700, 1), [down]);
        assert_eq!(outputs(&mut k, 725, 0), [up]);

        let mut k = entry_keyboard([OVERLAY, 0xe1, 1, 1, 1]);
        assert!(outputs(&mut k, 0, 1).is_empty());
        assert_eq!(outputs(&mut k, 20, 0), [tap]);
        assert!(outputs(&mut k, 500, 1).is_empty());
        assert_eq!(reports(&mut k, 700, 1), [[2, 0]]);
    }

    #[test]
    fn taps_and_holds_reach_keyboard_reports() {
        let mut k = entry_keyboard([4, 0xe1, 1, 1, 1]);
        assert!(reports(&mut k, 0, 1).is_empty(), "undecided");
        // The tap is a press and a release in one scan.
        assert_eq!(reports(&mut k, 20, 0).len(), 2);
        assert_eq!(k.keys, [0; 29]);

        assert!(reports(&mut k, 136, 1).is_empty());
        assert!(reports(&mut k, 335, 1).is_empty());
        assert_eq!(reports(&mut k, 336, 1), [[2, 0]]);
        assert_eq!(reports(&mut k, 340, 3), [[2, 1 << 5]]);
        assert_eq!(reports(&mut k, 350, 2), [[0, 1 << 5]]);
        reports(&mut k, 360, 0);
        assert_eq!(k.keys, [0; 29]);
    }

    #[test]
    fn a_key_waiting_behind_a_layer_hold_is_read_from_that_layer() {
        let mut k = entry_keyboard([4, SHIFT + 1, 1, 1, 1]);
        reports(&mut k, 0, 1);
        assert!(reports(&mut k, 100, 3).is_empty());
        assert_eq!(k.active_layers(), 1);
        assert_eq!(reports(&mut k, 236, 3), [[0, 1 << 6]]);
        assert_eq!(k.active_layers(), 3);
        reports(&mut k, 240, 2);
        assert_eq!((k.active_layers(), k.keys[1]), (1, 1 << 6));
        reports(&mut k, 250, 0);
        assert_eq!(reports(&mut k, 400, 2), [[0, 1 << 5]]);
    }

    #[test]
    fn multi_action_timing_selects_layer_and_reconnect_cancels_pending_taps() {
        let mut k = entry_keyboard([TOGGLE + 1, 5, 6, 7, 8]);
        scan(&mut k, 1);
        scan(&mut k, 0);
        k.tick(250);
        scan(&mut k, 0);
        assert_eq!(k.active_layers(), 1);
        k.tick(251);
        scan(&mut k, 0);
        assert_eq!(k.active_layers(), 3);
        scan(&mut k, 1);
        scan(&mut k, 0);
        k.reconnect(|_| {});
        k.tick(400);
        scan(&mut k, 0);
        assert_eq!(k.active_layers(), 3);
    }

    #[test]
    fn a_key_typed_inside_the_press_makes_the_hold_at_once() {
        for (hold, expected) in [(0xe5, [32, 1 << 5]), (SHIFT + 1, [0, 1 << 6])] {
            let mut k = entry_keyboard([4, hold, 1, 1, 1]);
            reports(&mut k, 0, 1);
            assert!(reports(&mut k, 80, 3).is_empty());
            // Hold, the typed key going down and its release, all in order in one scan.
            let sent = reports(&mut k, 120, 1);
            assert_eq!(sent.last(), Some(&[expected[0], 0]));
            assert!(sent.len() >= 2);
            reports(&mut k, 130, 0);
            assert_eq!(k.keys, [0; 29]);
            assert_eq!(k.active_layers(), 1);
        }
    }

    #[test]
    fn a_late_tap_is_typed_with_the_modifiers_held_when_it_was_pressed() {
        let mut k = entry_keyboard([4, 0xe0, 1, 1, 1]);
        let mut map = [u16::MAX; KEYS];
        map[..2].copy_from_slice(&[53980, 0xe1]);
        k.configure_keymap(&map);
        assert_eq!(reports(&mut k, 0, 2), [[2, 0]]);
        assert!(reports(&mut k, 10, 3).is_empty());
        assert!(reports(&mut k, 20, 1).is_empty(), "shift waits its turn");
        k.tick(30);
        let mut sent = std::vec::Vec::new();
        k.scan_rows(
            [0; ROWS],
            || {},
            |out| {
                if let Output::Keyboard(report) = out {
                    sent.push([report[1], report[2]]);
                }
            },
        );
        assert_eq!(sent, [[2, 1 << 4], [2, 0], [0, 0]]);
    }

    #[test]
    fn a_one_shot_modifier_works_as_a_tap_action() {
        let mut k = entry_keyboard([0xc001, 0xe1, 1, 1, 1]);
        reports(&mut k, 0, 1);
        reports(&mut k, 20, 0);
        assert_eq!(reports(&mut k, 400, 2).last(), Some(&[1, 1 << 5]));
        reports(&mut k, 410, 0);
        assert_eq!(k.keys, [0; 29]);
    }

    #[test]
    fn a_rollover_is_a_tap_followed_by_the_next_key() {
        let mut k = entry_keyboard([4, 0xe1, 1, 1, 1]);
        reports(&mut k, 0, 1);
        reports(&mut k, 80, 3);
        assert!(
            reports(&mut k, 100, 2).is_empty(),
            "the next key may still come up"
        );
        let sent = reports(&mut k, 106, 2);
        assert_eq!(sent.last(), Some(&[0, 1 << 5]));
        assert_eq!(sent.len(), 3, "tap down, tap up, next key down");
    }

    #[test]
    fn layers_start_from_the_factory_and_follow_activation_order() {
        use crate::hid::Key;
        let mut k = Keyboard::default();
        assert_eq!(k.active_layers(), 1);
        k.set_active_layers(1 << 1);
        assert_eq!(k.map.lookup(1), default_code(POSITIONS + 1));
        let mut map = [Action::Trans.code(); KEYS];
        map[0] = Action::Key(Key::A).code();
        map[1] = Action::Key(Key::B).code();
        map[POSITIONS] = Action::Key(Key::C).code();
        map[POSITIONS + 1] = Action::None.code();
        map[9 * POSITIONS] = Action::Key(Key::D).code();
        k.set_active_layers(1);
        k.configure_keymap(&map);
        assert_eq!(k.map.lookup(0), map[0]);
        k.set_active_layers(u32::MAX);
        assert_eq!(k.active_layers(), 0x3ff);
        assert_eq!(k.map.lookup(0), map[9 * POSITIONS]);
        assert_eq!(k.map.lookup(1), Action::None.code());
        k.move_to(5, |_| {});
        assert_eq!(k.map.lookup(0), map[0], "falls back to the first layer");
    }

    #[test]
    fn named_layer_actions_match_stock_codes_and_release_behaviour() {
        use Action::{MomentaryLayer, MoveToLayer, ToggleLayer};
        use Layer::{Numpad, Qwerty};

        let codes = [
            MomentaryLayer(Numpad),
            ToggleLayer(Numpad),
            MoveToLayer(Qwerty),
        ]
        .map(Action::code);
        assert_eq!(codes, [0x442b, 0x4401, 0x4454]);
        let mut map = [Action::Trans.code(); KEYS];
        map[..3].copy_from_slice(&codes);
        let mut k = Keyboard::default();
        k.configure_keymap(&map);
        for (keys, layers) in [(1, 3), (0, 1), (2, 3), (0, 3), (4, 1), (0, 1)] {
            scan(&mut k, keys);
            assert_eq!(k.active_layers(), layers);
        }
    }

    #[test]
    fn toggle_and_move_are_edges_and_transparent_differs_from_empty() {
        let mut k = Keyboard::default();
        let mut map = [0xffff; KEYS];
        map[..4].copy_from_slice(&[TOGGLE + 1, 4, 5, MOVE + 2]);
        map[POSITIONS + 1] = 0;
        map[2 * POSITIONS + 3] = MOVE;
        k.configure_keymap(&map);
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
        let mut map = [0xffff; KEYS];
        map[..4].copy_from_slice(&[SHIFT + 1, SHIFT + 1, 4, 5]);
        map[POSITIONS + 2] = 6;
        map[POSITIONS + 3] = 7;
        k.configure_keymap(&map);
        scan(&mut k, 3);
        scan(&mut k, 6);
        assert_eq!(k.active_layers(), 3);
        assert_eq!(k.keys[1], 1 << 6);
        map[2] = 7;
        k.configure_keymap(&map);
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
        let mut map = [0; KEYS];
        map[..4].copy_from_slice(&[0x0904, 0x1605, 0x4a23, 0xe4]);
        k.configure_keymap(&map);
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
    fn unavailable_shift_is_ignored() {
        let mut k = Keyboard::default();
        let mut map = [0; KEYS];
        map[0] = SHIFT + 11;
        k.configure_keymap(&map);
        scan(&mut k, 1);
        assert_eq!(k.active_layers(), 1);
        scan(&mut k, 0);
        assert_eq!(k.active_layers(), 1);
    }
}
