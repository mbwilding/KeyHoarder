//! Disposable RAM model. The two staging pages and isolated marker page have no device addresses.
use super::{Error, SIZE, restore};

mod cooperative;
mod pending;
#[cfg(any(test, feature = "settings-replay"))]
pub mod volume;
pub use pending::{Operation, Pending};
mod validation;
#[cfg(any(test, feature = "settings-replay"))]
pub(super) fn validate(data: &[u8; SIZE]) -> Result<(), Error> {
    let mut step = validation::Validation::Scalars(0);
    while let Some(next) = step.advance(data)? {
        step = next;
    }
    Ok(())
}
pub use cooperative::{Controller, Progress, Runtime, Session};

const PRIMARY: [u8; WORD] = u32::MAX.to_le_bytes();
const STAGED: [u8; WORD] = [0xa5; WORD];
const WORD: usize = 4;

#[derive(Clone)]
pub struct Journal {
    primary: [u8; SIZE],
    staged: [u8; SIZE],
    marker: [u8; WORD],
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Complete,
    Interrupted,
}

impl Journal {
    fn erased() -> Self {
        Self {
            primary: [0xff; SIZE],
            staged: [0xff; SIZE],
            marker: PRIMARY,
        }
    }

    #[inline(never)]
    fn seed(&mut self) {
        super::save(&mut super::Focus::default(), &mut self.primary).unwrap();
    }

    #[inline(never)]
    pub fn factory() -> Self {
        let mut journal = Self::erased();
        journal.seed();
        journal
    }

    pub fn factory_in(slot: &mut core::mem::MaybeUninit<Self>) -> &mut Self {
        let journal = slot.write(Self::erased());
        journal.seed();
        journal
    }

    pub fn new(primary: [u8; SIZE]) -> Result<Self, Error> {
        restore(&primary)?;
        Ok(Self {
            primary,
            staged: [0xff; SIZE],
            marker: PRIMARY,
        })
    }

    #[cfg(not(target_os = "none"))]
    pub fn from_parts(
        primary: [u8; SIZE],
        staged: [u8; SIZE],
        marker: [u8; WORD],
    ) -> Result<Self, Error> {
        restore(Self::select(&primary, &staged, marker)?)?;
        Ok(Self {
            primary,
            staged,
            marker,
        })
    }

