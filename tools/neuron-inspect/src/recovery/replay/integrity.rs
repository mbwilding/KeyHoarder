use super::*;
use sha2::{Digest, Sha256};

const PRIMARY: [u8; 4] = [0xff; 4];
const STAGED: [u8; 4] = [0xa5; 4];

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
    fn new(primary: &Image, staged: &Image) -> Self {
        Self {
            primary: record(primary),
            staged: record(staged),
        }
    }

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
        self.matches(&journal).then_some(journal)
    }

    fn retirement_candidate(
        &self,
        primary: &Image,
        staged: &Image,
        marker: [u8; 4],
    ) -> Option<Journal> {
        let journal = Journal::from_parts(*primary, *staged, marker).ok()?;
        if self.matches(&journal)
            || (journal.recovering()
                && self
                    .primary
                    .iter()
                    .zip(self.staged)
                    .all(|(&expected, observed)| expected & observed == expected)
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

fn profiles() -> (Journal, Journal) {
    let start = Journal::factory();
    let updated = restart(
        &start,
        &[Entry::new("led.brightness", "17").unwrap()],
        Replay::Remaining,
    )
    .unwrap();
    (start, updated)
}

#[test]
fn detects_payload_flips_partial_records_and_swapped_references() {
    let (start, updated) = profiles();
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
    let (start, updated) = profiles();
    let old = start.selected();
    let new = updated.selected();
    assert!(old != new);

    for mask in 0..255 {
        let mut records = Records {
            primary: record(new),
            staged: record(new),
        };
        retain_words(&mut records.staged, mask);
        let mut selected = records.retirement_candidate(new, new, STAGED).unwrap();
        assert!(selected.recovering());
        let mut cold = Session::open(&mut selected).unwrap();
        flush(&mut cold).unwrap();
        assert!(!selected.recovering());
        assert!(selected.selected() == new);
        assert!(records.retirement_candidate(new, new, PRIMARY).is_some());
        assert!(records.retirement_candidate(old, new, STAGED).is_none());
        assert!(records.retirement_candidate(new, old, STAGED).is_none());
        assert!(records.retirement_candidate(old, old, STAGED).is_none());
        assert!(
            records
                .retirement_candidate(new, new, [0xa5, 0xa5, 0xff, 0xff])
                .is_none()
        );
        records.primary = ERASED;
        assert!(records.retirement_candidate(new, new, STAGED).is_none());
    }
}

#[test]
fn losing_the_marker_can_reproduce_the_exact_prepublication_state() {
    let (start, updated) = profiles();
    let old = start.selected();
    let new = updated.selected();
    let records = Records::new(old, new);
    let before = records.verified(old, new, PRIMARY).unwrap();
    let after = records.verified(old, new, STAGED).unwrap();
    assert!(before.selected() == old);
    assert!(after.selected() == new);
    let mut marker = u32::from_le_bytes(STAGED);
    let mutable = !marker;
    let mut subset = mutable;
    let mut rejected = 0;
    loop {
        subset = (subset - 1) & mutable;
        if subset == 0 {
            break;
        }
        let partial = (marker | subset).to_le_bytes();
        assert!(records.verified(old, new, partial).is_none());
        rejected += 1;
    }
    assert_eq!(rejected, 65534);
    marker |= mutable;
    let lost = records.verified(old, new, marker.to_le_bytes()).unwrap();
    assert!(lost.selected() == before.selected());
    assert!(lost.selected() != after.selected());
    let reset = Records {
        primary: records.primary,
        staged: ERASED,
    };
    let lost_both = reset.verified(old, &[0xff; image::SIZE], PRIMARY).unwrap();
    assert!(lost_both.selected() == old);
}

fn witnessed(
    records: Records,
    primary: &Image,
    staged: &Image,
    marker: [u8; 4],
    witness: [u8; 4],
) -> Option<Journal> {
    let selected = records.verified(primary, staged, marker)?;
    if marker != witness {
        let other = records.verified(primary, staged, witness)?;
        if selected.selected() != other.selected() {
            return None;
        }
    }
    Some(selected)
}

#[test]
fn separate_publication_words_detect_single_loss_but_can_block_startup() {
    let (start, updated) = profiles();
    let old = start.selected();
    let new = updated.selected();
    let records = Records::new(old, new);
    let retired = Records {
        primary: records.staged,
        staged: records.staged,
    };
    for marker in [PRIMARY, STAGED] {
        for witness in [PRIMARY, STAGED] {
            let pending = witnessed(records, old, new, marker, witness);
            if marker == witness {
                assert!(pending.unwrap().selected() == if marker == STAGED { new } else { old });
            } else {
                assert!(pending.is_none());
            }
            assert!(
                witnessed(retired, new, new, marker, witness)
                    .unwrap()
                    .selected()
                    == new
            );
            assert!(witnessed(retired, old, old, marker, witness).is_none());
        }
    }
    for bit in 0..32 {
        for word in [PRIMARY, STAGED] {
            let partial = (u32::from_le_bytes(word) ^ (1 << bit)).to_le_bytes();
            for (marker, witness) in [(partial, word), (word, partial)] {
                assert!(witnessed(records, old, new, marker, witness).is_none());
                assert!(witnessed(retired, new, new, marker, witness).is_none());
            }
        }
    }
}

fn either_word(
    records: Records,
    primary: &Image,
    staged: &Image,
    words: [[u8; 4]; 2],
) -> Option<Journal> {
    if words.iter().any(|&word| word != PRIMARY && word != STAGED) {
        return None;
    }
    records.verified(
        primary,
        staged,
        if words.contains(&STAGED) {
            STAGED
        } else {
            PRIMARY
        },
    )
}

#[test]
fn either_word_keeps_the_verified_stage_until_both_words_retire() {
    let (start, updated) = profiles();
    let old = start.selected();
    let new = updated.selected();
    let records = Records::new(old, new);
    let copied = Records {
        primary: records.staged,
        staged: records.staged,
    };
    for first in 0..2 {
        let mut words = [PRIMARY; 2];
        assert!(either_word(records, old, new, words).unwrap().selected() == old);
        words[first] = STAGED;
        assert!(either_word(records, old, new, words).unwrap().selected() == new);
        let mut lost = words;
        lost[first] = PRIMARY;
        assert!(either_word(records, old, new, lost).unwrap().selected() == old);
        words[1 - first] = STAGED;
        for loss in 0..2 {
            let mut one = words;
            one[loss] = PRIMARY;
            assert!(either_word(records, old, new, one).unwrap().selected() == new);
            assert!(either_word(records, old, old, one).is_none());
            assert!(
                either_word(records, &[0xff; image::SIZE], new, one)
                    .unwrap()
                    .selected()
                    == new
            );
        }
        for retire in 0..2 {
            let mut retiring = words;
            retiring[retire] = PRIMARY;
            let selected = either_word(copied, new, new, retiring).unwrap();
            assert!(selected.recovering());
            assert!(selected.selected() == new);
            retiring[1 - retire] = PRIMARY;
            let selected = either_word(copied, new, new, retiring).unwrap();
            assert!(!selected.recovering());
            assert!(selected.selected() == new);
        }
    }
}

#[test]
fn either_word_requires_erasure_before_reusing_staging() {
    let (start, updated) = profiles();
    let old = start.selected();
    let new = updated.selected();
    let records = Records::new(old, new);
    for index in 0..2 {
        let mut words = [PRIMARY; 2];
        words[index] = STAGED;
        assert!(either_word(records, old, new, words).unwrap().selected() == new);
        assert!(either_word(records, old, &[0xff; image::SIZE], words).is_none());
        for other in [PRIMARY, STAGED] {
            words[1 - index] = other;
            for bit in 0..32 {
                for word in [PRIMARY, STAGED] {
                    words[index] = (u32::from_le_bytes(word) ^ (1 << bit)).to_le_bytes();
                    assert!(either_word(records, old, new, words).is_none());
                }
            }
        }
    }
}

#[test]
fn losing_the_staged_reference_can_hide_a_stale_identical_pair() {
    let (start, updated) = profiles();
    let old = start.selected();
    let new = updated.selected();
    let mut records = Records::new(old, new);
    assert!(records.retirement_candidate(old, old, STAGED).is_none());
    records.staged = ERASED;
    assert!(
        records
            .retirement_candidate(old, old, STAGED)
            .unwrap()
            .selected()
            == old
    );
    assert!(records.verified(old, old, STAGED).is_none());
    assert!(either_word(records, old, old, [STAGED, STAGED]).is_none());
}
