//! Disposable RAM model. The two staging pages and isolated marker page have no device addresses.
use super::{Error, SIZE, restore};

const PRIMARY: u32 = u32::MAX;
const STAGED: u32 = PRIMARY - 1;
const WORD: usize = 4;

#[derive(Clone)]
pub struct Journal {
    primary: [u8; SIZE],
    staged: [u8; SIZE],
    marker: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Complete,
    Interrupted,
}

impl Journal {
    pub fn new(primary: [u8; SIZE]) -> Result<Self, Error> {
        restore(&primary)?;
        Ok(Self {
            primary,
            staged: [0xff; SIZE],
            marker: PRIMARY,
        })
    }

    pub fn selected(&self) -> &[u8; SIZE] {
        match self.marker {
            PRIMARY => &self.primary,
            STAGED => &self.staged,
            _ => unreachable!(),
        }
    }

    /// Return false at a word boundary to simulate losing power and all volatile state.
    pub fn install(
        &mut self,
        candidate: &[u8; SIZE],
        mut keep_running: impl FnMut(&Self) -> bool,
    ) -> Result<Outcome, Error> {
        restore(candidate)?;
        if self.resume(&mut keep_running) == Outcome::Interrupted {
            return Ok(Outcome::Interrupted);
        }
        if self.primary == *candidate {
            return Ok(Outcome::Complete);
        }
        if !self.replace(Some(candidate), &mut keep_running) {
            return Ok(Outcome::Interrupted);
        }
        assert!(&self.staged == candidate);
        self.marker = STAGED;
        if !keep_running(self) {
            return Ok(Outcome::Interrupted);
        }
        Ok(self.resume(keep_running))
    }

    pub fn resume(&mut self, mut keep_running: impl FnMut(&Self) -> bool) -> Outcome {
        if self.marker == STAGED {
            if self.primary != self.staged && !self.replace(None, &mut keep_running) {
                return Outcome::Interrupted;
            }
            assert!(self.primary == self.staged);
            self.marker = PRIMARY;
            if !keep_running(self) {
                return Outcome::Interrupted;
            }
        }
        Outcome::Complete
    }

    fn replace(
        &mut self,
        candidate: Option<&[u8; SIZE]>,
        keep_running: &mut impl FnMut(&Self) -> bool,
    ) -> bool {
        for offset in (0..SIZE).step_by(WORD) {
            let target = if candidate.is_some() {
                &mut self.staged
            } else {
                &mut self.primary
            };
            target[offset..offset + WORD].fill(0xff);
            if !keep_running(self) {
                return false;
            }
        }
        for offset in (WORD..SIZE).step_by(WORD).chain([0]) {
            let range = offset..offset + WORD;
            if let Some(bytes) = candidate {
                self.staged[range.clone()].copy_from_slice(&bytes[range]);
            } else {
                self.primary[range.clone()].copy_from_slice(&self.staged[range]);
            }
            if !keep_running(self) {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Outcome::*, *};
    use crate::focus::{
        Focus,
        image::{save, tests::send},
    };

    const SWITCH: usize = 2 * SIZE / WORD + 1;

    fn fixture() -> ([u8; SIZE], [u8; SIZE]) {
        let mut focus = Focus::default();
        let mut old = [0x5a; SIZE];
        old[..WORD].fill(0xff);
        save(&mut focus, &mut old).unwrap();
        let mut new = old;
        send(&mut focus, "settings.defaultLayer 3");
        send(&mut focus, "led.brightness 17");
        send(&mut focus, "macros.map 3 4 0");
        save(&mut focus, &mut new).unwrap();
        (old, new)
    }

    #[test]
    fn every_cut_selects_the_complete_old_or_new_image_even_during_recovery() {
        let (old, new) = fixture();
        let mut journal = Journal::new(new).unwrap();
        assert_eq!(journal.install(&old, |_| true), Ok(Complete));
        let mut step = 0;
        let result = journal.install(&new, |cut| {
            step += 1;
            let expected = if step < SWITCH { &old } else { &new };
            assert!(cut.selected() == expected, "cut {step}");
            if step == SWITCH {
                let mut restart = cut.clone();
                let mut count = 0;
                assert_eq!(
                    restart.resume(|second| {
                        count += 1;
                        assert!(second.selected() == &new, "second cut {count}");
                        true
                    }),
                    Complete
                );
                assert_eq!(count, SWITCH);
                assert!(restart.primary == new);
            }
            true
        });
        assert_eq!(result, Ok(Complete));
        assert_eq!(step, 2 * SWITCH);
        assert!(journal.primary == new);
        assert_eq!(journal.install(&new, |_| panic!("unchanged")), Ok(Complete));
    }

    #[test]
    fn a_new_save_after_power_loss_finishes_any_committed_copy_first() {
        let (old, new) = fixture();
        for stop in [
            1,
            SWITCH - 1,
            SWITCH,
            SWITCH + 1,
            SWITCH + SIZE / WORD,
            SWITCH * 2 - 1,
            SWITCH * 2,
        ] {
            let mut journal = Journal::new(old).unwrap();
            let mut step = 0;
            assert_eq!(
                journal.install(&new, |_| {
                    step += 1;
                    step != stop
                }),
                Ok(Interrupted)
            );
            let expected = if stop < SWITCH { &old } else { &new };
            assert!(journal.selected() == expected);
            let mut third = *expected;
            third[0] = 7;
            assert_eq!(
                journal.install(&third, |cut| {
                    assert!(cut.selected() == expected || cut.selected() == &third);
                    true
                }),
                Ok(Complete)
            );
            assert!(journal.primary == third);
        }
    }

    #[test]
    fn invalid_images_never_start_a_transaction() {
        let (old, _) = fixture();
        let erased = [0xff; SIZE];
        assert!(Journal::new(erased).is_err());
        let mut journal = Journal::new(old).unwrap();
        assert!(journal.install(&erased, |_| panic!("invalid")).is_err());
        assert!(journal.selected() == &old);
    }
}
