use super::{Frame, PROGRAMS, Player, Step, macro_id};

pub(crate) struct Dependencies {
    calls: [u128; PROGRAMS],
    retained: u128,
    missing: u128,
}

impl Dependencies {
    pub(crate) fn new(map: &[u8], supplied: usize) -> Self {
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
            calls,
            retained,
            missing,
        }
    }

    pub(crate) fn check(&self, id: u8) -> (bool, bool) {
        let mut pending = 1u128 << id;
        let mut visited = 0;
        while pending != 0 {
            let next = pending.trailing_zeros();
            visited |= 1u128 << next;
            pending = (pending | self.calls[next as usize]) & !visited;
        }
        (visited & self.retained != 0, visited & self.missing != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
