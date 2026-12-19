#![no_std]
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use dygma_device::diagnostic_wire;
#[cfg(feature = "spi-diagnostics")]
use dygma_split_link::diagnostics;
use dygma_split_link::wired;
#[allow(unused_imports)]
use keyboard_engine::{combos, delivery, hid, keyboard, layout, lighting, macros, roles};

use crate::roles::{
    SUPER,
    aliases::{self, Aliases},
    conversion,
};
#[cfg(feature = "key-confirm")]
pub mod boot_key;
#[cfg(any(feature = "host-model", feature = "settings-replay"))]
pub mod image;
mod model;
pub use model::{LAYER_NAME_BYTES, LAYER_NAMES_COUNT, MAX_RECORD, Model, Rejected};
mod settings;
mod storage;
mod upgrade;
#[cfg(feature = "key-confirm")]
type KeyContext<'a> = Option<(&'a boot_key::BootKey, u64)>;

use crate::{
    delivery::Display,
    keyboard::{Keyboard, Output, Transparency},
    layout::default_code,
    lighting::Direction,
};
use core::fmt::{self, Write};
use settings::Settings;

const STOCK_HELP: &str = dygma_device::defy::FOCUS_HELP;
const END: &[u8] = b"\r\n.\r\n";
const NO_LAYER: u8 = 0x7e;
const NUMBER_BYTES: usize = 6;
const OVERRUN: usize = NUMBER_BYTES - 1;
const WINDOW: usize = STOCK_HELP.len() + b"\r\n".len() + END.len();
const COMPACT: bool = cfg!(all(not(feature = "host-model"), feature = "compact-focus"));
const FULL_REPLY: usize = 2048 * 4 + END.len();
const REPLY_BYTES: usize = if COMPACT { WINDOW } else { FULL_REPLY };
pub const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"), "-rust-prototype");

#[cfg(any(feature = "host-model", feature = "rf-replay"))]
#[derive(Clone, Copy)]
pub enum SideEvent {
    Brightness([[u8; 2]; 2]),
    BatteryStatus(dygma_protocol::Side),
    BatterySaving(u8),
    Keyscan(u8),
}

struct Reply {
    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    side_event: Option<SideEvent>,
    bytes: [u8; REPLY_BYTES],
    len: usize,
}

impl Write for Reply {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.len + text.len();
        self.bytes
            .get_mut(self.len..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}

impl Reply {
    fn number(&mut self, value: u16) {
        if value < 10 {
            self.bytes[self.len..self.len + 2].copy_from_slice(&[b'0' + value as u8, b' ']);
            self.len += 2;
            return;
        }
        let digits = match value {
            ..=99 => 2,
            100..=999 => 3,
            1000..=9999 => 4,
            _ => 5,
        };
        let end = self.len + digits;
        let mut remaining = value;
        for byte in self.bytes[self.len..end].iter_mut().rev() {
            *byte = b'0' + (remaining % 10) as u8;
            remaining /= 10;
        }
        self.bytes[end] = b' ';
        self.len = end + 1;
    }

