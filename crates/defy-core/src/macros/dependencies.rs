use super::{Frame, PROGRAMS, Player, Step, macro_id};

#[derive(Debug, Default, PartialEq, Eq)]
pub enum StockCache {
    #[default]
    Fits,
    RetainedEnd,
    TooManyOffsets,
    UnverifiedEnd,
}

pub(crate) fn stock_cache(map: &[u8], supplied: usize) -> StockCache {
    const ENTRIES: usize = 63;
    let mut cursor = Frame::default();
    let mut previous_end = false;
    let mut offsets = 1;
    while let Some(step) = cursor.step(map) {
        let end = matches!(step, Step::End);
        if end {
            offsets += 1;
            if offsets > ENTRIES {
                return StockCache::TooManyOffsets;
            }
            if previous_end {
                return if usize::from(cursor.pos) > supplied {
                    StockCache::RetainedEnd
                } else {
                    StockCache::Fits
                };
            }
        }
        previous_end = end;
    }
    StockCache::UnverifiedEnd
}

pub(crate) struct Dependencies<'a> {
    map: &'a [u8],
    ends: [u16; PROGRAMS],
    calls: [u128; PROGRAMS],
    retained: u128,
    missing: u128,
}

impl<'a> Dependencies<'a> {
    pub(crate) fn new(map: &'a [u8], supplied: usize) -> Self {
        let mut index = Player::default();
        let mut calls = [0; PROGRAMS];
        let mut retained = 0;
        let mut missing = u128::MAX;
        for (id, edges) in calls.iter_mut().enumerate() {
            while !index.exhausted && usize::from(index.indexed) == id {
                index.index_step(map);
            }
            if index.exhausted {
                break;
            }
            let bit = 1u128 << id;
            missing &= !bit;
            if usize::from(index.ends[id]) > supplied {
                retained |= bit;
            }
            let mut frame = Frame {
                pos: index.offset(id as u8),
                ..Default::default()
            };
            while let Some(step) = frame.step(map) {
                match step {
                    Step::End => break,
                    Step::Key(code, true) | Step::Tap(code) => {
                        if let Some(target) = macro_id(code) {
                            *edges |= 1u128 << target;
                        }
                    }
                    _ => {}
                }
            }
        }
        Self {
            map,
            ends: index.ends,
            calls,
            retained,
            missing,
        }
    }

    fn program(&self, id: usize) -> Option<&[u8]> {
        let end = self.ends[id];
        if end == 0 {
            return None;
        }
        let start = if id == 0 { 0 } else { self.ends[id - 1] };
        Some(&self.map[usize::from(start)..usize::from(end)])
    }

    pub(crate) fn changed(&self, other: &[u8]) -> u128 {
        let other_index = Dependencies::new(other, other.len());
        let mut changed = 0;
        for id in 0..PROGRAMS {
            if self.program(id) != other_index.program(id) {
                changed |= 1u128 << id;
            }
        }
        changed
    }

    pub(crate) fn reachable(&self, id: u8) -> u128 {
        let mut pending = 1u128 << id;
        let mut visited = 0;
        while pending != 0 {
            let next = pending.trailing_zeros();
            visited |= 1u128 << next;
            pending = (pending | self.calls[next as usize]) & !visited;
        }
        visited
    }

    pub(crate) fn check(&self, id: u8) -> (bool, bool) {
        let visited = self.reachable(id);
        (visited & self.retained != 0, visited & self.missing != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_counts_only_instruction_ends_and_reserves_the_final_offset() {
        use StockCache::*;
        let mut table = [0; 2048];
        for count in 1..=128 {
            let pos = (count - 1) * 7;
            table[pos..pos + 7].copy_from_slice(&[12, 0, 4, 0, 0, 11, 0]);
            assert_eq!(
                stock_cache(&table, table.len()),
                if count <= 61 { Fits } else { TooManyOffsets }
            );
        }
        for bytes in [
            &[8, 4, 0][..],
            &[13, 4, 0, 0],
            &[12, 0, 0],
            &[255, 0, 0],
            &[1, 0],
        ] {
            assert_eq!(stock_cache(bytes, bytes.len()), UnverifiedEnd);
        }
        let bytes = [1, 0, 0, 2, 0, 0, 13, 4, 0, 0, 0, 255];
        assert_eq!(stock_cache(&bytes, 10), RetainedEnd);
        assert_eq!(stock_cache(&bytes, 11), Fits);
    }

    #[test]
    fn follows_taps_down_and_sequences_through_cycles_but_skips_up() {
        let map = [
            5, 210, 93, 0, 3, 210, 94, 4, 210, 95, 0, 12, 210, 92, 210, 219, 0, 0, 0,
        ];
        let graph = Dependencies::new(&map, 11);
        for id in 0..3 {
            assert_eq!(graph.check(id), (true, true));
        }
        assert_eq!(graph.check(127), (false, true));
        let graph = Dependencies::new(&map[..11], 11);
        assert_eq!(graph.check(0), (false, true));
        let graph = Dependencies::new(&[4, 210, 93, 0, 0], 4);
        assert_eq!(graph.check(0), (false, false));
    }
}
