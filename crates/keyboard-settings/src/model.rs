use super::*;

mod record;
pub use record::{LAYER_NAME_BYTES, LAYER_NAMES_COUNT, MAX_RECORD};

pub struct Model {
    pub(crate) settings: Settings,
    pub(crate) lighting: LightingEdits,
    pub(crate) custom: [u16; 800],
    pub(crate) transparency: Transparency,
    pub(crate) only_custom: bool,
    pub(crate) default_layer: u16,
    pub(crate) combo_dirty: bool,
    pub(crate) role_map_dirty: bool,
    pub(crate) role_end: usize,
    pub(crate) pending_role_end: usize,
    pub(crate) aliases: Aliases,
    pub(crate) remap_remaining: Option<Remap>,
    pub(crate) role_dirty: bool,
    pub(crate) pointer_dirty: bool,
    pub(crate) idle_dirty: bool,
    pub(crate) shift_dirty: bool,
    pub(crate) macro_dirty: bool,
    pub(crate) keymap_dirty: bool,
    pub(crate) keyscan: u8,
    pub(crate) keyscan_pending: bool,
    pub(crate) alias_rewrites: bool,
    pub(crate) layer_names: [[u8; LAYER_NAME_BYTES]; LAYER_NAMES_COUNT],
}

impl Default for Model {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            lighting: LightingEdits::default(),
            custom: core::array::from_fn(|i| if i < 160 { default_code(i) } else { 0 }),
            transparency: Transparency::default(),
            only_custom: false,
            default_layer: 0,
            combo_dirty: false,
            role_map_dirty: false,
            role_end: 0,
            pending_role_end: 0,
            aliases: Aliases::default(),
            remap_remaining: None,
            role_dirty: false,
            pointer_dirty: false,
            idle_dirty: false,
            shift_dirty: false,
            macro_dirty: false,
            keymap_dirty: false,
            keyscan: 15,
            keyscan_pending: false,
            alias_rewrites: false,
            layer_names: [[0; LAYER_NAME_BYTES]; LAYER_NAMES_COUNT],
        }
    }
}

impl Model {
    /// Only custom layers and the default layer, as stored.
    pub fn layout(&self) -> (bool, u16) {
        (self.only_custom, self.default_layer)
    }

    pub fn set_layout(&mut self, only_custom: bool, default_layer: u16) {
        self.only_custom = only_custom;
        self.default_layer = default_layer;
        self.keymap_dirty = true;
    }

    pub fn keyscan(&self) -> u8 {
        self.keyscan
    }

    pub fn set_keyscan(&mut self, interval: u8) {
        self.keyscan = interval;
        self.keyscan_pending = true;
    }

    pub fn take_keyscan_interval(&mut self) -> Option<u8> {
        core::mem::take(&mut self.keyscan_pending).then_some(self.keyscan)
    }

    pub fn apply_lighting(&mut self, display: &mut Display) {
        let edits = core::mem::take(&mut self.lighting);
        if edits.palette {
            display.set_palette(&self.settings.palette);
        }
        if edits.colors {
            display.set_colors(&self.settings.colors);
        }
        if edits.brightness {
            let [wired, wireless] = self.settings.brightness();
            display.set_brightness(wired, wireless);
        }
        if edits.mode {
            const FADE: usize = Settings::scalar_index("led.fade");
            display.set_mode(self.settings.mode, self.settings.scalar_at(FADE) != 0);
        }
    }

    pub fn apply_macro_map(
        &mut self,
        keyboard: &mut Keyboard,
        mut emit: impl FnMut(Output),
    ) -> bool {
        if !core::mem::take(&mut self.macro_dirty) {
            return false;
        }
        keyboard.replace_macros(&self.settings.macros, &mut emit);
        true
    }