    fn values(&mut self, values: impl IntoIterator<Item = impl Into<u16>>) {
        for n in values {
            self.number(n.into());
        }
    }
}

enum Values<'a> {
    Theme(settings::Theme<'a>),
    Bytes(&'a [u8]),
    Words(&'a [u16]),
    Keymap(&'a [u16], &'a Aliases),
    Defaults(core::ops::Range<usize>),
    Done,
}

pub struct Response<'a> {
    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pub side_event: Option<SideEvent>,
    #[cfg(any(feature = "host-model", feature = "settings-replay"))]
    read: Option<image::Read<'a>>,
    out: &'a mut Reply,
    values: Values<'a>,
    sent: usize,
}

impl<'a> Response<'a> {
    #[cfg(any(feature = "host-model", feature = "settings-replay"))]
    pub fn split_read(mut self) -> (Self, Option<image::writer::Input<'a>>) {
        let read = self.read.take().map(image::writer::Input::Read);
        (self, read)
    }

    pub fn acknowledgement(&self) -> Option<&'static [u8]> {
        if !matches!(self.values, Values::Bytes([])) || self.sent != 0 {
            return None;
        }
        match &self.out.bytes[..self.out.len] {
            b"" => Some(END),
            b"false " => Some(b"false \r\n.\r\n"),
            _ => None,
        }
    }

    pub fn has_table_values(&self) -> bool {
        !matches!(self.values, Values::Bytes([]) | Values::Done)
    }

    fn fill(&mut self, end: usize) {
        while self.out.len < end {
            let next = match &mut self.values {
                Values::Theme(values) => values.next(),
                Values::Keymap(values, aliases) => {
                    values.split_off_first().map(|&code| aliases.read(code))
                }
                Values::Words(values) => values.split_off_first().copied(),
                Values::Bytes(values) => values.split_off_first().copied().map(u16::from),
                Values::Defaults(range) => range.next().map(default_code),
                Values::Done => break,
            };
            if let Some(value) = next {
                self.out.number(value);
            } else {
                let end = self.out.len + END.len();
                self.out.bytes[self.out.len..end].copy_from_slice(END);
                self.out.len = end;
                self.values = Values::Done;
            }
        }
    }

    /// Stop after a short packet, including a zero length packet at an exact boundary.
    /// Compact ARM builds require a packet size no larger than the reply window minus five bytes.
    pub fn next_packet(&mut self, size: usize) -> &[u8] {
        self.packet_in(size, REPLY_BYTES)
    }

    fn packet_in(&mut self, size: usize, capacity: usize) -> &[u8] {
        if capacity < FULL_REPLY
            && self.sent != 0
            && self.sent.saturating_add(size) > capacity - OVERRUN
            && !matches!(self.values, Values::Done)
        {
            self.out.bytes.copy_within(self.sent..self.out.len, 0);
            self.out.len -= self.sent;
            self.sent = 0;
        }
        if COMPACT {
            assert!(size <= WINDOW - OVERRUN);
        }
        let end = self.sent.saturating_add(size);
        self.fill(end);
        let start = self.sent;
        self.sent = end.min(self.out.len);
        &self.out.bytes[start..self.sent]
    }
}

enum Parse {
    Head,
    ModeStart,
    Numbers,
    Effect(Direction),
}

#[repr(C, align(4))]
struct Line {
    head: [u8; 48],
    len: usize,
    args: [u16; 800],
    transparency: Option<Transparency>,
    role_end: usize,
    packed: [u8; 2048],
    byte_limit: Option<u16>,
    count: usize,
    number: Option<u16>,
    parse: Parse,
    invalid: bool,
    cr: bool,
}

impl Line {
    fn reset(&mut self) {
        self.len = 0;
        self.count = 0;
        self.number = None;
        self.parse = Parse::Head;
        self.byte_limit = None;
        self.transparency = None;
        self.role_end = 0;
        self.invalid = false;
        self.cr = false;
    }
    #[inline(always)]
    fn separate(&mut self, map: &[u16; 774]) {
        if let Some(n) = self.number.take() {
            if let Some(limit) = self.byte_limit {
                if self.count == self.packed.len() || n > limit {
                    self.invalid = true;
                    return;
                }
                self.packed[self.count] = n as u8;
            } else if let Some(slot) = self.args.get_mut(self.count) {
                *slot = n;
                if let Some(mask) = &mut self.transparency {
                    mask.set(self.count, n);
                    *slot = aliases::store(n, map);
                    if conversion::is_qukey(n) || (SUPER..=54107).contains(&n) {
                        self.role_end = self.count + 1;
                    }
                }
            } else {
                self.invalid = true;
                return;
            }
            self.count += 1;
        }
    }
    #[inline(always)]
    fn feed_number(&mut self, byte: u8, map: &[u16; 774]) {
        match byte {
            b' ' => self.separate(map),
            b'\r' => self.cr = true,
            b'0'..=b'9' => {
                self.number = self
                    .number
                    .unwrap_or(0)
                    .checked_mul(10)
                    .and_then(|v| v.checked_add((byte - b'0') as u16));
                self.invalid = self.number.is_none();
            }
            _ => self.invalid = true,
        }
    }
    fn feed_head(&mut self, byte: u8, current: &Transparency, map: &[u16; 774]) {
        if matches!(self.parse, Parse::Effect(_)) {
            return;
        }
        if matches!(self.parse, Parse::ModeStart) {
            match byte {
                b'n' => self.parse = Parse::Effect(Direction::Next),
                b'p' => self.parse = Parse::Effect(Direction::Previous),
                _ => {
                    self.parse = Parse::Numbers;
                    self.feed_number(byte, map);
                }
            }
        } else if byte == b'\r' {
            self.cr = true;
        } else if byte == b' '
            && !self.head[..self.len].starts_with(b"bootloader.reboot")
            && !(cfg!(feature = "first-save")
                && self.head[..self.len].starts_with(b"settings.save"))
        {
            self.parse = if &self.head[..self.len] == b"led.mode" {
                Parse::ModeStart
            } else {
                Parse::Numbers
            };
            self.byte_limit = match &self.head[..self.len] {
                b"keymap.custom" => {
                    self.transparency = Some(*current);
                    None
                }
                b"colormap.map" => Some(15),
                b"macros.map" | b"palette" | b"led.theme" => Some(255),
                _ => None,
            };
        } else if self.len < self.head.len() && (32..127).contains(&byte) {
            self.head[self.len] = byte;
            self.len += 1;
        } else {
            self.invalid = true;
        }
    }
}

#[derive(Default)]
struct LightingEdits {
    palette: bool,
    colors: bool,
    brightness: bool,
    mode: bool,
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

pub struct Focus {
    model: model::Model,
    #[cfg(any(feature = "host-model", feature = "settings-replay"))]
    image_state: image::State,
    #[cfg(any(feature = "host-model", feature = "settings-replay"))]
    image_commit: bool,
    discard: upgrade::Discard,
    line: Line,
    reply: Reply,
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
    #[cfg(feature = "first-save")]
    pub save_state: image::SaveState,
    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
    pending_side: Option<SideEvent>,
}

impl Default for Focus {
    fn default() -> Self {
        Self {
            model: model::Model::default(),
            #[cfg(any(feature = "host-model", feature = "settings-replay"))]
            image_state: image::State::Volatile,
            #[cfg(any(feature = "host-model", feature = "settings-replay"))]
            image_commit: false,
            discard: Default::default(),
            line: Line {
                head: [0; 48],
                len: 0,
                args: [0; 800],
                transparency: None,
                role_end: 0,
                packed: [0; 2048],
                byte_limit: None,
                count: 0,
                number: None,
                parse: Parse::Head,
                invalid: false,
                cr: false,
            },
            reply: Reply {
                #[cfg(any(feature = "host-model", feature = "rf-replay"))]
                side_event: None,
                bytes: [0; REPLY_BYTES],
                len: 0,
            },
            layer: 0,
            active: 1,
            combo_state: [0, 10, 0, 0, 0, 100],
            auto_state: [1, 175, 0, 0, 0, 0, 0, 0],
            caps_state: [1, 0, 5000, 7],
            trigger: None,
            layer_edit: None,
            #[cfg(feature = "spi-diagnostics")]
            spi_sampler: None,
            #[cfg(feature = "settings-diagnostics")]
            settings_pages: Default::default(),
            telemetry: Default::default(),
            id: None,
            chip_info: None,
            reboot_available: false,
            reboot: false,
            #[cfg(feature = "first-save")]
            save_state: image::SaveState::Disabled,
            #[cfg(any(feature = "host-model", feature = "rf-replay"))]
            pending_side: None,
        }
    }
}

impl Focus {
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

