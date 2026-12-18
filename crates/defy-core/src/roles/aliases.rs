use super::{ACTIVE, SUPER, conversion};

#[derive(Clone, Copy, Default)]
struct Entry {
    numeric: u16,
    binding: u16,
    flags: [u8; 2],
}

#[derive(Clone, Copy)]
pub(crate) struct Aliases {
    entries: [Entry; ACTIVE],
    used: usize,
}

impl Default for Aliases {
    fn default() -> Self {
        Self {
            entries: [Entry::default(); ACTIVE],
            used: 0,
        }
    }
}

pub(crate) fn store(code: u16, map: &[u16; 774]) -> u16 {
    if !(SUPER..=54107).contains(&code) {
        return code;
    }
    let [tap, hold, a, b, c, _] = map.as_chunks::<6>().0[usize::from(code - SUPER)];
    conversion::encode([tap, hold, a, b, c]).unwrap_or(code)
}

impl Aliases {
    pub(crate) fn rebuild(&mut self, map: &[u16; 774]) {
        let mut next = 0;
        for (index, &row) in map.as_chunks::<6>().0[..ACTIVE].iter().enumerate() {
            if row == [u16::MAX; 6] {
                break;
            }
            let [tap, hold, a, b, c, _] = row;
            if let Some(numeric) = conversion::registered([tap, hold, a, b, c]) {
                self.entries[next] = Entry {
                    numeric,
                    binding: SUPER + index as u16,
                    flags: [(tap >> 8) as u8, (hold >> 8) as u8],
                };
                next += 1;
            }
        }
        // Stock overwrites the compact prefix and still searches the old tail.
        self.used = self.used.max(next);
    }

    fn find(&self, numeric: u16) -> Option<&Entry> {
        self.entries[..self.used]
            .iter()
            .find(|entry| entry.numeric == numeric)
    }

    pub(crate) fn read(&self, code: u16) -> u16 {
        if conversion::is_qukey(code)
            && let Some(entry) = self.find(code)
        {
            return entry.binding;
        }
        code
    }

    pub(super) fn actions(&self, code: u16) -> Option<[u16; 2]> {
        if !conversion::is_qukey(code) {
            return None;
        }
        conversion::decode(code, self.find(code).map_or([0; 2], |e| e.flags))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_can_convert_rows_beyond_the_active_lookup() {
        let mut map = [u16::MAX; 774];
        let row = [0x0804, 224, 1, 1, 1, 1];
        for index in [1, ACTIVE, 127, 128] {
            map.as_chunks_mut::<6>().0[index] = row;
        }
        let mut aliases = Aliases::default();
        aliases.rebuild(&map);
        for id in [SUPER + 1, SUPER + ACTIVE as u16, SUPER + 127] {
            assert_eq!(store(id, &map), 0xc095);
        }
        assert_eq!(store(SUPER + 128, &map), SUPER + 128);
        assert_eq!(aliases.read(0xc095), 0xc095);
        assert_eq!(aliases.actions(0xc095), Some([4, 224]));
        map[..6].copy_from_slice(&row);
        aliases.rebuild(&map);
        assert_eq!(aliases.read(0xc095), SUPER);
        assert_eq!(aliases.actions(0xc095), Some([0x0804, 224]));
    }
}
