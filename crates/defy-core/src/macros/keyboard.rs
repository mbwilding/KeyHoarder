use crate::keyboard::hid_modifiers;

#[derive(Clone, Copy, Default)]
struct Overlay {
    down: [u8; 29],
    up: [u8; 29],
    changed: u32,
    latched: u8,
    cancelled: u8,
}

impl Overlay {
    fn update(&mut self, byte: usize, bits: u8, pressed: bool) {
        if bits == 0 {
            return;
        }
        self.changed |= 1 << byte;
        if pressed {
            self.down[byte] |= bits;
            self.up[byte] &= !bits;
        } else {
            self.down[byte] &= !bits;
            self.up[byte] |= bits;
            if byte == 0 {
                self.latched &= !bits;
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct MacroKeyboard {
    working: Overlay,
    visible: Overlay,
    requested: u8,
    allowed: Option<u8>,
    last: u8,
    report: Option<(u8, u8)>,
}

impl MacroKeyboard {
    pub(super) fn edge(&mut self, raw: u16, pressed: bool, mask: u8) {
        let usage = raw as u8;
        let flags = (raw >> 8) as u8;
        let modifier = (0xe0..=0xe7).contains(&usage);
        let allowed = self.allowed.get_or_insert(mask);
        if pressed {
            if self.last == 0 {
                *allowed = 0;
            }
            *allowed |= flags;
            if !modifier {
                self.requested |= flags;
                self.last = usage;
            }
        } else {
            *allowed &= !flags;
            if !modifier {
                self.working.cancelled |= flags;
                self.requested &= !flags;
                if self.last == usage {
                    self.last = 0;
                }
            }
        }

        if !pressed || modifier {
            self.working.update(0, hid_modifiers(flags), pressed);
        }
        if modifier {
            self.working.update(0, 1 << (usage - 0xe0), pressed);
        } else if usage <= 0xdd {
            self.working
                .update(1 + usize::from(usage / 8), 1 << (usage % 8), pressed);
        }
    }

    pub(super) fn send(&mut self, mask: u8, physical: u8) {
        let allowed = self.allowed.take().unwrap_or(mask);
        self.working
            .update(0, hid_modifiers(self.requested & allowed), true);
        // Even a duplicate report applies modifiers for the rest of the macro.
        self.working.latched |= hid_modifiers(physical & !self.working.cancelled & allowed);
        self.visible = self.working;
        self.report = Some((allowed, core::mem::take(&mut self.last)));
    }

    pub(crate) fn dirty(&self) -> bool {
        self.allowed.is_some()
    }

    pub(crate) fn cancelled(&self) -> u8 {
        self.visible.cancelled
    }

    pub(crate) fn active(&self) -> bool {
        self.report.is_some() || self.visible.changed != 0 || self.visible.latched != 0
    }

    pub(crate) fn apply(
        &mut self,
        keys: &mut [u8; 29],
        requested: u8,
        mask: &mut u8,
    ) -> Option<u8> {
        let mut changed = self.visible.changed;
        while changed != 0 {
            let i = changed.trailing_zeros() as usize;
            changed &= changed - 1;
            self.visible.up[i] &= keys[i];
            self.working.up[i] &= keys[i];
            keys[i] = (keys[i] & !self.visible.up[i]) | self.visible.down[i];
        }
        self.visible.cancelled &= requested;
        self.working.cancelled &= requested;
        let held = hid_modifiers(requested);
        self.visible.latched &= held;
        self.working.latched &= held;
        keys[0] |= self.visible.latched;
        let (allowed, last) = self.report.take()?;
        *mask = allowed;
        Some(last)
    }
}