    /// The `hardware.spi` values as little endian 16 bit words, returning the byte length.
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
        let _ = self.model.set_mode(mode, self.layer);
    }

    /// Side effects a typed scalar write shares with the matching Focus command.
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

    /// Reading a side's battery status asks the radio for a fresh one, as Focus does.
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

    /// Requests the loader without a key, as `bootloader.reboot confirm` does in builds
    /// without key confirmation.
    pub fn request_loader(&mut self) -> bool {
        self.reboot = self.reboot_available;
        self.reboot
    }

    pub fn reset_line(&mut self) {
        #[cfg(feature = "first-save")]
        if self.save_state == image::SaveState::Pending {
            self.save_state = image::SaveState::Failed;
        }
        self.discard = upgrade::Discard::Idle;
        self.line.reset();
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
    pub fn sync_display(&mut self, display: &mut Display) {
        self.layer = display.state.layer;
        self.model.settings.leds_disabled = display.disabled();
        if !self.model.lighting.mode {
            self.model.settings.mode = display.mode();
        }
        let changed = core::mem::take(&mut display.layer_refresh);
        if core::mem::take(&mut display.effect_refresh) {
            if display.disabled() {
                self.model.settings.clear_theme();
            } else {
                self.model.settings.refresh_theme(self.layer);
            }
        } else if changed {
            self.model.settings.theme_layer(self.layer);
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

    /// Apply each completed Focus command before parsing the next one.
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

    pub fn has_bulk_arguments(&self) -> bool {
        self.line.count >= 32
    }

    #[cfg(not(all(not(feature = "host-model"), feature = "compact-focus")))]
    pub fn push(&mut self, byte: u8) -> Option<&[u8]> {
        let mut response = self.push_stream(byte)?;
        response.fill(usize::MAX);
        Some(&response.out.bytes[..response.out.len])
    }

    #[inline]
    pub fn push_stream(&mut self, byte: u8) -> Option<Response<'_>> {
        self.push_inner(
            byte,
            #[cfg(feature = "key-confirm")]
            None,
        )
    }

    #[cfg(feature = "key-confirm")]
    pub fn push_keyed(
        &mut self,
        byte: u8,
        gate: &boot_key::BootKey,
        clock: impl FnOnce() -> u64,
    ) -> Option<Response<'_>> {
        self.push_inner(byte, (byte == b'\n').then(|| (gate, clock())))
    }

    #[inline]
    fn push_inner(
        &mut self,
        byte: u8,
        #[cfg(feature = "key-confirm")] gate: KeyContext<'_>,
    ) -> Option<Response<'_>> {
        if !matches!(self.discard, upgrade::Discard::Idle) {
            if !self.discard.push(byte) {
                return None;
            }
            self.reply.len = 0;
            self.reply.write_str("false ").unwrap();
            return Some(Response {
                #[cfg(any(feature = "host-model", feature = "rf-replay"))]
                side_event: None,
                #[cfg(any(feature = "host-model", feature = "settings-replay"))]
                read: None,
                out: &mut self.reply,
                values: Values::Bytes(&[]),
                sent: 0,
            });
        }
        if byte == b'\n' {
            return Some(self.finish_line(
                #[cfg(feature = "key-confirm")]
                gate,
            ));
        }
        if self.line.cr || self.line.invalid {
            self.line.invalid = true;
        } else if matches!(self.line.parse, Parse::Numbers) {
            self.line.feed_number(byte, &self.model.settings.superkeys);
        } else if byte == b' '
            && matches!(self.line.parse, Parse::Head)
            && &self.line.head[..self.line.len] == upgrade::WRITE
        {
            self.discard = upgrade::Discard::Header { offset: 0, size: 0 };
            self.line.reset();
            self.reboot = false;
        } else {
            self.line.feed_head(
                byte,
                &self.model.transparency,
                &self.model.settings.superkeys,
            );
        }
        None
    }

