use super::*;
use sha2::{Digest, Sha256};

type Image = [u8; image::SIZE];
type Record = [u8; 32];
const ERASED: Record = [0xff; 32];

fn record(data: &Image) -> Record {
    Sha256::digest(data).into()
}

#[derive(Clone, Copy)]
struct Records {
    primary: Record,
    staged: Record,
}

impl Records {
    fn inactive(&mut self, staged: bool) -> &mut Record {
        if staged {
            &mut self.primary
        } else {
            &mut self.staged
        }
    }

    fn matches(&self, journal: &Journal) -> bool {
        let expected = if journal.recovering() {
            self.staged
        } else {
            self.primary
        };
        expected != ERASED && record(journal.selected()) == expected
    }

    fn verified(&self, primary: &Image, staged: &Image, marker: [u8; 4]) -> Option<Journal> {
        let journal = Journal::from_parts(*primary, *staged, marker).ok()?;
        if self.matches(&journal)
            || (journal.recovering()
                && primary == staged
                && self.primary != ERASED
                && self.primary == record(primary))
        {
            Some(journal)
        } else {
            None
        }
    }

    fn prepare(&mut self, journal: &Journal, intended: &Image) {
        assert!(self.matches(journal));
        let digest = record(intended);
        let staged = journal.recovering();
        *self.inactive(staged) = ERASED;
        assert!(self.matches(journal));
        for (i, word) in digest.as_chunks::<4>().0.iter().enumerate() {
            self.inactive(staged)[i * 4..i * 4 + 4].copy_from_slice(word);
            assert!(self.matches(journal));
        }
        assert_eq!(*self.inactive(staged), digest);
    }
}

#[test]
fn independent_records_survive_publication_repair_and_reuse() {
    let mut journal = Journal::factory();
    let mut records = Records {
        primary: record(journal.selected()),
        staged: ERASED,
    };
    for value in ["17", "18", "17"] {
        let edit = Entry::new("led.brightness", value).unwrap();
        let expected = restart(&journal, std::slice::from_ref(&edit), Replay::Remaining).unwrap();
        let mut session = Session::open(&mut journal).unwrap();
        write(session.focus(), &edit).unwrap();
        let mut repairs = 0;
        let cuts = drive_transaction(&mut session, |current, operation, applied| {
            assert!(records.matches(current));
            if !applied && matches!(operation, Operation::Publish | Operation::Retire) {
                records.prepare(current, expected.selected());
            }
            if current.recovering() {
                let mut resumed = current.clone();
                let mut copy = records;
                let mut cold = Session::open(&mut resumed).unwrap();
                repairs += drive_transaction(&mut cold, |repair, step, done| {
                    assert!(copy.matches(repair));
                    if step == Operation::Retire && !done {
                        copy.prepare(repair, expected.selected());
                    }
                    Ok(())
                })?;
                assert!(copy.matches(&resumed));
                assert!(!resumed.recovering());
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(cuts, 142);
        assert_eq!(repairs, 4903);
        assert!(journal.selected() == expected.selected());
        assert!(records.matches(&journal));
    }
}

#[test]
fn detects_payload_flips_partial_records_and_swapped_references() {
    let start = Journal::factory();
    let updated = restart(
        &start,
        &[Entry::new("led.brightness", "17").unwrap()],
        Replay::Remaining,
    )
    .unwrap();
    let records = Records {
        primary: record(start.selected()),
        staged: record(updated.selected()),
    };
    for staged in [false, true] {
        let marker = if staged { [0xa5; 4] } else { [0xff; 4] };
        let clean = Journal::from_parts(*start.selected(), *updated.selected(), marker).unwrap();
        assert!(records.matches(&clean));
        for bit in 0..256 {
            let mut damaged = records;
            let selected = if staged {
                &mut damaged.staged
            } else {
                &mut damaged.primary
            };
            selected[bit / 8] ^= 1 << (bit % 8);
            assert!(!damaged.matches(&clean));
        }
        let digest = record(clean.selected());
        for mask in 0u16..255 {
            let mut partial = records;
            let selected = if staged {
                &mut partial.staged
            } else {
                &mut partial.primary
            };
            retain_words(selected, mask);
            assert!(!partial.matches(&clean));
        }
        let mut data = *clean.selected();
        for i in 0..image::SIZE * 8 {
            data[i / 8] ^= 1 << (i % 8);
            assert_ne!(record(&data), digest);
            data[i / 8] ^= 1 << (i % 8);
        }
        let wrong = Records {
            primary: records.staged,
            staged: records.primary,
        };
        assert!(!wrong.matches(&clean));
    }
}

#[test]
fn retiring_a_shared_page_can_erase_the_selected_record_first() {
    let updated = Journal::factory();
    let digest = record(updated.selected());
    let mut shared = Records {
        primary: digest,
        staged: digest,
    };
    let still_staged =
        Journal::from_parts(*updated.selected(), *updated.selected(), [0xa5; 4]).unwrap();
    assert!(shared.matches(&still_staged));
    shared.staged = ERASED;
    assert!(!shared.matches(&still_staged));
    assert!(shared.matches(&updated));
}

fn retain_words(reference: &mut Record, mask: u16) {
    for (i, word) in reference.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if mask & (1 << i) == 0 {
            word.fill(0xff);
        }
    }
}

#[test]
fn interrupted_retirement_requires_identical_verified_bytes_for_a_missing_reference() {
    let start = Journal::factory();
    let updated = restart(
        &start,
        &[Entry::new("led.brightness", "17").unwrap()],
        Replay::Remaining,
    )
    .unwrap();
    let old = start.selected();
    let new = updated.selected();
    assert!(old != new);
    let staged = [0xa5; 4];
    let primary = [0xff; 4];
    for mask in 0..255 {
        let mut records = Records {
            primary: record(new),
            staged: record(new),
        };
        retain_words(&mut records.staged, mask);
        let mut selected = records.verified(new, new, staged).unwrap();
        assert!(selected.recovering());
        let mut cold = Session::open(&mut selected).unwrap();
        flush(&mut cold).unwrap();
        assert!(!selected.recovering());
        assert!(selected.selected() == new);
        assert!(records.verified(new, new, primary).is_some());
        assert!(records.verified(old, new, staged).is_none());
        assert!(records.verified(new, old, staged).is_none());
        assert!(records.verified(old, old, staged).is_none());
        assert!(
            records
                .verified(new, new, [0xa5, 0xa5, 0xff, 0xff])
                .is_none()
        );
        records.primary = ERASED;
        assert!(records.verified(new, new, staged).is_none());
    }
}