    /// Apply changed settings to the engine, except the keymap.
    pub fn apply_settings(&mut self, keyboard: &mut Keyboard, emit: &mut impl FnMut(Output)) {
        while self.remap_step() {}
        macro_rules! get {
            ($name:literal) => {
                self.settings
                    .scalar_at(const { Settings::scalar_index($name) })
            };
        }
        if core::mem::take(&mut self.combo_dirty) {
            keyboard.combos.configure(
                &self.settings.combos,
                get!("combos.window"),
                get!("combos.idleTime"),
            );
        }
        if core::mem::take(&mut self.role_map_dirty) {
            keyboard
                .roles
                .install_map(&self.settings.superkeys, &self.aliases);
        }
        if core::mem::take(&mut self.role_dirty) {
            keyboard.roles.configure(
                [
                    get!("qukeys.holdTimeout"),
                    get!("qukeys.overlapThreshold"),
                    get!("qukeys.minimumHoldTime"),
                    get!("qukeys.minimumPriorInterval"),
                ],
                [
                    get!("superkeys.waitfor"),
                    get!("superkeys.timeout"),
                    get!("superkeys.repeat"),
                    get!("superkeys.holdstart"),
                    get!("superkeys.overlap"),
                ],
            );
        }
        if core::mem::take(&mut self.pointer_dirty) {
            keyboard.pointer.configure([
                get!("mouse.speed"),
                get!("mouse.speedDelay"),
                get!("mouse.accelSpeed"),
                get!("mouse.accelDelay"),
                get!("mouse.wheelSpeed"),
                get!("mouse.wheelDelay"),
                get!("mouse.speedLimit"),
            ]);
        }
        if core::mem::take(&mut self.idle_dirty) {
            keyboard.idle.configure(
                get!("idleleds.time_limit"),
                get!("idleleds.wireless"),
                (get!("idleleds.true_sleep") != 0).then(|| get!("idleleds.true_sleep_time")),
            );
        }
        if core::mem::take(&mut self.shift_dirty) {
            keyboard.shift.configure(
                get!("autoshift.enabled") != 0,
                get!("autoshift.timeout"),
                get!("capsword.enabled") != 0,
                get!("capsword.timeout"),
                get!("capsword.continuation") as u8,
            );
        }
        self.apply_macro_map(keyboard, &mut *emit);
    }

    pub fn apply_keymap(&mut self, keyboard: &mut Keyboard) {
        if core::mem::take(&mut self.keymap_dirty) {
            keyboard.install_keymap(&self.custom, self.only_custom, self.transparency);
        }
    }

    /// Restore old aliases and re-encode a bounded slice before publishing the map.
    #[inline(never)]
    pub fn remap_step(&mut self) -> bool {
        let end = match &mut self.remap_remaining {
            None => return false,
            Some(Remap::Keys(end)) => *end,
            Some(Remap::Aliases(cursor)) => {
                if self.aliases.rebuild_step(&self.settings.superkeys, cursor) {
                    return true;
                }
                self.remap_remaining = None;
                return false;
            }
        };
        let start = end.saturating_sub(8);
        for code in &mut self.custom[start..end] {
            let binding = self.aliases.read(*code);
            self.alias_rewrites |= binding != *code;
            let next = aliases::store(binding, &self.settings.superkeys);
            self.keymap_dirty |= next != *code;
            *code = next;
        }
        if start == 0 {
            let mut cursor = aliases::Rebuild::default();
            if !self
                .aliases
                .rebuild_step(&self.settings.superkeys, &mut cursor)
            {
                self.remap_remaining = None;
                return false;
            }
            self.remap_remaining = Some(Remap::Aliases(cursor));
        } else {
            self.remap_remaining = Some(Remap::Keys(start));
        }
        true
    }

    /// Marks what a changed setting needs re-applied.
    pub(crate) fn scalar_changed(&mut self, name: &str) {
        self.idle_dirty |= name.starts_with("idleleds.");
        self.lighting.brightness |= name.starts_with("led.brightness");
        self.lighting.mode |= matches!(name, "led.mode" | "led.fade");
        if name == "superkeys.map" {
            self.role_map_dirty = true;
            self.remap_remaining = Some(Remap::Keys(self.role_end));
        } else if name.starts_with("superkeys.") {
            self.settings.check_superkeys();
            self.role_dirty = true;
        } else if name.starts_with("qukeys.") {
            if name == "qukeys.minimumHoldTime" {
                self.settings.mirror_minimum_hold();
            }
            self.role_dirty = true;
        }
        self.pointer_dirty |= name.starts_with("mouse.");
        self.combo_dirty |= name.starts_with("combos.");
        self.shift_dirty |= name.starts_with("capsword.") || name.starts_with("autoshift.");
    }

    pub fn scalar_count() -> usize {
        Settings::COUNT
    }

    /// The stable name, minimum and maximum of a scalar setting.
    pub fn scalar_info(index: usize) -> Option<(&'static str, u16, u16)> {
        Settings::field(index)
    }

    pub fn scalar(&self, index: usize) -> Option<u16> {
        (index < Settings::COUNT).then(|| self.settings.scalar_at(index))
    }