    #[inline]
    pub fn remap_step(&mut self) -> bool {
        self.model.remap_step()
    }

    fn finish_line(
        &mut self,
        #[cfg(feature = "key-confirm")] gate: KeyContext<'_>,
    ) -> Response<'_> {
        while self.remap_step() {}
        if let Parse::Effect(direction) = self.line.parse {
            self.line.number = Some(direction.select(self.model.settings.mode).into());
        }
        self.line.separate(&self.model.settings.superkeys);
        self.reply.len = 0;
        self.reboot = false;
        let query = if !self.line.invalid && self.line.count == 0 {
            &self.line.head[..self.line.len]
        } else {
            &[]
        };
        let values = match query {
            b"keymap.default" => Values::Defaults(0..160),
            b"keymap.custom" => Values::Keymap(&self.model.custom, &self.model.aliases),
            b"combos.map" => Values::Words(&self.model.settings.combos),
            b"superkeys.map" => Values::Words(&self.model.settings.superkeys),
            b"macros.map" => Values::Bytes(&self.model.settings.macros),
            b"palette" => Values::Bytes(&self.model.settings.palette),
            b"colormap.map" => Values::Bytes(&self.model.settings.colors),
            b"led.theme" => Values::Theme(self.model.settings.theme()),
            _ => {
                if !self.line.invalid {
                    let accepted = self.command(
                        #[cfg(feature = "key-confirm")]
                        gate,
                    );
                    if !accepted {
                        self.reply.len = 0;
                    }
                    #[cfg(any(feature = "host-model", feature = "settings-replay"))]
                    if accepted && self.line.count != 0 {
                        self.record_image_edit();
                    }
                }
                Values::Bytes(&[])
            }
        };
        self.line.reset();
        Response {
            #[cfg(any(feature = "host-model", feature = "rf-replay"))]
            side_event: self.reply.side_event.take(),
            #[cfg(any(feature = "host-model", feature = "settings-replay"))]
            read: self.model.remap_remaining.is_none().then_some(image::Read {
                fields: image::Fields {
                    settings: &self.model.settings,
                    custom: &self.model.custom,
                    default_layer: self.model.default_layer,
                    only_custom: self.model.only_custom,
                    keyscan: self.model.keyscan,
                },
                commit: &mut self.image_commit,
            }),
            out: &mut self.reply,
            values,
            sent: 0,
        }
    }

