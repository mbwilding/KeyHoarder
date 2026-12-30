//! Edits. Each one updates the local copy and writes to the keyboard, where it applies at once.
//! Nothing reaches flash until [`State::save`].

use super::{ChordDraft, Dialog, Page, State, Tone};
use crate::model::{
    chords::{self, Chord},
    keycode,
    macros::{self, Macro, Step},
    multi_actions::{self, MultiAction},
    text,
};
use config_protocol::{MAX_CHUNK, Request, Response, SaveState, Table};

fn bytes(words: &[u16]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

impl ChordDraft {
    fn new(code: u16) -> Self {
        let (base, mods) = match keycode::decode(code) {
            keycode::Action::Key { usage, mods } => (u16::from(usage), mods),
            _ => (code, 0),
        };
        Self {
            base,
            mods,
            listening: false,
        }
    }

    pub fn code(self) -> u16 {
        if self.base == 0 {
            0
        } else {
            self.base | self.mods
        }
    }

    pub fn can_apply(self) -> bool {
        !self.listening && (self.base != 0 || self.mods == 0)
    }
}

impl State {
    /// Replaces a whole table on the keyboard and in the raw copy.
    pub(super) fn write_table(&mut self, table: Table, data: Vec<u8>) {
        for (i, chunk) in data.chunks(MAX_CHUNK).enumerate() {
            self.write(&Request::WriteTable {
                table,
                offset: (i * MAX_CHUNK) as u16,
                data: chunk,
            });
        }
        if let Some(kb) = &mut self.kb {
            kb.tables[table as usize] = data;
        }
    }

    /// Writes keymap positions `from..to` from the local copy.
    pub(crate) fn write_keys(&mut self, from: usize, to: usize) {
        let Some(kb) = &mut self.kb else { return };
        let Some(words) = kb.keys.get(from..to) else {
            return;
        };
        let data = bytes(words);
        kb.tables[Table::Keys as usize][from * 2..to * 2].copy_from_slice(&data);
        for (i, chunk) in data.chunks(MAX_CHUNK).enumerate() {
            self.write(&Request::WriteTable {
                table: Table::Keys,
                offset: (from * 2 + i * MAX_CHUNK) as u16,
                data: chunk,
            });
        }
    }

    /// Writes part of a table from `at` and mirrors it in the raw copy.
    pub(super) fn write_bytes(&mut self, table: Table, at: usize, data: &[u8]) {
        let Some(kb) = &mut self.kb else { return };
        let map = &mut kb.tables[table as usize];
        let Some(slot) = map.get_mut(at..at + data.len()) else {
            return;
        };
        let mut differences = slot
            .iter()
            .zip(data)
            .enumerate()
            .filter_map(|(i, (a, b))| (a != b).then_some(i));
        let Some(first) = differences.next() else {
            return;
        };
        let last = differences.next_back().unwrap_or(first);
        let unit = table.unit();
        let start = (at + first) / unit * unit;
        let end = (at + last + 1).next_multiple_of(unit);
        slot.copy_from_slice(data);
        let bytes = map[start..end].to_vec();
        for (i, chunk) in bytes.chunks(MAX_CHUNK).enumerate() {
            self.write(&Request::WriteTable {
                table,
                offset: (start + i * MAX_CHUNK) as u16,
                data: chunk,
            });
        }
    }

    /// Whether clicks on the Layout Editor's keyboard paint LEDs.
    pub fn coloring(&self) -> bool {
        self.ui.picker == crate::ui::components::picker::PickerTab::Colors
    }

    pub fn open_colors(&mut self) {
        self.ui.picker = crate::ui::components::picker::PickerTab::Colors;
        self.ui.chord_result = None;
        self.choose_color(self.ui.color);
    }

    /// A click on an underglow LED: paints it, or opens the colors on the color it has.
    pub fn press_led(&mut self, led: u16) {
        if self.coloring() {
            return self.paint_led(led);
        }
        let entry = self
            .kb
            .as_ref()
            .and_then(|kb| kb.led_entry(self.ui.layer, led));
        self.ui.color = entry.unwrap_or(self.ui.color);
        self.open_colors();
    }

    pub fn swap_keys(&mut self, source: u8, a: usize, b: usize) {
        let target = self.ui.layer;
        let Some(kb) = &self.kb else { return };
        if (source == target && a == b)
            || source.max(target) >= kb.layers()
            || a.max(b) >= kb.positions()
        {
            return;
        }
        let codes = (kb.key(source, a), kb.key(target, b));
        let colour = |layer, index| {
            let led = kb.key_led(index)?;
            let offset = usize::from(layer) * kb.leds() + usize::from(led);
            Some((offset, kb.led_entry(layer, led)?))
        };
        let entries = colour(source, a).zip(colour(target, b));
        self.set_key(source, a, codes.1);
        self.set_key(target, b, codes.0);
        if let Some(((x, ex), (y, ey))) = entries
            && ex != ey
        {
            self.write_bytes(Table::Colors, x, &[ey]);
            self.write_bytes(Table::Colors, y, &[ex]);
        }
        self.ui.selected = None;
    }

    pub fn paint_led(&mut self, led: u16) {
        self.paint(|i| i == usize::from(led));
    }

    /// Gives LEDs `first..first + count` of the shown layer the selected palette entry.
    fn paint(&mut self, leds: impl Fn(usize) -> bool) {
        let Some(kb) = &self.kb else { return };
        let (count, from) = (kb.leds(), usize::from(self.ui.layer) * kb.leds());
        let Some(map) = kb.tables[Table::Colors as usize].get(from..from + count) else {
            return;
        };
        let mut map = map.to_vec();
        for (led, entry) in map.iter_mut().enumerate() {
            if leds(led) {
                *entry = self.ui.color;
            }
        }
        self.write_bytes(Table::Colors, from, &map);
    }

    pub fn paint_key(&mut self, index: usize) {
        let led = self.kb.as_ref().and_then(|kb| kb.key_led(index));
        if let Some(led) = led {
            self.paint(|l| l == usize::from(led));
        }
    }

    pub fn paint_keys(&mut self) {
        let Some(layout) = self.kb.as_ref().and_then(|kb| kb.layout) else {
            return;
        };
        self.paint(|l| {
            layout
                .keys
                .iter()
                .any(|k| k.led.map(usize::from) == Some(l))
        });
    }

    pub fn paint_strip(&mut self, strip: usize) {
        let Some(strip) = self.kb.as_ref().and_then(|kb| kb.layout?.strips.get(strip)) else {
            return;
        };
        let (first, count) = (usize::from(strip.first), usize::from(strip.count));
        self.paint(|l| (first..first + count).contains(&l));
    }

    pub fn set_key(&mut self, layer: u8, index: usize, code: u16) {
        let Some(kb) = &mut self.kb else { return };
        let at = usize::from(layer) * kb.positions() + index;
        let Some(slot) = kb.keys.get_mut(at) else {
            return;
        };
        if *slot == code {
            return;
        }
        *slot = code;
        self.write_keys(at, at + 1);
    }

    fn layer_range(&self, layer: u8) -> Option<(usize, usize)> {
        let kb = self.kb.as_ref()?;
        let from = usize::from(layer) * kb.positions();
        (layer < kb.layers()).then_some((from, from + kb.positions()))
    }

    fn edit_layer(&self) -> u8 {
        match self.ui.dialog {
            Some(Dialog::CopyLayer(layer) | Dialog::ClearLayer(layer)) => layer,
            _ => self.ui.layer,
        }
    }

    pub fn clear_layer(&mut self, fill: u16) {
        let Some((from, to)) = self.layer_range(self.edit_layer()) else {
            return;
        };
        if let Some(kb) = &mut self.kb {
            kb.keys[from..to].fill(fill);
        }
        self.write_keys(from, to);
        self.ui.dialog = None;
    }

    /// The factory layer the keyboard's manifest holds for the layer being edited.
    pub fn factory_layer(&self) -> Option<&'static keyboards::Layer> {
        let layout = self.kb.as_ref()?.layout?;
        layout.layers.get(usize::from(self.edit_layer()))
    }

    pub fn restore_factory_layer(&mut self) {
        let (Some((from, to)), Some(factory)) =
            (self.layer_range(self.edit_layer()), self.factory_layer())
        else {
            return;
        };
        let Some(kb) = self.ready() else { return };
        let Some(board) = kb.layout else { return };
        fn slot<T: PartialEq + Clone>(entries: &mut Vec<T>, entry: &T) -> u16 {
            entries
                .iter()
                .position(|item| item == entry)
                .unwrap_or_else(|| {
                    entries.push(entry.clone());
                    entries.len() - 1
                }) as u16
        }

        let mut keys = factory.keys.to_vec();
        let mut actions = kb.multi_actions.clone();
        let mut programs = kb.macros.clone();
        let defaults = macros::parse(board.macros);
        for key in &mut keys {
            match keycode::decode(*key) {
                keycode::Action::MultiAction(index) => {
                    if let Some(entry) = board.multi_actions.get(usize::from(index)) {
                        *key = keycode::MULTI_ACTION + slot(&mut actions, entry);
                    }
                }
                keycode::Action::Macro(index) => {
                    if let Some(program) = defaults.get(usize::from(index)) {
                        *key = keycode::MACRO + slot(&mut programs, program);
                    }
                }
                _ => {}
            }
        }
        if actions.len() > kb.multi_action_capacity() {
            return self.notify(Tone::Bad, tr!("edit.all_multi_action_keys_are_in_use"));
        }
        if programs.len() > usize::from(keycode::MACROS) {
            return self.notify(Tone::Bad, tr!("edit.all_128_macros_are_in_use"));
        }
        let update_actions = actions != kb.multi_actions;
        if programs != kb.macros && !self.edit_macros(|current| *current = programs) {
            return;
        }
        if update_actions && !self.edit_multi_actions(|current| *current = actions) {
            return;
        }
        if let Some(kb) = &mut self.kb
            && keys.len() == to - from
        {
            kb.keys[from..to].copy_from_slice(&keys);
        }
        self.write_keys(from, to);
        self.ui.dialog = None;
    }

    pub fn copy_layer(&mut self, source: u8) {
        let (Some((from, to)), Some((src, _))) = (
            self.layer_range(self.edit_layer()),
            self.layer_range(source),
        ) else {
            return;
        };
        if let Some(kb) = &mut self.kb {
            kb.keys.copy_within(src..src + (to - from), from);
        }
        self.write_keys(from, to);
        self.ui.dialog = None;
    }

    pub fn begin_rename(&mut self, layer: u8) {
        let Some(name) = self
            .ready()
            .and_then(|kb| kb.layer_names.get(usize::from(layer)))
        else {
            return;
        };
        let mut edit = rune::TextEdit::new(name.clone());
        edit.focused = true;
        edit.anchor = 0;
        edit.focus = name.len();
        self.stop_capture();
        self.ui.layer_name = edit;
        self.ui.renaming = Some(layer);
        self.ui.menu = true;
    }

    pub fn rename_layer(&mut self) {
        let Some(layer) = self.ui.renaming else {
            return;
        };
        let name = self.ui.layer_name.text.trim().to_owned();
        let Some(kb) = &mut self.kb else { return };
        let limit = usize::from(kb.device.layer_name_bytes);
        if name.len() > limit {
            return self.notify(
                Tone::Bad,
                tr!("edit.layer_names_fit_limit_bytes", limit = limit),
            );
        }
        let Some(slot) = kb.layer_names.get_mut(usize::from(layer)) else {
            return;
        };
        if *slot != name {
            *slot = name.clone();
            self.write(&Request::WriteLayerName { layer, name: &name });
        }
        self.ui.renaming = None;
    }

    pub fn open_dialog(&mut self, dialog: Dialog) {
        self.stop_capture();
        self.close_selector();
        self.ui.dialog = Some(dialog);
    }

    /// Changes only the editor, without sending a layer command.
    pub fn show_layer(&mut self, layer: u8) {
        self.ui.layer = layer;
        self.ui.selected = None;
    }

    pub fn select_layer(&mut self, layer: u8) {
        self.send(&Request::MoveToLayer { layer }, move |s, _| {
            if s.ui.layer != layer {
                s.show_layer(layer);
            }
        });
    }

    pub fn toggle_expanded(&mut self) {
        self.stop_capture();
        self.close_menus();
        self.ui.expanded = !self.ui.expanded;
    }

    /// Applies a picked key code to whatever the current page has selected.
    pub fn pick(&mut self, code: u16) {
        match self.page {
            Page::Layout if self.ui.macro_open => self.add_steps(vec![Step::Tap(code)]),
            Page::Layout if self.picking_result() => {
                self.ui.chord_result = Some(ChordDraft::new(code));
            }
            Page::Layout => self.set_slot(code),
            _ => {}
        }
    }

    /// The code the picker is editing, so it can show the current choice.
    pub fn picked(&self) -> Option<u16> {
        let kb = self.kb.as_ref()?;
        match self.page {
            Page::Layout if self.picking_result() => self.ui.chord_result.map(ChordDraft::code),
            Page::Layout => {
                let code = kb.key(self.ui.layer, self.ui.selected?);
                Some(if kb.features().multi {
                    kb.slots(code)[self.ui.slot.min(4)]
                } else {
                    code
                })
            }
            _ => None,
        }
    }

    pub fn apply_custom_code(&mut self) {
        let text = self.ui.custom_code.text.trim().to_owned();
        let parsed = match text.strip_prefix("0x") {
            Some(hex) => u16::from_str_radix(hex, 16),
            None => text.parse::<u16>(),
        };
        match parsed {
            Ok(code) => self.pick(code),
            Err(_) => self.notify(Tone::Bad, tr!("edit.enter_a_key_code_from_0_to")),
        }
    }

    // Macros.

    fn edit_macros(&mut self, change: impl FnOnce(&mut Vec<Macro>)) -> bool {
        let Some(kb) = &mut self.kb else { return false };
        let mut next = kb.macros.clone();
        change(&mut next);
        let Some(data) = macros::encode(&next, kb.macro_capacity()) else {
            self.notify(Tone::Bad, tr!("edit.the_macro_memory_is_full"));
            return false;
        };
        kb.macros = next;
        self.ui.macro_drag = None;
        self.write_table(Table::Macros, data);
        true
    }

    pub fn add_macro(&mut self) {
        let count = self.kb.as_ref().map_or(0, |kb| kb.macros.len());
        if count >= usize::from(keycode::MACROS) {
            return self.notify(Tone::Bad, tr!("edit.all_128_macros_are_in_use"));
        }
        if self.edit_macros(|m| m.push(Vec::new())) {
            self.select_macro(count);
        }
    }

    pub fn open_macros(&mut self) {
        self.go(Page::Layout);
        self.ui.picker = crate::ui::components::picker::PickerTab::Layers;
        self.ui.macro_open = true;
    }

    pub fn close_macros(&mut self) {
        if self.ui.macro_open {
            self.ui.picker = crate::ui::components::picker::PickerTab::Macros;
        }
        self.ui.macro_open = false;
        self.ui.macro_drag = None;
        self.ui.macro_recording = false;
    }

    pub fn new_macro(&mut self) {
        self.open_macros();
        self.add_macro();
    }

    /// Opens the macro the selected key's chosen action runs.
    pub fn edit_macro_here(&mut self) {
        if let Some(keycode::Action::Macro(n)) = self.picked().map(keycode::decode) {
            self.select_macro(usize::from(n));
            self.open_macros();
        }
    }

    pub fn select_macro(&mut self, index: usize) {
        self.ui.macro_index = index;
        self.ui.macro_step = None;
        self.ui.macro_drag = None;
        self.ui.macro_recording = false;
    }

    pub fn clone_macro(&mut self, index: usize) {
        let count = self.kb.as_ref().map_or(0, |kb| kb.macros.len());
        if count >= usize::from(keycode::MACROS) {
            return self.notify(Tone::Bad, tr!("edit.all_128_macros_are_in_use"));
        }
        if index < count && self.edit_macros(|m| m.push(m[index].clone())) {
            self.select_macro(count);
        }
    }

    pub fn delete_macro(&mut self, index: usize) {
        if !self.kb.as_ref().is_some_and(|kb| index < kb.macros.len()) {
            return;
        }
        if self.edit_macros(|m| {
            m.remove(index);
        }) {
            self.remove_references(keycode::MACRO, keycode::MACROS, index);
            if index == self.ui.macro_index {
                self.select_macro(index.saturating_sub(1));
            } else if index < self.ui.macro_index {
                self.ui.macro_index -= 1;
            }
        }
    }

    pub fn add_steps(&mut self, steps: Vec<Step>) {
        let index = self.ui.macro_index;
        if !self.kb.as_ref().is_some_and(|kb| index < kb.macros.len()) {
            return self.notify(Tone::Info, tr!("edit.create_a_macro_first"));
        }
        let at = self.ui.macro_step;
        let count = steps.len();
        if self.edit_macros(|m| {
            let program = &mut m[index];
            // The placeholder of an empty macro gives way to its first real step.
            if *program == [Step::Delay(0)] {
                program.clear();
            }
            let at = at.map_or(program.len(), |i| (i + 1).min(program.len()));
            program.splice(at..at, steps);
        }) && let Some(i) = self.ui.macro_step
        {
            self.ui.macro_step = Some(i + count);
        }
    }

    pub fn add_text(&mut self) {
        let (steps, skipped) = text::steps(&self.ui.macro_text.text);
        if steps.is_empty() {
            return;
        }
        self.add_steps(steps);
        self.ui.macro_text = rune::TextEdit::new("");
        if !skipped.is_empty() {
            let list: String = skipped.into_iter().collect();
            self.notify(
                Tone::Info,
                tr!(
                    "edit.skipped_characters_outside_the_us_layout_list",
                    list = list
                ),
            );
        }
    }

    pub fn toggle_recording(&mut self) {
        self.ui.macro_recording = !self.ui.macro_recording;
    }

    pub fn capturing_chord(&self) -> bool {
        self.page == Page::Layout
            && !self.ui.macro_open
            && !self.ui.expanded
            && self.ui.dialog.is_none()
            && self.ui.chord_result.is_some_and(|d| d.listening)
            && self.picking_result()
    }

    pub fn record_key(&mut self, event: &rune::KeyEvent) -> bool {
        use rune::Key;
        let capture = self.capturing_chord();
        if !(capture || self.ui.macro_recording && self.ui.macro_open) {
            return false;
        }
        let mods = &event.mods;
        let mut shift = mods.shift;
        let usage = match &event.key {
            Key::Escape => {
                self.stop_capture();
                self.ui.macro_recording = false;
                return true;
            }
            Key::Text(t) if !(capture || mods.ctrl || mods.alt || mods.logo) => {
                let (steps, _) = text::steps(t);
                if !steps.is_empty() {
                    self.add_steps(steps);
                }
                return true;
            }
            Key::Text(t) => t.chars().next().and_then(text::usage).map(|(u, s)| {
                shift |= s;
                u
            }),
            Key::Command(c) => text::usage(*c).map(|(u, s)| {
                shift |= s;
                u
            }),
            Key::Enter => Some(40),
            Key::Backspace => Some(42),
            Key::Tab => Some(43),
            Key::Function(n @ 1..=12) => Some(57 + u16::from(*n)),
            Key::Function(n @ 13..=24) => Some(91 + u16::from(*n)),
            Key::PrintScreen => Some(70),
            Key::ScrollLock => Some(71),
            Key::Pause => Some(72),
            Key::Insert => Some(73),
            Key::Home => Some(74),
            Key::PageUp => Some(75),
            Key::Delete => Some(76),
            Key::End => Some(77),
            Key::PageDown => Some(78),
            Key::Right => Some(79),
            Key::Left => Some(80),
            Key::Down => Some(81),
            Key::Up => Some(82),
            _ => None,
        };
        let Some(usage) = usage else { return true };
        if capture {
            let code = usage
                | (u16::from(mods.ctrl) * keycode::CTRL)
                | (u16::from(shift) * keycode::SHIFT)
                | (u16::from(mods.alt) * keycode::ALT)
                | (u16::from(mods.logo) * keycode::GUI);
            self.pick(code);
            return true;
        }
        let held: Vec<u16> = [
            (mods.ctrl, 224),
            (shift, 225),
            (mods.alt, 226),
            (mods.logo, 227),
        ]
        .into_iter()
        .filter_map(|(on, code)| on.then_some(code))
        .collect();
        let mut steps: Vec<Step> = held.iter().map(|&m| Step::Down(m)).collect();
        steps.push(Step::Tap(usage));
        steps.extend(held.iter().rev().map(|&m| Step::Up(m)));
        self.add_steps(steps);
        true
    }

    pub fn add_delay(&mut self) {
        match self.ui.macro_delay.text.trim().parse::<u16>() {
            Ok(ms) if ms > 0 => self.add_steps(vec![Step::Delay(ms)]),
            _ => self.notify(Tone::Bad, tr!("edit.enter_a_delay_from_1_to_65535")),
        }
    }

    pub fn edit_step(&mut self, step: usize, change: impl FnOnce(&mut Vec<Step>, usize)) {
        let index = self.ui.macro_index;
        if !self
            .kb
            .as_ref()
            .is_some_and(|kb| kb.macros.get(index).is_some_and(|m| step < m.len()))
        {
            return;
        }
        self.edit_macros(|m| change(&mut m[index], step));
    }

    pub fn delete_step(&mut self, step: usize) {
        self.edit_step(step, |m, i| {
            m.remove(i);
        });
        self.ui.macro_step = None;
    }

    pub fn move_step(&mut self, from: usize, to: usize) {
        let index = self.ui.macro_index;
        let Some(program) = self.ready().and_then(|kb| kb.macros.get(index)) else {
            return;
        };
        if from == to || from.max(to) >= program.len() {
            return;
        }
        if self.edit_macros(|macros| {
            let program = &mut macros[index];
            let step = program.remove(from);
            program.insert(to, step);
        }) {
            self.ui.macro_step = Some(to);
        }
    }

    /// Cycles a key step through tap, press and release.
    pub fn cycle_step(&mut self, step: usize) {
        self.edit_step(step, |m, i| {
            m[i] = match m[i].clone() {
                Step::Tap(c) => Step::Down(c),
                Step::Down(c) => Step::Up(c),
                Step::Up(c) => Step::Tap(c),
                other => other,
            };
        });
    }

    pub fn clear_macro(&mut self) {
        let index = self.ui.macro_index;
        if self.kb.as_ref().is_some_and(|kb| index < kb.macros.len()) {
            self.edit_macros(|m| m[index].clear());
            self.ui.macro_step = None;
        }
    }

    pub fn play_macro(&mut self) {
        let id = self.ui.macro_index as u8;
        self.send(&Request::TriggerMacro { id }, |_, _| {});
    }

    // Multi-action keys.

    fn edit_multi_actions(&mut self, change: impl FnOnce(&mut Vec<MultiAction>)) -> bool {
        let Some(kb) = &mut self.kb else { return false };
        let mut next = kb.multi_actions.clone();
        change(&mut next);
        let words = kb.tables[Table::MultiActions as usize].len() / 2;
        let encoded = (next.len() <= kb.multi_action_capacity())
            .then(|| multi_actions::encode(&next, words))
            .flatten();
        let Some(encoded) = encoded else {
            self.notify(Tone::Bad, tr!("edit.all_multi_action_keys_are_in_use"));
            return false;
        };
        kb.multi_actions = next;
        self.write_table(Table::MultiActions, bytes(&encoded));
        true
    }

    pub fn select_slot(&mut self, slot: usize) {
        if self.coloring() || self.editing_chord() || self.picking_result() {
            self.ui.picker = crate::ui::components::picker::PickerTab::Keys;
            self.ui.chord_result = None;
        }
        self.ui.slot = slot;
    }

    /// Sets one action of the selected key. A key with only a tap stays a plain key, a hold
    /// that is a modifier or a layer shift makes a tap-hold code, and anything more takes a
    /// multi-action entry, which is freed when the key no longer needs it.
    pub fn set_slot(&mut self, picked: u16) {
        let (layer, slot) = (self.ui.layer, self.ui.slot.min(4));
        let (Some(index), Some(kb)) = (self.ui.selected, &self.kb) else {
            return;
        };
        if !kb.features().multi {
            return self.set_key(layer, index, picked);
        }
        let code = kb.key(layer, index);
        let old = match keycode::decode(code) {
            keycode::Action::MultiAction(n) if usize::from(n) < kb.multi_actions.len() => {
                Some(usize::from(n))
            }
            _ => None,
        };
        let whole = matches!(
            keycode::decode(picked),
            keycode::Action::MultiAction(_)
                | keycode::Action::TapHoldModifier { .. }
                | keycode::Action::TapHoldLayer { .. }
                | keycode::Action::Transparent
        );
        let mut slots = kb.slots(code);
        let shared = old.is_some() && kb.uses(code) > 1;
        if whole && slot > 0 {
            return self.notify(Tone::Bad, tr!("edit.that_choice_only_fits_the_tap_action"));
        }
        slots[slot] = picked;
        let plain = slots[1..].iter().all(|&c| c == keycode::NO_KEY);
        let packed = if whole || plain {
            Some(slots[0])
        } else if slots[2..].iter().all(|&c| c == keycode::NO_KEY) {
            keycode::tap_hold(slots[0], slots[1])
        } else {
            None
        };
        let entry = slots.map(|c| {
            if c == keycode::NO_KEY {
                multi_actions::NONE
            } else {
                c
            }
        });
        match (packed, old) {
            // Other keys use the entry too, so it changes for all of them.
            (_, Some(n)) if shared && !whole => {
                self.edit_multi_actions(|k| k[n] = entry);
            }
            (Some(code), old) => {
                self.set_key(layer, index, code);
                if let Some(n) = old.filter(|_| !shared)
                    && self.edit_multi_actions(|k| {
                        k.remove(n);
                    })
                {
                    self.remove_references(keycode::MULTI_ACTION, 128, n);
                }
                self.ui.slot = if whole { 0 } else { slot };
            }
            (None, Some(n)) => {
                self.edit_multi_actions(|k| k[n] = entry);
            }
            (None, None) => {
                let count = self.kb.as_ref().map_or(0, |kb| kb.multi_actions.len());
                if self.edit_multi_actions(|k| k.push(entry)) {
                    self.set_key(layer, index, keycode::MULTI_ACTION + count as u16);
                }
            }
        }
    }

    // Chords.

    fn edit_chords(&mut self, change: impl FnOnce(&mut Vec<Chord>)) -> bool {
        let Some(kb) = &mut self.kb else { return false };
        let mut next = kb.chords.clone();
        change(&mut next);
        let words = kb.tables[Table::Chords as usize].len() / 2;
        let Some(encoded) = chords::encode(&next, words) else {
            self.notify(Tone::Bad, tr!("edit.all_chords_are_in_use"));
            return false;
        };
        kb.chords = next;
        self.write_table(Table::Chords, bytes(&encoded));
        true
    }

    pub fn add_chord(&mut self) {
        let count = self.kb.as_ref().map_or(0, |kb| kb.chords.len());
        let layer = self.ui.layer;
        if self.edit_chords(|c| c.push(Chord::new(layer))) {
            self.ui.chord = count;
            self.ui.chord_result = None;
        }
    }

    pub fn delete_chord(&mut self) {
        let index = self.ui.chord;
        if self.kb.as_ref().is_some_and(|kb| index < kb.chords.len())
            && self.edit_chords(|c| {
                c.remove(index);
            })
        {
            self.ui.chord = index.saturating_sub(1);
        }
    }

    fn edit_chord(&mut self, change: impl FnOnce(&mut Chord)) {
        let index = self.ui.chord;
        if self.kb.as_ref().is_some_and(|kb| index < kb.chords.len()) {
            self.edit_chords(|c| change(&mut c[index]));
        }
    }

    /// Whether clicks on the Layout Editor's keyboard choose the keys of a chord.
    pub fn editing_chord(&self) -> bool {
        self.ui.picker == crate::ui::components::picker::PickerTab::Chords
    }

    /// Whether the picker is choosing what the selected chord does.
    pub fn picking_result(&self) -> bool {
        self.ui.chord_result.is_some()
            && !self.editing_chord()
            && !self.coloring()
            && self
                .kb
                .as_ref()
                .is_some_and(|kb| self.ui.chord < kb.chords.len())
    }

    pub fn open_chords(&mut self) {
        self.ui.picker = crate::ui::components::picker::PickerTab::Chords;
        self.ui.chord_result = None;
    }

    /// Chooses a chord and shows the layer it is on.
    pub fn choose_chord(&mut self, index: usize) {
        let layer = self
            .kb
            .as_ref()
            .and_then(|kb| kb.chords.get(index))
            .map(|c| c.layer);
        if let Some(layer) = layer {
            self.ui.chord = index;
            self.ui.layer = layer;
        }
    }

    pub fn pick_chord_result(&mut self) {
        if let Some(chord) = self.ready().and_then(|kb| kb.chords.get(self.ui.chord)) {
            self.ui.chord_result = Some(ChordDraft::new(chord.action));
            self.ui.picker = crate::ui::components::picker::PickerTab::Keys;
        }
    }

    pub fn pending_chord_result(&self) -> bool {
        self.ui.chord_result.is_some_and(|draft| {
            self.ready()
                .and_then(|kb| kb.chords.get(self.ui.chord))
                .is_some_and(|c| !draft.can_apply() || c.action != draft.code())
        })
    }

    pub fn apply_chord_result(&mut self) {
        let Some(draft) = self.ui.chord_result.filter(|d| d.can_apply()) else {
            return;
        };
        if self.pending_chord_result() {
            self.set_chord_action(draft.code());
        }
        self.open_chords();
    }

    pub fn toggle_capture(&mut self) {
        if let Some(draft) = &mut self.ui.chord_result {
            draft.listening = !draft.listening;
            self.ui.picker = crate::ui::components::picker::PickerTab::Keys;
            self.close_menus();
        }
    }

    pub fn stop_capture(&mut self) {
        if let Some(draft) = &mut self.ui.chord_result {
            draft.listening = false;
        }
    }

    pub fn escape_chord_result(&mut self) {
        if self.manager.menu || self.ui.menu || self.ui.fn_menu || self.ui.layout_menu {
            self.close_menus();
        } else if self.ui.chord_result.is_some_and(|d| d.listening) {
            self.stop_capture();
        } else {
            self.open_chords();
        }
    }

    /// Adds or removes a key of the selected chord.
    pub fn toggle_chord_key(&mut self, position: u8) {
        let full = self
            .kb
            .as_ref()
            .and_then(|kb| kb.chords.get(self.ui.chord))
            .is_some_and(|c| c.keys.len() >= chords::KEYS && !c.keys.contains(&position));
        if full {
            return self.notify(Tone::Bad, tr!("edit.a_chord_has_at_most_six_keys"));
        }
        self.edit_chord(|c| match c.keys.iter().position(|&k| k == position) {
            Some(i) => {
                c.keys.remove(i);
            }
            None => c.keys.push(position),
        });
    }

    pub fn set_chord_action(&mut self, code: u16) {
        self.edit_chord(|c| c.action = code);
    }

    pub fn set_chord_layer(&mut self, layer: u8) {
        self.edit_chord(|c| c.layer = layer);
    }

    pub fn toggle_chord(&mut self) {
        self.edit_chord(|c| c.enabled = !c.enabled);
    }

    /// After entry `removed` of a numbered family is deleted, keys that ran it become empty and
    /// later ones move down.
    fn remove_references(&mut self, base: u16, count: u16, removed: usize) {
        let fix = |code: &mut u16, none: u16| {
            if !(base..base + count).contains(code) {
                return false;
            }
            let n = usize::from(*code - base);
            if n == removed {
                *code = none;
            } else if n > removed {
                *code -= 1;
            } else {
                return false;
            }
            true
        };
        let Some(kb) = &mut self.kb else { return };
        let mut keys = kb.keys.clone();
        let changed = keys.iter_mut().fold(false, |any, k| fix(k, 0) | any);
        if changed {
            kb.keys = keys;
            let len = kb.keys.len();
            self.write_keys(0, len);
        }
        let Some(kb) = &self.kb else { return };
        let mut supers = kb.multi_actions.clone();
        let changed = supers
            .iter_mut()
            .flatten()
            .fold(false, |any, k| fix(k, multi_actions::NONE) | any);
        if changed {
            self.edit_multi_actions(|k| *k = supers);
        }
        let Some(kb) = &self.kb else { return };
        let mut list = kb.chords.clone();
        let changed = list
            .iter_mut()
            .fold(false, |any, c| fix(&mut c.action, 0) | any);
        if changed {
            self.edit_chords(|c| *c = list);
        }
    }

    // Settings.

    pub fn set_setting(&mut self, field: keyboard_settings::Field, value: u16) {
        let Some(kb) = &mut self.kb else { return };
        let Some(index) = kb.fields.iter().position(|&id| id == Some(field)) else {
            return;
        };
        if field.get(&kb.settings) == value || field.set(&mut kb.settings, value).is_err() {
            return;
        }
        let index = index as u16;
        use keyboard_settings::Field;
        if matches!(
            field,
            Field::WiredKeys
                | Field::WiredUnderglow
                | Field::WirelessKeys
                | Field::WirelessUnderglow
        ) && self.pending != 0
            && kb.brightness_preview.is_none_or(|(old, _)| old == index)
        {
            kb.dirty = true;
            kb.brightness_preview = Some((index, value));
            return;
        }
        self.write(&Request::WriteScalar { index, value });
    }

    pub(super) fn flush_brightness_preview(&mut self) {
        if let Some((index, value)) = self.kb.as_mut().and_then(|kb| kb.brightness_preview.take()) {
            self.write(&Request::WriteScalar { index, value });
        }
    }

    pub fn set_mode(&mut self, mode: u8) {
        let Some(kb) = &mut self.kb else { return };
        if !kb.supports_effect(mode) {
            return;
        }
        kb.mode = mode;
        self.write(&Request::WriteMode { mode });
    }

    pub(crate) fn set_screen(&mut self, index: usize, layout: keyboard_screens::Layout) {
        if !layout.fits() {
            return self.notify(Tone::Bad, tr!("screens.storage"));
        }
        if let Some(screens) = self.kb.as_mut().and_then(|kb| kb.screens.as_mut())
            && let Some(current) = screens.layouts.get_mut(index)
            && *current != layout
        {
            *current = layout;
            self.write(&Request::WriteScreen {
                right: index == 1,
                data: &layout.encode()[..layout.wire_len()],
            });
        }
    }

    pub fn set_default_layer(&mut self, default_layer: u8) {
        if let Some(kb) = &mut self.kb {
            kb.default_layer = default_layer;
        }
        self.write(&Request::WriteDefaultLayer {
            layer: default_layer,
        });
    }

    pub fn set_keyscan(&mut self, interval: u8) {
        if let Some(kb) = &mut self.kb {
            kb.keyscan = interval;
        }
        self.write(&Request::WriteKeyscan { interval });
    }

    /// Writes the live settings to flash. The keyboard answers once it has verified them.
    pub fn save(&mut self) {
        if self.saving || self.discarding || self.ready().is_none() || self.pending_chord_result() {
            return;
        }
        self.saving = true;
        self.working(tr!("edit.saving_to_the_keyboard"));
        self.verify_keys(Table::MultiActions, 0);
    }

    fn verify_keys(&mut self, table: Table, offset: usize) {
        let Some(kb) = self.ready() else {
            self.saving = false;
            return;
        };
        let len = (kb.tables[table as usize].len() - offset).min(MAX_CHUNK);
        if len == 0 {
            return if table == Table::MultiActions {
                self.verify_keys(Table::Keys, 0)
            } else {
                self.commit_save()
            };
        }
        let request = Request::ReadTable {
            table,
            offset: offset as u16,
            len: len as u16,
        };
        self.send(&request, move |s, response| {
            if !s.saving {
                return;
            }
            let expected = s
                .ready()
                .and_then(|kb| kb.tables[table as usize].get(offset..offset + len));
            if !matches!(response, Response::Table(data) if Some(data) == expected) {
                s.saving = false;
                return s.notify(
                    Tone::Bad,
                    tr!("edit.save_stopped_the_keyboard_reported_different_key"),
                );
            }
            s.verify_keys(table, offset + len);
        });
    }

    fn commit_save(&mut self) {
        let baseline = self.record().ok();
        self.send_within(&Request::Save, 15_000, move |s, response| {
            s.saving = false;
            let Response::Save(state) = response else {
                return s.notify(
                    Tone::Bad,
                    tr!("edit.the_keyboard_gave_an_unexpected_reply_to"),
                );
            };
            let changed = s.record().ok() != baseline;
            if let Some(kb) = &mut s.kb {
                kb.save = Some(state);
                kb.dirty = state != SaveState::Saved || changed;
            }
            if state == SaveState::Saved {
                s.baseline = baseline;
            }
            match state {
                SaveState::Saved if changed => {
                    s.notify(Tone::Good, tr!("edit.saved_newer_edits_still_need_saving"))
                }
                SaveState::Saved => s.notify(Tone::Good, tr!("edit.saved_to_the_keyboard")),
                SaveState::Disabled => s.notify(
                    Tone::Bad,
                    tr!("edit.this_firmware_cannot_save_edits_stay_live"),
                ),
                SaveState::Failed => {
                    s.notify(Tone::Bad, tr!("edit.the_keyboard_couldn_t_save_your_edits"))
                }
                other => s.notify(
                    Tone::Bad,
                    tr!(
                        "edit.the_save_did_not_complete_error",
                        error = format!("{other:?}")
                    ),
                ),
            }
        });
    }
}