    fn select<'a>(
        primary: &'a [u8; SIZE],
        staged: &'a [u8; SIZE],
        marker: [u8; WORD],
    ) -> Result<&'a [u8; SIZE], Error> {
        match marker {
            PRIMARY => Ok(primary),
            STAGED => Ok(staged),
            _ => Err(Error::InvalidMarker),
        }
    }

    pub fn recovering(&self) -> bool {
        self.marker == STAGED
    }

    /// The two pages a stock reader sees even when staging is selected.
    #[cfg(feature = "settings-replay")]
    pub fn primary(&self) -> &[u8; SIZE] {
        &self.primary
    }

    pub fn selected(&self) -> &[u8; SIZE] {
        Self::select(&self.primary, &self.staged, self.marker).unwrap()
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
        image::{save, tests::send, writer::Input},
    };

    const SWITCH: usize = 2 * SIZE / WORD + 1;

    pub(super) fn fixture() -> ([u8; SIZE], [u8; SIZE]) {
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
    fn reserved_journal_matches_factory_even_after_reuse() {
        let mut slot = core::mem::MaybeUninit::new(Journal {
            primary: [0; SIZE],
            staged: [0; SIZE],
            marker: STAGED,
        });
        let journal = Journal::factory_in(&mut slot);
        assert!(journal.selected() == Journal::factory().selected());
        assert!(!journal.recovering());
        assert!(journal.staged == [0xff; SIZE]);
    }

    #[test]
    fn reserved_runtime_opens_only_valid_selected_bytes_and_retries_after_errors() {
        let (old, new) = fixture();
        let torn = [0xff; SIZE];
        let mut slot = core::mem::MaybeUninit::uninit();
        for (primary, staged, marker, selected) in [
            (&old, &torn, PRIMARY, &old),
            (&torn, &new, STAGED, &new),
            (&new, &new, STAGED, &new),
        ] {
            let mut runtime = Runtime::default();
            assert_eq!(
                runtime.open_parts(&mut slot, &old, &new, [0; WORD]).err(),
                Some(Error::InvalidMarker)
            );
            assert_eq!(
                runtime.open_parts(&mut slot, &torn, &torn, marker).err(),
                restore(&torn).err()
            );
            let (focus, mut controller) = runtime
                .open_parts(&mut slot, primary, staged, marker)
                .unwrap();
            assert_eq!(controller.journal().recovering(), marker == STAGED);
            assert!(controller.journal().selected() == selected);
            controller.request_reset();
            assert!((0..512).any(|now| {
                match controller.poll(&mut Input::Live(focus), now) {
                    Progress::More => false,
                    Progress::ResetReady => true,
                    step => panic!("{step:?}"),
                }
            }));
            assert!(!controller.journal().recovering());
            assert!(controller.journal().selected() == selected);
            assert_eq!(
                runtime.open_parts(&mut slot, &old, &new, marker).err(),
                Some(Error::AlreadyOpen)
            );
        }
    }

    #[test]
    fn partial_marker_programs_and_erases_never_select_a_copy() {
        let (old, new) = fixture();
        let staged = u32::from_le_bytes(STAGED);
        let changed = !staged;
        assert_eq!(changed.count_ones(), 16);
        let mut bits = changed;
        let mut rejected = 0;
        loop {
            bits = (bits - 1) & changed;
            if bits == 0 {
                break;
            }
            let partial = (staged | bits).to_le_bytes();
            assert_eq!(
                Journal::from_parts(old, new, partial).err(),
                Some(Error::InvalidMarker)
            );
            rejected += 1;
        }
        assert_eq!(rejected, 65_534);
        assert_eq!(
            Journal::from_parts(old, new, [0; WORD]).err(),
            Some(Error::InvalidMarker)
        );
    }

    #[test]
    fn raw_parts_validate_only_the_copy_selected_by_a_known_marker() {
        let (old, new) = fixture();
        let mut torn = old;
        torn[..WORD].fill(0xff);
        let error = restore(&torn).err().unwrap();
        for marker in [PRIMARY, STAGED] {
            for bit in 0..32 {
                let damaged = (u32::from_le_bytes(marker) ^ (1 << bit)).to_le_bytes();
                assert_eq!(
                    Journal::from_parts(old, new, damaged).err(),
                    Some(Error::InvalidMarker)
                );
            }
            let (primary, staged) = if marker == PRIMARY {
                (old, torn)
            } else {
                (torn, new)
            };
            let mut reopened = Journal::from_parts(primary, staged, marker).unwrap();
            assert_eq!(reopened.recovering(), marker == STAGED);
            assert_eq!(reopened.resume(|_| true), Complete);
            assert!(reopened.primary == if marker == PRIMARY { old } else { new });
            assert_eq!(
                Journal::from_parts(staged, primary, marker).err(),
                Some(error)
            );
        }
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

#[cfg(test)]
mod cooperative_tests {
    use super::*;
    use crate::focus::image::tests::send;

    fn finish(session: &mut Session<'_>, expected: &[u8; SIZE]) {
        session.request_reset();
        for _ in 0..1024 {
            match session.poll(0) {
                Progress::More => (),
                Progress::ResetReady => {
                    assert_eq!(session.journal().marker, PRIMARY);
                    assert!(session.journal().primary == *expected);
                    return;
                }
                step => panic!("unexpected progress {step:?}"),
            }
        }
        panic!("no reset");
    }

    #[test]
    fn each_poll_boundary_restarts_from_one_complete_snapshot() {
        let (old, new) = tests::fixture();
        let mut journal = Journal::new(old).unwrap();
        let mut session = Session::open(&mut journal).unwrap();
        for command in [
            "settings.defaultLayer 3",
            "led.brightness 17",
            "macros.map 3 4 0",
        ] {
            send(session.focus(), command);
        }
        session.request_reset();
        let mut published = false;
        let mut switches = 0;
        for _ in 0..512 {
            let previous = session.journal().marker;
            let next = session.poll(0);
            let current = session.journal();
            switches += usize::from(previous != current.marker);
            published |= current.marker == STAGED;
            let expected = if published { &new } else { &old };
            assert!(current.selected() == expected);
            let mut restart = current.clone();
            finish(&mut Session::open(&mut restart).unwrap(), expected);
            if next == Progress::ResetReady {
                assert_eq!(switches, 2);
                assert!(current.primary == new);
                return;
            }
            assert_eq!(next, Progress::More);
        }
        panic!("no reset");
    }

    #[test]
    fn edits_while_copying_or_recovering_wait_for_primary_verification() {
        let (old, new) = tests::fixture();
        for restarting in [false, true] {
            for delay in 0..=131 {
                let mut journal = Journal::new(old).unwrap();
                if restarting {
                    journal.staged = new;
                    journal.marker = STAGED;
                }
                let mut session = Session::open(&mut journal).unwrap();
                if !restarting {
                    for command in [
                        "settings.defaultLayer 3",
                        "led.brightness 17",
                        "macros.map 3 4 0",
                    ] {
                        send(session.focus(), command);
                    }
                    session.request_reset();
                    assert!((0..256).any(|_| {
                        assert_eq!(session.poll(0), Progress::More);
                        session.journal().marker == STAGED
                    }));
                }
                for _ in 0..delay {
                    if session.journal().marker == PRIMARY {
                        break;
                    }
                    assert_eq!(session.poll(0), Progress::More);
                }
                send(session.focus(), "led.brightness 88");
                session.request_reset();
                let mut third = new;
                third[super::super::BRIGHTNESS] = 88;
                let mut repaired = false;
                let mut done = false;
                for _ in 0..512 {
                    let step = session.poll(0);
                    let copy = session.journal();
                    repaired |= copy.marker == PRIMARY && copy.primary == new;
                    assert!(copy.selected() == &new || (repaired && copy.selected() == &third));
                    if step == Progress::ResetReady {
                        assert!(repaired && copy.primary == third);
                        done = true;
                        break;
                    }
                    assert_eq!(step, Progress::More);
                }
                assert!(done);
            }
        }
    }
}

#[cfg(test)]
mod rollback {
    use super::*;
    use crate::focus::image::{MACROS, ble, boot, seal};

    #[test]
    fn losing_staging_can_reset_ble_metadata_even_after_peer_records_are_written() {
        let (mut old, mut new) = tests::fixture();
        for pages in [&mut old, &mut new] {
            pages[1861..1893].fill(0);
            pages[1893] = 4;
            pages[1894] = 1;
        }
        let expected = ble::replay(&mut old).unwrap();
        assert_eq!(expected.referenced, [true; 5]);
        let mut journal = Journal::new(old).unwrap();
        journal.staged = new;
        journal.marker = STAGED;
        let mut session = Session::open(&mut journal).unwrap();
        let mut resets = 0;
        let mut partial = 0;
        for turn in 0..=131 {
            if turn != 0 {
                assert_eq!(session.poll(0), Progress::More);
            }
            let state = session.journal();
            let mut selected = *state.selected();
            assert_eq!(ble::replay(&mut selected), Ok(expected));
            let mut primary = state.primary;
            let records_present = primary[1661..1781] == new[1661..1781];
            let result = ble::replay(&mut primary).unwrap();
            if result.initialised {
                resets += 1;
                partial += usize::from(records_present);
                assert_eq!(result.referenced, [false; 5]);
                assert_eq!(result.channel, 0);
                assert!(!result.force_ble);
            } else {
                assert_eq!(result, expected);
            }
        }
        assert_eq!((resets, partial), (40, 1));
    }

    #[test]
    fn losing_the_journal_during_recovery_can_hide_an_unrecoverable_primary() {
        let (old, new) = tests::fixture();
        let mut journal = Journal::new(old).unwrap();
        journal.staged = new;
        journal.marker = STAGED;
        let mut session = Session::open(&mut journal).unwrap();
        let mut counts = [0; 5];
        for turn in 0..=131 {
            if turn != 0 {
                assert_eq!(session.poll(0), Progress::More);
            }
            let state = session.journal();
            assert!(state.selected() == &new);
            let mut erased = state.clone();
            erased.staged.fill(0xff);
            erased.marker = PRIMARY;
            let mut primary = *erased.selected();
            match turn {
                0 => {
                    assert!(primary == old);
                    counts[0] += 1;
                }
                1..=97 => {
                    assert!(Session::open(&mut erased).is_err());
                    seal(&mut primary).unwrap();
                    match boot::replay(&primary) {
                        Err(_) => counts[1] += 1,
                        Ok(started) => {
                            assert_eq!(started.focus.default_layer, 0);
                            if started.buffer[MACROS..MACROS + 3] == [3, 4, 0] {
                                counts[2] += 1;
                            } else {
                                counts[3] += 1;
                            }
                        }
                    }
                }
                _ => {
                    assert!(primary == new);
                    counts[4] += 1;
                }
            }
        }
        assert_eq!(counts, [1, 0, 47, 50, 34]);
    }

    #[test]
    fn losing_the_staged_header_does_not_select_the_primary() {
        let (old, new) = tests::fixture();
        for corrupt_primary in [true, false] {
            let mut journal = Journal::new(old).unwrap();
            journal.staged = new;
            journal.marker = STAGED;
            if corrupt_primary {
                journal.primary.fill(0xff);
            }
            journal.staged[..SIZE / 2].fill(0xff);
            let before = journal.primary;
            assert!(Session::open(&mut journal).is_err());
            assert!(journal.primary == before);
            assert!(journal.recovering());
        }
    }
}