    fn supports(has_id: bool, has_info: bool, name: &str) -> bool {
        match name {
            "help"
            | "combos.state"
            | "capsword.state"
            | "autoshift.state"
            | "macros.trigger"
            | "version"
            | "upgrade.keyscanner.isConnected"
            | "hardware.side_power"
            | "hardware.keyscanInterval"
            | "hardware.version"
            | "wireless.battery.left.level"
            | "wireless.battery.left.status"
            | "wireless.battery.right.level"
            | "wireless.battery.right.status"
            | "hardware.side_ver"
            | "hardware.firmware"
            | "keymap.custom"
            | "keymap.default"
            | "keymap.onlyCustom"
            | "settings.defaultLayer"
            | "settings.valid?"
            | "settings.version"
            | "layer.activate"
            | "layer.deactivate"
            | "layer.isActive"
            | "layer.moveTo"
            | "layer.state" => true,
            "hardware.chip_id" => has_id,
            "hardware.chip_info" => has_id && has_info,
            _ => storage::handles(name) || Settings::handles(name),
        }
    }

    fn command(&mut self, #[cfg(feature = "key-confirm")] gate: KeyContext<'_>) -> bool {
        let Ok(name) = core::str::from_utf8(&self.line.head[..self.line.len]) else {
            return false;
        };
        if self.line.byte_limit.is_some() {
            let values = &self.line.packed[..self.line.count];
            let dst: &mut [u8] = match name {
                "macros.map" => &mut self.model.settings.macros,
                "palette" if values.len().is_multiple_of(4) => &mut self.model.settings.palette,
                "led.theme" => return self.model.settings.set_theme(values),
                "colormap.map" if values.len().is_multiple_of(2) => &mut self.model.settings.colors,
                _ => return false,
            };
            let Some(prefix) = dst.get_mut(..values.len()) else {
                return false;
            };
            prefix.copy_from_slice(values);
            if name == "macros.map" {
                self.model.macro_dirty = true;
            } else {
                self.model.lighting.palette |= name == "palette";
                self.model.lighting.colors |= name == "colormap.map";
                self.model.settings.refresh_theme(self.layer);
            }
            return true;
        }
        let args = &self.line.args[..self.line.count];
        let out = &mut self.reply;
        let layers = if self.model.only_custom { 10 } else { 12 };
        match (name, args) {
            ("help", []) => {
                for group in STOCK_HELP.trim_end().split("\n\n") {
                    let mut any = false;
                    for key in group.lines().filter(|key| {
                        Self::supports(self.id.is_some(), self.chip_info.is_some(), key)
                    }) {
                        if any {
                            self.reply.write_char('\n').unwrap();
                        }
                        self.reply.write_str(key).unwrap();
                        any = true;
                    }
                    if any {
                        self.reply.write_str("\r\n").unwrap();
                    }
                }
            }
            (name, _) if name.starts_with("upgrade.") => return upgrade::command(name, args, out),
            ("version", []) => out.write_str(VERSION).unwrap(),
            ("hardware.side_power", []) => out.number(0),
            ("hardware.keyscanInterval", []) => out.number(self.model.keyscan.into()),
            ("hardware.keyscanInterval", &[value]) => {
                self.model.keyscan = value as u8;
                #[cfg(any(feature = "host-model", feature = "rf-replay"))]
                {
                    out.side_event = Some(SideEvent::Keyscan(self.model.keyscan));
                }
                self.model.keyscan_pending = true;
            }
            ("hardware.version", []) => out.write_str("Defy-wireless ").unwrap(),
            ("hardware.firmware", []) => write!(out, "{VERSION} ").unwrap(),
            ("hardware.side_ver", []) => out.write_str("0 0 ").unwrap(),
            ("wireless.battery.left.level", []) => out.values(self.telemetry.left.level),
            ("wireless.battery.right.level", []) => out.values(self.telemetry.right.level),
            ("wireless.battery.left.status", []) => {
                #[cfg(any(feature = "host-model", feature = "rf-replay"))]
                {
                    out.side_event = Some(SideEvent::BatteryStatus(dygma_protocol::Side::Left));
                }
                out.values(self.telemetry.left.status)
            }
            ("wireless.battery.right.status", []) => {
                #[cfg(any(feature = "host-model", feature = "rf-replay"))]
                {
                    out.side_event = Some(SideEvent::BatteryStatus(dygma_protocol::Side::Right));
                }
                out.values(self.telemetry.right.status)
            }
            ("wireless.battery.savingMode", &[mode]) => {
                let mode = mode as u8;
                #[cfg(any(feature = "host-model", feature = "rf-replay"))]
                {
                    out.side_event = Some(SideEvent::BatterySaving(mode));
                }
                return self.model.settings.command(name, &[mode.into()], out);
            }
            #[cfg(feature = "spi-diagnostics")]
            ("hardware.spi", []) => {
                use crate::{diagnostic_wire::VERSION, diagnostics, wired::Port};
                const { assert!(WINDOW >= (28 + crate::diagnostic_wire::EXTRA_WORDS) * 6 + END.len()) };
                let live = self.spi_sampler.map(|sample| sample());
                out.number(if live.is_some() { VERSION } else { 1 });
                out.values(diagnostics::snapshot());
                for port in [Port::One, Port::Two] {
                    out.values(diagnostics::port(port).snapshot());
                }
                if let Some(live) = live {
                    for value in live
                        .words()
                        .into_iter()
                        .chain(diagnostics::port(Port::One).lengths())
                        .chain(diagnostics::port(Port::Two).lengths())
                    {
                        out.values([value as u16, (value >> 16) as u16]);
                    }
                }
            }
            #[cfg(feature = "settings-diagnostics")]
            ("hardware.settingsPages", []) => {
                use crate::diagnostic_wire::SettingsPages;
                match self.settings_pages {
                    SettingsPages::Unknown => out.write_str("1 unknown "),
                    SettingsPages::ReadFailed => out.write_str("1 failed "),
                    SettingsPages::Scanned { loader, blank } => {
                        let [a, b] = blank.map(|page| if page { "blank" } else { "occupied" });
                        write!(out, "1 {loader:#x} {a} {b} ")
                    }
                }
                .unwrap();
            }
            ("hardware.sideLeft", []) => out.number(self.telemetry.left.device(1)),
            ("hardware.sideRight", []) => out.number(self.telemetry.right.device(2)),
            ("hardware.chip_info", []) => {
                if let (Some([lo, hi]), Some([part, variant, package, ram, flash])) =
                    (self.id, self.chip_info)
                {
                    write!(out,"DEVICEID={hi:8x}{lo:8x}\nPART={part:x}\nVARIANT={variant:x}\nPACKAGE={package:x}\nRAM={ram}\nFLASH={flash} ").unwrap();
                }
            }
            ("hardware.chip_id", []) => {
                if let Some([lo, hi]) = self.id {
                    write!(out, "{hi:08X}{lo:08X} ").unwrap();
                }
            }
            #[cfg(feature = "first-save")]
            ("settings.save" | "settings.save confirm", []) => {
                use image::SaveState;
                if name == "settings.save confirm"
                    && !matches!(self.save_state, SaveState::Disabled | SaveState::Pending)
                {
                    self.save_state = SaveState::Pending;
                }
                out.write_str(self.save_state.reply()).unwrap();
            }
            #[cfg(feature = "key-confirm")]
            ("bootloader.reboot" | "bootloader.reboot arm" | "bootloader.reboot confirm", [])
                if let Some((key, now)) = gate =>
            {
                let result = if self.reboot_available {
                    key.command(name, now, &mut self.reboot)
                } else {
                    key.cancel();
                    "unavailable "
                };
                out.write_str(result).unwrap();
            }
            ("bootloader.reboot confirm", []) if self.reboot_available => self.reboot = true,
            ("bootloader.reboot confirm", []) => out.write_str("unavailable ").unwrap(),
            ("bootloader.reboot", []) => out
                .write_str(if self.reboot_available {
                    "ready "
                } else {
                    "unavailable "
                })
                .unwrap(),
            ("combos.state", []) => out.values(self.combo_state),
            ("capsword.state", []) => out.values(self.caps_state),
            ("autoshift.state", []) => out.values(self.auto_state),
            #[cfg(any(feature = "host-model", feature = "settings-replay"))]
            ("settings.crc", []) if self.image_state != image::State::Volatile => {
                let crc = image::LAYOUT_CRC;
                write!(out, "{crc}/{crc}").unwrap();
            }
            #[cfg(any(feature = "host-model", feature = "settings-replay"))]
            ("settings.valid?", []) if self.image_state == image::State::Saved => {
                out.write_str("true ").unwrap()
            }
            ("settings.valid?", []) => out.write_str("false ").unwrap(),
            ("settings.version", []) => out.number(1),
            ("settings.defaultLayer", []) => out.number(self.model.default_layer),
            ("settings.defaultLayer", &[value]) => self.set_default_layer(value as u8),
            ("keymap.onlyCustom", []) => out.number(self.model.only_custom as u16),
            ("keymap.onlyCustom", &[n]) if n <= 1 => self.set_only_custom(n == 1),
            ("keymap.custom", a) if let Some(mask) = self.line.transparency => {
                self.model.custom[..a.len()].copy_from_slice(a);
                self.model.transparency = mask;
                if self.model.role_end <= a.len() {
                    self.model.role_end = self.line.role_end;
                }
                self.model.keymap_dirty = true;
            }
            ("layer.state", []) => out.values((0..32).map(|i| ((self.active >> i) & 1) as u16)),
            ("layer.state", a) if a.len() <= 32 && a.iter().all(|&v| v <= 1) => {
                let mask = a
                    .iter()
                    .enumerate()
                    .fold(0u32, |acc, (i, &v)| acc | ((v as u32) << i));
                if mask >> layers != 0 {
                    return false;
                }
                self.active = mask;
                self.layer_edit = Some(LayerEdit::State);
            }
            ("layer.isActive", &[n]) if n < 32 => out
                .write_str(if self.active & (1 << n) != 0 {
                    "true "
                } else {
                    "false "
                })
                .unwrap(),
            ("layer.activate" | "layer.deactivate" | "layer.moveTo", &[n]) if n < layers => {
                self.layer_edit = Some(match name {
                    "layer.activate" => {
                        self.active |= 1 << n;
                        LayerEdit::Activate(n as u8)
                    }
                    "layer.deactivate" => {
                        self.active &= !(1 << n);
                        LayerEdit::Deactivate(n as u8)
                    }
                    _ => {
                        self.active = 1 << n;
                        LayerEdit::Move(n as u8)
                    }
                });
            }
            ("wireless.rf.power", &[level]) => {
                let power = level as u8;
                return power <= 2 && self.model.settings.command(name, &[power.into()], out);
            }
            ("macros.trigger", &[id]) if id < 128 => self.trigger = Some(id as u8),
            _ => {
                if !storage::command(name, args, out)
                    && !self.model.settings.command(name, args, out)
                {
                    return false;
                }
                if !args.is_empty() {
                    #[cfg(any(feature = "host-model", feature = "rf-replay"))]
                    if name.starts_with("led.brightness") {
                        out.side_event =
                            Some(SideEvent::Brightness(self.model.settings.brightness()));
                    }
                    self.model.scalar_changed(name, self.layer);
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests;