    /// Strict typed write: out of range values are rejected rather than clamped.
    pub fn set_scalar(&mut self, index: usize, value: u16) -> Result<(), Rejected> {
        let (name, min, max) = Settings::field(index).ok_or(Rejected)?;
        if !(min..=max).contains(&value) || (name == "wireless.rf.power" && value > 2) {
            return Err(Rejected);
        }
        self.settings.set_scalar_at(index, value);
        self.scalar_changed(name);
        Ok(())
    }

    /// Write keys from `offset`, in raw key codes. Writing from zero in order matches a
    /// whole keymap upload, including the Superkey boundary used to refresh aliases.
    pub fn set_keys(&mut self, offset: usize, keys: &[u16]) -> Result<(), Rejected> {
        let end = offset
            .checked_add(keys.len())
            .filter(|&e| e <= self.custom.len())
            .ok_or(Rejected)?;
        if offset == 0 {
            self.pending_role_end = 0;
        }
        for (i, &key) in keys.iter().enumerate() {
            let at = offset + i;
            self.transparency.set(at, key);
            self.custom[at] = aliases::store(key, &self.settings.superkeys);
            if conversion::is_qukey(key) || (SUPER..=54107).contains(&key) {
                self.pending_role_end = at + 1;
            }
        }
        if self.role_end <= end {
            self.role_end = self.pending_role_end;
        }
        self.keymap_dirty = true;
        Ok(())
    }

    pub fn set_superkeys(&mut self, offset: usize, words: &[u16]) -> Result<(), Rejected> {
        let slot = self
            .settings
            .superkeys
            .get_mut(offset..offset + words.len())
            .ok_or(Rejected)?;
        slot.copy_from_slice(words);
        self.scalar_changed("superkeys.map");
        Ok(())
    }

    pub fn set_macros(&mut self, offset: usize, bytes: &[u8]) -> Result<(), Rejected> {
        let slot = self
            .settings
            .macros
            .get_mut(offset..offset + bytes.len())
            .ok_or(Rejected)?;
        slot.copy_from_slice(bytes);
        self.macro_dirty = true;
        Ok(())
    }

    pub fn set_palette(&mut self, offset: usize, bytes: &[u8]) -> Result<(), Rejected> {
        let slot = self
            .settings
            .palette
            .get_mut(offset..offset + bytes.len())
            .ok_or(Rejected)?;
        slot.copy_from_slice(bytes);
        self.lighting.palette = true;
        Ok(())
    }

    pub fn set_colors(&mut self, offset: usize, bytes: &[u8]) -> Result<(), Rejected> {
        let slot = self
            .settings
            .colors
            .get_mut(offset..offset + bytes.len())
            .ok_or(Rejected)?;
        slot.copy_from_slice(bytes);
        self.lighting.colors = true;
        Ok(())
    }

    /// Combo upload: the first combo index, then entries.
    pub fn set_combos(&mut self, args: &[u16]) -> Result<(), Rejected> {
        if !(1..=289).contains(&args.len()) {
            return Err(Rejected);
        }
        crate::combos::upload(&mut self.settings.combos, args[0], &args[1..]);
        self.scalar_changed("combos.map");
        Ok(())
    }

    pub fn set_mode(&mut self, mode: u8) -> Result<(), Rejected> {
        if mode > 10 {
            return Err(Rejected);
        }
        self.settings.mode = mode;
        self.scalar_changed("led.mode");
        Ok(())
    }

    /// The user-facing key code at a keymap position.
    pub fn key(&self, index: usize) -> Option<u16> {
        self.custom.get(index).map(|&code| self.aliases.read(code))
    }

    pub fn superkeys(&self) -> &[u16] {
        &self.settings.superkeys
    }

    pub fn combos(&self) -> &[u16] {
        &self.settings.combos
    }

    pub fn macros(&self) -> &[u8] {
        &self.settings.macros
    }

    pub fn palette(&self) -> &[u8] {
        &self.settings.palette
    }

    pub fn colors(&self) -> &[u8] {
        &self.settings.colors
    }

    pub fn mode(&self) -> u8 {
        self.settings.mode
    }

    /// Raw combo table words, as stored rather than in the upload form.
    pub fn set_combo_words(&mut self, offset: usize, words: &[u16]) -> Result<(), Rejected> {
        let slot = self
            .settings
            .combos
            .get_mut(offset..offset + words.len())
            .ok_or(Rejected)?;
        slot.copy_from_slice(words);
        self.scalar_changed("combos.map");
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rejected;
