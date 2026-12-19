extern crate std;

use super::*;
use embassy_futures::block_on;
use embedded_storage_async::nor_flash::{ErrorType, NorFlashError, NorFlashErrorKind};
use std::{vec, vec::Vec};

#[derive(Debug)]
struct Cut;

impl NorFlashError for Cut {
    fn kind(&self) -> NorFlashErrorKind {
        NorFlashErrorKind::Other
    }
}

const PAGE: usize = 4096;
const LAYOUT: Layout = Layout {
    base: 2 * PAGE as u32,
    slot_size: 3 * PAGE as u32,
};

/// NOR flash that stops after `budget` page erases or word writes, tearing the one it stops in.
struct Flash {
    bytes: Vec<u8>,
    budget: usize,
    used: usize,
}

impl Flash {
    fn new() -> Self {
        Self {
            bytes: vec![0xff; 10 * PAGE],
            budget: usize::MAX,
            used: 0,
        }
    }

    fn spend(&mut self) -> bool {
        self.used += 1;
        self.used <= self.budget
    }
}

impl ErrorType for Flash {
    type Error = Cut;
}

impl ReadNorFlash for Flash {
    const READ_SIZE: usize = 1;

    async fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Cut> {
        let at = offset as usize;
        bytes.copy_from_slice(&self.bytes[at..at + bytes.len()]);
        Ok(())
    }

    fn capacity(&self) -> usize {
        self.bytes.len()
    }
}

impl NorFlash for Flash {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = PAGE;

    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Cut> {
        for page in (from as usize..to as usize).step_by(PAGE) {
            if !self.spend() {
                for (i, byte) in self.bytes[page..page + PAGE].iter_mut().enumerate() {
                    *byte = if i % 3 == 0 { 0xff } else { 0x5a };
                }
                return Err(Cut);
            }
            self.bytes[page..page + PAGE].fill(0xff);
        }
        Ok(())
    }

    async fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Cut> {
        assert!((offset as usize).is_multiple_of(4) && bytes.len().is_multiple_of(4));
        for (i, word) in bytes.as_chunks::<4>().0.iter().enumerate() {
            let at = offset as usize + i * 4;
            if !self.spend() {
                self.bytes[at] &= word[0];
                return Err(Cut);
            }
            for (dst, src) in self.bytes[at..at + 4].iter_mut().zip(word) {
                *dst &= src;
            }
        }
        Ok(())
    }
}

fn payload(seed: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

fn loaded(flash: &mut Flash) -> Option<(Found, Vec<u8>)> {
    let mut out = vec![0; LAYOUT.capacity()];
    block_on(load(flash, LAYOUT, &mut out))
        .unwrap()
        .map(|found| (found, out[..found.len].to_vec()))
}

#[test]
fn blank_flash_has_no_record_and_saves_alternate_slots() {
    let mut flash = Flash::new();
    assert_eq!(loaded(&mut flash), None);
    let first = block_on(save(&mut flash, LAYOUT, None, &payload(1, 8000))).unwrap();
    assert_eq!((first.slot, first.sequence), (0, 1));
    let second = block_on(save(&mut flash, LAYOUT, Some(first), &payload(2, 4))).unwrap();
    assert_eq!((second.slot, second.sequence), (1, 2));
    assert_eq!(loaded(&mut flash), Some((second, payload(2, 4))));
    let third = block_on(save(&mut flash, LAYOUT, Some(second), &payload(3, 12))).unwrap();
    assert_eq!((third.slot, third.sequence), (0, 3));
    assert_eq!(loaded(&mut flash), Some((third, payload(3, 12))));
}

#[test]
fn rejects_oversized_or_unaligned_payloads_and_bad_layouts() {
    let mut flash = Flash::new();
    let too_big = payload(0, LAYOUT.capacity() + 4);
    assert_eq!(
        block_on(save(&mut flash, LAYOUT, None, &too_big)),
        Err(Error::TooLarge)
    );
    assert_eq!(
        block_on(save(&mut flash, LAYOUT, None, &[1, 2, 3])),
        Err(Error::TooLarge)
    );
    let bad = Layout {
        base: 100,
        slot_size: LAYOUT.slot_size,
    };
    assert_eq!(
        block_on(save(&mut flash, bad, None, &[0; 4])),
        Err(Error::Layout)
    );
}

#[test]
fn every_power_cut_leaves_the_old_or_the_new_record() {
    let old = payload(7, 6000);
    let new = payload(9, 7992);
    let mut base = Flash::new();
    let first = block_on(save(&mut base, LAYOUT, None, &old)).unwrap();
    let mut complete = Flash {
        bytes: base.bytes.clone(),
        budget: usize::MAX,
        used: 0,
    };
    block_on(save(&mut complete, LAYOUT, Some(first), &new)).unwrap();
    let steps = complete.used;
    let (mut old_seen, mut new_seen) = (0, 0);
    for budget in 0..=steps {
        let mut flash = Flash {
            bytes: base.bytes.clone(),
            budget,
            used: 0,
        };
        let result = block_on(save(&mut flash, LAYOUT, Some(first), &new));
        assert_eq!(result.is_ok(), budget >= steps, "budget {budget}");
        let (found, data) = loaded(&mut flash).expect("a record survives");
        if found.sequence == 1 {
            assert_eq!(data, old);
            old_seen += 1;
        } else {
            assert_eq!((found.sequence, data), (2, new.clone()));
            new_seen += 1;
        }
        flash.budget = usize::MAX;
        let again = block_on(save(&mut flash, LAYOUT, Some(found), &payload(11, 64))).unwrap();
        assert_eq!(loaded(&mut flash), Some((again, payload(11, 64))));
    }
    assert!(old_seen > 0 && new_seen > 0, "{old_seen} {new_seen}");
}

#[test]
fn a_corrupted_payload_falls_back_to_the_other_slot() {
    let mut flash = Flash::new();
    let first = block_on(save(&mut flash, LAYOUT, None, &payload(1, 400))).unwrap();
    let second = block_on(save(&mut flash, LAYOUT, Some(first), &payload(2, 400))).unwrap();
    let at = (LAYOUT.base + LAYOUT.slot_size + PAYLOAD) as usize + 100;
    flash.bytes[at] ^= 1;
    assert_eq!(loaded(&mut flash), Some((first, payload(1, 400))));
    let _ = second;
}

#[test]
fn crc32_matches_the_standard_check_value() {
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
}
