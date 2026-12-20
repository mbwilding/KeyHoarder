//! What a key code stands for: a plain action, a packed tap-hold pair or an entry of the
//! multi-action table. [`crate::gestures`] decides between an entry's actions.

pub mod aliases;
pub mod conversion;
use aliases::Aliases;

pub const SUPER: u16 = 53980;
const MODIFIER: u16 = 0xc011;
const LAYER: u16 = 0xc812;
const ACTIVE: usize = 70;

#[derive(Clone, Copy)]
enum Role {
    Plain(u16),
    Dual(u16, u16),
    Super,
}

pub struct Roles {
    map: [[u16; 5]; ACTIVE],
    aliases: Aliases,
    pub timing: crate::gestures::Timing,
}

impl Default for Roles {
    fn default() -> Self {
        Self {
            map: [[1; 5]; ACTIVE],
            aliases: Aliases::default(),
            timing: crate::gestures::Timing::default(),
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

impl Roles {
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
        match self.role(code) {
            Role::Plain(action) => [action, 0, 0, 0, 0],
            Role::Dual(tap, hold) => [tap, hold, 0, 0, 0],
            Role::Super => self.map[usize::from(code - SUPER)],
        }
    }

    /// The five actions a key code stands for; a plain code has only its tap.
    pub(crate) fn entry(&self, code: u16) -> crate::gestures::Entry {
        match self.role(code) {
            Role::Plain(action) => [action, 1, 1, 1, 1],
            Role::Dual(tap, hold) => [tap, hold, 1, 1, 1],
            Role::Super => self.map[usize::from(code - SUPER)],
        }
    }

    fn role(&self, code: u16) -> Role {
        if let Some([tap, hold]) = self.aliases.actions(code) {
            return Role::Dual(tap, hold);
        }
        match code {
            SUPER..=54107 => {
                let Some(&actions) = self.map.get(usize::from(code - SUPER)) else {
                    return Role::Plain(0);
                };
                if actions == [1; 5] {
                    return Role::Plain(0);
                }
                if let Some(numeric) = conversion::encode(actions) {
                    return self
                        .aliases
                        .actions(numeric)
                        .map_or(Role::Plain(numeric), |[tap, hold]| Role::Dual(tap, hold));
                }
                Role::Super
            }
            _ => Role::Plain(code),
        }
    }
}
