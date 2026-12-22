//! What a key code stands for: a plain action, a packed tap-hold pair or an entry of the
//! multi-action table. [`crate::gestures`] decides between an entry's actions.

pub mod aliases;
pub mod conversion;
use aliases::Aliases;

pub use hid_reports::names::MULTI_ACTION;
const MODIFIER: u16 = 0xc011;
const LAYER: u16 = 0xc812;
const ACTIVE: usize = 70;

#[derive(Clone, Copy)]
enum Kind {
    Plain(u16),
    TapHold(u16, u16),
    MultiAction,
}

pub struct Entries {
    map: [[u16; 5]; ACTIVE],
    aliases: Aliases,
    pub timing: crate::gestures::TapHold,
}

impl Default for Entries {
    fn default() -> Self {
        let mut map = [[1; 5]; ACTIVE];
        for (entry, [tap, hold]) in map.iter_mut().zip(keyboards::BOARD.multi_actions) {
            *entry = [*tap, *hold, 1, 1, 1];
        }
        Self {
            map,
            aliases: Aliases::default(),
            timing: crate::gestures::TapHold::default(),
        }
    }
}

#[inline]
pub(crate) fn first_column(bits: u16) -> usize {
    let left = bits.trailing_zeros();
    let right = bits.leading_zeros();
    if left <= right {
        left as usize
    } else {
        15 - right as usize
    }
}

impl Entries {
    #[cfg(test)]
    pub(crate) fn set_map(&mut self, map: &[u16; 774]) {
        self.aliases.rebuild(map);
        self.replace_actions(map);
    }

    pub fn install_map(&mut self, map: &[u16; 774], aliases: &Aliases) {
        self.aliases = *aliases;
        self.replace_actions(map);
    }

    fn replace_actions(&mut self, map: &[u16; 774]) {
        for (index, &[tap, hold, a, b, c, extra]) in
            map.as_chunks::<6>().0[..ACTIVE].iter().enumerate()
        {
            if tap == u16::MAX && [hold, a, b, c, extra] == [u16::MAX; 5] {
                self.map[index..].fill([1; 5]);
                break;
            }
            self.map[index] = [tap, hold, a, b, c];
        }
    }

    #[cfg(feature = "host-model")]
    pub fn binding_actions(&self, code: u16) -> [u16; 5] {
        match self.kind(code) {
            Kind::Plain(action) => [action, 0, 0, 0, 0],
            Kind::TapHold(tap, hold) => [tap, hold, 0, 0, 0],
            Kind::MultiAction => self.map[usize::from(code - MULTI_ACTION)],
        }
    }

    /// The five actions a key code stands for; a plain code has only its tap.
    pub(crate) fn entry(&self, code: u16) -> crate::gestures::Entry {
        match self.kind(code) {
            Kind::Plain(action) => [action, 1, 1, 1, 1],
            Kind::TapHold(tap, hold) => [tap, hold, 1, 1, 1],
            Kind::MultiAction => self.map[usize::from(code - MULTI_ACTION)],
        }
    }

    fn kind(&self, code: u16) -> Kind {
        if let Some([tap, hold]) = self.aliases.actions(code) {
            return Kind::TapHold(tap, hold);
        }
        match code {
            MULTI_ACTION..=54107 => {
                let Some(&actions) = self.map.get(usize::from(code - MULTI_ACTION)) else {
                    return Kind::Plain(0);
                };
                if actions == [1; 5] {
                    return Kind::Plain(0);
                }
                if let Some(numeric) = conversion::encode(actions) {
                    if actions[0] <= 0xff {
                        return Kind::TapHold(actions[0], actions[1]);
                    }
                    return self
                        .aliases
                        .actions(numeric)
                        .map_or(Kind::Plain(numeric), |[tap, hold]| Kind::TapHold(tap, hold));
                }
                Kind::MultiAction
            }
            _ => Kind::Plain(code),
        }
    }
}
