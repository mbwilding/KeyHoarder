#![no_std]
#![forbid(unsafe_code)]

//! Live keyboard configuration: the persistent [`Model`] plus the session state a configuration
//! client reads and edits.

#[allow(unused_imports)]
use dygma_device::diagnostic_wire;
#[cfg(feature = "spi-diagnostics")]
use dygma_split_link::diagnostics;
use dygma_split_link::wired;
use keyboard_engine::{combos, delivery, entries, keyboard, lighting};

use crate::entries::{
    MULTI_ACTION,
    aliases::{self, Aliases},
    conversion,
};
#[cfg(feature = "key-confirm")]
pub mod boot_key;
mod model;
pub use model::{LAYER_NAME_BYTES, LAYER_NAMES_COUNT, MAX_RECORD, Model, Rejected};
mod settings;

use crate::{
    delivery::Display,
    keyboard::{Keyboard, Output, Transparency},
    lighting::Direction,
};
use settings::Settings;

const NO_LAYER: u8 = 0x7e;

#[cfg(any(feature = "host-model", feature = "rf-replay"))]
#[derive(Clone, Copy)]
pub enum SideEvent {
    Brightness([[u8; 2]; 2]),
    BatteryStatus(dygma_protocol::Side),
    BatterySaving(u8),
    Keyscan(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SaveState {
    #[default]
    Disabled,
    Ready,
    Pending,
    Saved,
    Loaded,
    Failed,
}

#[derive(Default)]
struct LightingEdits {
    palette: bool,
    colors: bool,
    brightness: bool,
    mode: bool,
}

impl LightingEdits {
    const fn new() -> Self {
        Self {
            palette: false,
            colors: false,
            brightness: false,
            mode: false,
        }
    }
}

enum LayerEdit {
    Activate(u8),
    Deactivate(u8),
    Move(u8),
    State,
    Limit,
}

enum Remap {
    Keys(usize),
    Aliases(aliases::Rebuild),
}

pub struct Configuration {
    model: model::Model,
    layer: u8,
    active: u32,
    combo_state: [u16; 6],
    auto_state: [u16; 8],
    caps_state: [u16; 4],
    trigger: Option<u8>,
    layer_edit: Option<LayerEdit>,
    #[cfg(feature = "settings-diagnostics")]
    pub settings_pages: crate::diagnostic_wire::SettingsPages,
    #[cfg(feature = "spi-diagnostics")]
    spi_sampler: Option<fn() -> crate::diagnostic_wire::Live>,
    telemetry: crate::wired::Telemetry,
    id: Option<[u32; 2]>,
    pub chip_info: Option<[u32; 5]>,
    reboot_available: bool,
    reboot: bool,
    pub save_state: SaveState,
    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pending_side: Option<SideEvent>,
}

impl Default for Configuration {
    fn default() -> Self {
        Self::new()
    }
}

impl Configuration {
    /// The factory settings. As a constant they can be copied straight to where they live,
    /// which spares a board without the stack to build them.
    pub const fn new() -> Self {
        Self {
            model: model::Model::new(),
            layer: 0,
            active: 1,
            combo_state: [0, 10, 0, 0, 0, 100],
            auto_state: [0, 175, 0, 0, 0, 0, 0, 0],
            caps_state: [1, 0, 5000, 7],
            trigger: None,
            layer_edit: None,
            #[cfg(feature = "spi-diagnostics")]
            spi_sampler: None,
            #[cfg(feature = "settings-diagnostics")]
            settings_pages: crate::diagnostic_wire::SettingsPages::Unknown,
            telemetry: crate::wired::Telemetry::new(),
            id: None,
            chip_info: None,
            reboot_available: false,
            reboot: false,
            save_state: SaveState::Disabled,
            #[cfg(any(feature = "host-model", feature = "rf-replay"))]
            pending_side: None,
        }
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    pub fn model_mut(&mut self) -> &mut Model {
        &mut self.model
    }

    /// The layer the display shows and the active layer mask.
    pub fn layers(&self) -> (u8, u32) {
        (self.layer, self.active)
    }

    pub fn layer_limit(&self) -> u8 {
        if self.model.only_custom { 10 } else { 12 }
    }

    pub fn move_to_layer(&mut self, layer: u8) -> bool {
        if layer >= self.layer_limit() {
            return false;
        }
        self.active = 1 << layer;
        self.layer_edit = Some(LayerEdit::Move(layer));
        true
    }

    pub fn set_only_custom(&mut self, on: bool) {
        self.model.only_custom = on;
        self.model.default_layer = self.model.default_layer.min(NO_LAYER.into());
        self.model.keymap_dirty = true;
        if on {
            self.active &= 0x3ff;
            if self.active == 0 {
                self.active = 1;
            }
            if (10..u16::from(NO_LAYER)).contains(&self.model.default_layer) {
                self.model.default_layer = 0;
            }
            self.layer_edit = Some(LayerEdit::Limit);
        }
    }

    pub fn set_default_layer(&mut self, layer: u8) {
        if layer < self.layer_limit() {
            self.model.default_layer = layer.into();
            self.active = 1 << layer;
            self.layer_edit = Some(LayerEdit::Move(layer));
        } else if layer >= NO_LAYER {
            self.model.default_layer = NO_LAYER.into();
        }
    }

    /// SPI diagnostics as little endian 16 bit words, returning the byte length.
    #[cfg(feature = "spi-diagnostics")]
    pub fn spi_words(&self, out: &mut [u8]) -> usize {
        use crate::{diagnostic_wire::VERSION, diagnostics, wired::Port};
        let live = self.spi_sampler.map(|sample| sample());
        let mut words = out.as_chunks_mut::<2>().0.iter_mut();
        let mut len = 0;
        let mut put = |value: u16| {
            if let Some(word) = words.next() {
                *word = value.to_le_bytes();
                len += 2;
            }
        };
        put(if live.is_some() { VERSION } else { 1 });
        diagnostics::snapshot().into_iter().for_each(&mut put);
        for port in [Port::One, Port::Two] {
            diagnostics::port(port)
                .snapshot()
                .into_iter()
                .for_each(&mut put);
        }
        if let Some(live) = live {
            for value in live
                .words()
                .into_iter()
                .chain(diagnostics::port(Port::One).lengths())
                .chain(diagnostics::port(Port::Two).lengths())
            {
                put(value as u16);
                put((value >> 16) as u16);
            }
        }
        len
    }

    pub fn chip_id(&self) -> Option<[u32; 2]> {
        self.id
    }

    pub fn layout(&self) -> (bool, u8) {
        (self.model.only_custom, self.model.default_layer as u8)
    }

    pub fn activate_layer(&mut self, layer: u8) -> bool {
        if layer >= self.layer_limit() {
            return false;
        }
        self.active |= 1 << layer;
        self.layer_edit = Some(LayerEdit::Activate(layer));
        true
    }

    pub fn deactivate_layer(&mut self, layer: u8) -> bool {
        if layer >= self.layer_limit() {
            return false;
        }
        self.active &= !(1 << layer);
        self.layer_edit = Some(LayerEdit::Deactivate(layer));
        true
    }

    pub fn set_layer_mask(&mut self, mask: u32) -> bool {
        if mask >> self.layer_limit() != 0 {
            return false;
        }
        self.active = mask;
        self.layer_edit = Some(LayerEdit::State);
        true
    }

    pub fn keyscan(&self) -> u8 {
        self.model.keyscan
    }

    pub fn set_keyscan(&mut self, interval: u8) {
        self.model.keyscan = interval;
        self.model.keyscan_pending = true;
        #[cfg(any(feature = "host-model", feature = "rf-replay"))]
        {
            self.pending_side = Some(SideEvent::Keyscan(interval));
        }
    }

    pub fn trigger_macro(&mut self, id: u8) -> bool {
        let valid = id < 128;
        if valid {
            self.trigger = Some(id);
        }
        valid
    }

    pub fn step_mode(&mut self, next: bool) {
        let direction = if next {
            Direction::Next
        } else {
            Direction::Previous
        };
        let mode = direction.select(self.model.settings.mode);
        let _ = self.model.set_mode(mode);
    }

    /// Side effects of a scalar write beyond the model.
    pub fn scalar_written(&mut self, index: usize) {
        let Some((name, _, _)) = Model::scalar_info(index) else {
            return;
        };
        #[cfg(any(feature = "host-model", feature = "rf-replay"))]
        if name.starts_with("led.brightness") {
            self.pending_side = Some(SideEvent::Brightness(self.model.settings.brightness()));
        } else if name == "wireless.battery.savingMode" {
            let mode = self.model.settings.scalar_at(index) as u8;
            self.pending_side = Some(SideEvent::BatterySaving(mode));
        }
        let _ = name;
    }

    /// Engine state readbacks: 0 combos, 1 auto shift, 2 caps word.
    pub fn engine_state(&self, kind: u8) -> &[u16] {
        match kind {
            0 => &self.combo_state,
            1 => &self.auto_state,
            _ => &self.caps_state,
        }
    }

    pub fn telemetry(&self) -> crate::wired::Telemetry {
        self.telemetry
    }

    /// Asks the radio for a fresh battery status from one side.
    pub fn battery_status_read(&mut self, side: dygma_protocol::Side) {
        #[cfg(any(feature = "host-model", feature = "rf-replay"))]
        {
            self.pending_side = Some(SideEvent::BatteryStatus(side));
        }
        let _ = side;
    }

    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pub fn take_side_event(&mut self) -> Option<SideEvent> {
        self.pending_side.take()
    }

    pub fn loader_available(&self) -> bool {
        self.reboot_available
    }

    pub fn request_loader(&mut self) -> bool {
        self.reboot = self.reboot_available;
        self.reboot
    }

    /// Forgets requests that belong to the previous USB session.
    pub fn reset_session(&mut self) {
        if self.save_state == SaveState::Pending {
            self.save_state = SaveState::Failed;
        }
        self.trigger = None;
        self.reboot = false;
    }

    pub fn take_keyscan_interval(&mut self) -> Option<u8> {
        self.model.take_keyscan_interval()
    }

    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pub fn saving_mode(&self) -> u8 {
        const SAVING: usize = Settings::scalar_index("wireless.battery.savingMode");
        self.model.settings.scalar_at(SAVING) as u8
    }

    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pub fn brightness(&self) -> [[u8; 2]; 2] {
        self.model.settings.brightness()
    }

    #[cfg(feature = "spi-diagnostics")]
    pub fn set_spi_sampler(&mut self, sampler: fn() -> crate::diagnostic_wire::Live) {
        self.spi_sampler = Some(sampler);
    }

    pub fn set_telemetry(&mut self, telemetry: crate::wired::Telemetry) {
        self.telemetry = telemetry;
    }

    pub fn set_device_id(&mut self, id: [u32; 2]) {
        self.id = Some(id);
    }

    pub fn set_bootloader_available(&mut self, available: bool) {
        self.reboot_available = available;
        self.reboot = false;
    }

    pub fn take_bootloader_request(&mut self) -> bool {
        core::mem::take(&mut self.reboot)
    }

    pub fn sync_display(&mut self, display: &Display) {
        self.layer = display.state.layer;
        if !self.model.lighting.mode {
            self.model.settings.mode = display.mode();
        }
    }

    pub fn apply_lighting(&mut self, display: &mut Display) {
        self.model.apply_lighting(display);
    }

    pub fn update_keyboard(&mut self, keyboard: &Keyboard) {
        self.combo_state = keyboard.combos.status();
        self.auto_state = keyboard.shift.auto_state();
        self.caps_state = keyboard.shift.caps_state();
        if self.layer_edit.is_none() {
            self.active = keyboard.active_layers();
        }
    }

    pub fn apply_keyboard(&mut self, keyboard: &mut Keyboard) {
        self.apply_keyboard_with(keyboard, |_| {});
    }

    pub fn apply_macro_map(&mut self, keyboard: &mut Keyboard, emit: impl FnMut(Output)) -> bool {
        self.model.apply_macro_map(keyboard, emit)
    }

    /// Applies each completed edit before the next request.
    pub fn apply_keyboard_with(&mut self, keyboard: &mut Keyboard, mut emit: impl FnMut(Output)) {
        self.model.apply_settings(keyboard, &mut emit);
        if let Some(id) = self.trigger.take() {
            keyboard.focus_macro(id, &mut emit);
        }
        let previous = keyboard.active_layers();
        self.model.apply_keymap(keyboard);
        match self.layer_edit.take() {
            None => return,
            Some(LayerEdit::Activate(layer)) => keyboard.activate(layer, emit),
            Some(LayerEdit::Deactivate(layer)) => keyboard.deactivate(layer, emit),
            Some(LayerEdit::Move(layer)) => keyboard.move_to(layer, emit),
            Some(LayerEdit::State) => {
                keyboard.move_to(0, &mut emit);
                keyboard.deactivate(0, &mut emit);
                let mut selected = self.active;
                while selected != 0 {
                    keyboard.activate(selected.trailing_zeros() as u8, &mut emit);
                    selected &= selected - 1;
                }
            }
            Some(LayerEdit::Limit) => {
                if keyboard.active_layers() == 0 {
                    keyboard.activate(0, emit);
                } else if previous != keyboard.active_layers() {
                    emit(Output::Lens([0xaa, 2, keyboard.top_layer()]));
                }
            }
        }
        self.active = keyboard.active_layers();
    }

    pub fn remap_step(&mut self) -> bool {
        self.model.remap_step()
    }
}

#[cfg(test)]
mod tests;
