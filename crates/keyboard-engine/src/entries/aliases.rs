use super::{ACTIVE, MULTI_ACTION, conversion};

#[derive(Clone, Copy, Default)]
struct Entry {
    numeric: u16,
    binding: u16,
    flags: [u8; 2],
}

#[derive(Clone, Copy)]
pub struct Aliases {
    entries: [Entry; ACTIVE],
    used: usize,
}

#[derive(Default)]
pub struct Rebuild {
    row: u8,
    next: u8,
}

impl Default for Aliases {
    fn default() -> Self {
        Self::new()
    }
}

pub fn store(code: u16, map: &[u16; 774]) -> u16 {
    if !(MULTI_ACTION..=54107).contains(&code) {
        return code;
    }
    let [tap, hold, a, b, c, _] = map.as_chunks::<6>().0[usize::from(code - MULTI_ACTION)];
    // Only a flagged tap needs a table lookup. Keep ordinary references distinct from packed keys.
    if tap <= 0xff {
        return code;
    }
    conversion::encode([tap, hold, a, b, c]).unwrap_or(code)
}

impl Aliases {
    pub const fn new() -> Self {
        Self {
            entries: [Entry {
                numeric: 0,
                binding: 0,
                flags: [0; 2],
            }; ACTIVE],
            used: 0,
        }
    }

    #[cfg(any(test, feature = "host-model"))]
    pub fn rebuild(&mut self, map: &[u16; 774]) {
        let mut cursor = Rebuild::default();
        while self.rebuild_step(map, &mut cursor) {}
    }

    pub fn rebuild_step(&mut self, map: &[u16; 774], cursor: &mut Rebuild) -> bool {
        let start = usize::from(cursor.row);
        let mut budget = 8;
        let mut next = usize::from(cursor.next);
        cursor.row = ACTIVE as u8;
        for (i, row) in map.as_chunks::<6>().0[..ACTIVE]
            .iter()
            .enumerate()
            .skip(start)
        {
            match row[2] {
                1 if row[0] > 0xff => (),
                u16::MAX if *row == [u16::MAX; 6] => break,
                _ => continue,
            }
            if budget == 0 {
                cursor.row = i as u8;
                break;
            }
            budget -= 1;
            let [tap, hold, a, b, c, _] = *row;
            if let Some(numeric) = conversion::registered([tap, hold, a, b, c]) {
                self.entries[next] = Entry {
                    numeric,
                    binding: MULTI_ACTION + i as u16,
                    flags: [(tap >> 8) as u8, (hold >> 8) as u8],
                };
                next += 1;
            }
        }
        cursor.next = next as u8;
        self.used = next;
        usize::from(cursor.row) < ACTIVE
    }

    fn find(&self, numeric: u16) -> Option<&Entry> {
        self.entries[..self.used]
            .iter()
            .find(|entry| entry.numeric == numeric)
    }

    pub fn read(&self, code: u16) -> u16 {
        if conversion::is_tap_hold(code)
            && let Some(entry) = self.find(code)
        {
            return entry.binding;
        }
        code
    }

    pub(super) fn actions(&self, code: u16) -> Option<[u16; 2]> {
        if !conversion::is_tap_hold(code) {
            return None;
        }
        conversion::decode(code, self.find(code).map_or([0; 2], |e| e.flags))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_rebuild_preserves_binding_indices_and_stops_at_the_first_erased_row() {
        for stop in 0..=ACTIVE {
            let mut map = [0; 774];
            let rows = map.as_chunks_mut::<6>().0;
            for (i, row) in rows.iter_mut().take(ACTIVE).enumerate() {
                if i % 3 != 0 {
                    *row = [0x804 + i as u16, 224, 1, 1, 1, 1];
                }
            }
            rows[stop] = [u16::MAX; 6];
            let mut aliases = Aliases::default();
            let mut cursor = Rebuild::default();
            while aliases.rebuild_step(&map, &mut cursor) {
                assert!(cursor.next.is_multiple_of(8));
            }
            for i in 0..ACTIVE {
                let code = store(MULTI_ACTION + i as u16, &map);
                if i % 3 != 0 && i != stop {
                    let expected = if i < stop {
                        MULTI_ACTION + i as u16
                    } else {
                        code
                    };
                    assert_eq!(aliases.read(code), expected);
                }
            }
        }
    }

    #[test]
    fn storage_can_convert_rows_beyond_the_active_lookup() {
        let mut map = [u16::MAX; 774];
        let row = [0x0804, 224, 1, 1, 1, 1];
        for index in [1, ACTIVE, 127, 128] {
            map.as_chunks_mut::<6>().0[index] = row;
        }
        let mut aliases = Aliases::default();
        aliases.rebuild(&map);
        for id in [
            MULTI_ACTION + 1,
            MULTI_ACTION + ACTIVE as u16,
            MULTI_ACTION + 127,
        ] {
            assert_eq!(store(id, &map), 0xc095);
        }
        assert_eq!(store(MULTI_ACTION + 128, &map), MULTI_ACTION + 128);
        assert_eq!(aliases.read(0xc095), 0xc095);
        assert_eq!(aliases.actions(0xc095), Some([4, 224]));
        map[..6].copy_from_slice(&row);
        aliases.rebuild(&map);
        assert_eq!(aliases.read(0xc095), MULTI_ACTION);
        assert_eq!(aliases.actions(0xc095), Some([0x0804, 224]));
    }
}
