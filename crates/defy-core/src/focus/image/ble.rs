//! Host model of the BLE manager's EEPROM slice. Peer Manager bonds live elsewhere.
use super::{KEYSCAN, SIZE, offset, word};

const START: usize = offset(7);
const NAME_LEN: usize = 32;
const CHANNELS: usize = 5;
const PEER: usize = 2 + 6 + NAME_LEN;
pub(super) const NAME: usize = START + CHANNELS * PEER;
pub(super) const CHANNEL: usize = NAME + NAME_LEN;
pub(super) const FORCE: usize = CHANNEL + 1;
const DEFAULT_NAME: &[u8] = b"Defy-BLE\0";
const _: () = assert!(FORCE + 1 == KEYSCAN);

fn empty(id: u16) -> [u8; PEER] {
    let mut peer = [0; PEER];
    peer[..2].copy_from_slice(&id.to_le_bytes());
    peer[2..8].fill(0xff);
    peer
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Channel,
    ForceFlag,
    UnterminatedName,
    IncompleteList,
    InvalidPeer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Startup {
    pub initialised: bool,
    pub channel: u8,
    pub force_ble: bool,
    pub referenced: [bool; CHANNELS],
}

/// Model the force flag edit after metadata startup. Stock requests a commit even if unchanged.
pub fn set_force(buffer: &mut [u8; SIZE], enabled: bool) {
    buffer[FORCE] = enabled.into();
}

#[derive(Clone, Copy)]
pub enum Edit<'a> {
    Channel(u8),
    Force(bool),
    Connection {
        id: u16,
        address: [u8; 6],
    },
    Name(&'a [u8; NAME_LEN]),
    Peers {
        expected: usize,
        ids: Option<&'a [u16]>,
    },
}

/// Replay a bounded name response. Stock keeps the previous suffix in its cache.
pub fn cache_name(cache: &mut [u8; NAME_LEN], response: &[u8]) -> bool {
    let Some(prefix) = cache.get_mut(..response.len()) else {
        return false;
    };
    prefix.copy_from_slice(response);
    true
}

#[derive(Default)]
pub(super) struct Pending {
    channel: Option<u8>,
    force: Option<bool>,
    records: [Option<[u8; PEER]>; CHANNELS],
}

impl Pending {
    pub(super) fn queue(&mut self, buffer: &[u8; SIZE], edit: Edit<'_>) -> Result<bool, Error> {
        if buffer[CHANNEL] != 0xff {
            inspect(buffer, false)?;
        }
        match edit {
            Edit::Channel(id) if usize::from(id) < CHANNELS => self.channel = Some(id),
            Edit::Channel(_) => return Err(Error::Channel),
            Edit::Force(value) => self.force = Some(value),
            Edit::Connection { id, address } => {
                let mut bytes = [0; 8];
                bytes[..2].copy_from_slice(&id.to_le_bytes());
                bytes[2..].copy_from_slice(&address);
                return Ok(self.update(buffer, 0, &bytes));
            }
            Edit::Name(name) => return Ok(self.update(buffer, 8, name)),
            Edit::Peers { expected, ids } => {
                let peers = ids
                    .filter(|ids| ids.len() == expected)
                    .ok_or(Error::IncompleteList)?;
                for (i, id) in peers.iter().enumerate() {
                    if *id == u16::MAX || peers[..i].contains(id) {
                        return Err(Error::InvalidPeer);
                    }
                }
                self.plan(buffer, peers);
            }
        }
        Ok(true)
    }

    fn update(&mut self, buffer: &[u8; SIZE], offset: usize, bytes: &[u8]) -> bool {
        let channel = self.channel.unwrap_or(if buffer[CHANNEL] == 0xff {
            0
        } else {
            buffer[CHANNEL]
        }) as usize;
        let mut record = self.records[channel].unwrap_or_else(|| {
            if buffer[CHANNEL] == 0xff {
                empty(u16::MAX)
            } else {
                buffer[START..NAME].as_chunks::<PEER>().0[channel]
            }
        });
        let field = &mut record[offset..offset + bytes.len()];
        if field == bytes {
            return false;
        }
        field.copy_from_slice(bytes);
        self.records[channel] = Some(record);
        true
    }

    pub(super) fn apply(&mut self, buffer: &mut [u8; SIZE]) {
        if self.channel.is_none()
            && self.force.is_none()
            && self.records.iter().all(Option::is_none)
        {
            return;
        }
        replay(buffer).expect("validated when queued");
        self.apply_records(buffer);
        if let Some(id) = self.channel.take() {
            buffer[CHANNEL] = id;
        }
        if let Some(value) = self.force.take() {
            set_force(buffer, value);
        }
    }
}

/// Model startup without a specification name override on a disposable buffer.
pub fn replay(buffer: &mut [u8; SIZE]) -> Result<Startup, Error> {
    let initialised = buffer[CHANNEL] == 0xff;
    if initialised {
        for peer in buffer[START..NAME].as_chunks_mut::<PEER>().0 {
            *peer = empty(u16::MAX);
        }
        buffer[NAME..NAME + DEFAULT_NAME.len()].copy_from_slice(DEFAULT_NAME);
        buffer[CHANNEL] = 0;
        buffer[FORCE] = 0;
    }
    inspect(buffer, initialised)
}

fn inspect(buffer: &[u8; SIZE], initialised: bool) -> Result<Startup, Error> {
    let channel = buffer[CHANNEL];
    if usize::from(channel) >= CHANNELS {
        return Err(Error::Channel);
    }
    if buffer[FORCE] > 1 {
        return Err(Error::ForceFlag);
    }
    if !buffer[NAME..CHANNEL].contains(&0) {
        return Err(Error::UnterminatedName);
    }
    Ok(Startup {
        initialised,
        channel,
        force_ble: buffer[FORCE] != 0,
        referenced: core::array::from_fn(|i| word(buffer, START + i * PEER) != u16::MAX),
    })
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Reconciliation {
    pub commit_requests: usize,
    pub added: usize,
    pub removed: usize,
    pub skipped: usize,
}

/// Simulate BLE initialisation after startup with a complete synthetic Peer Manager list.
pub fn reconcile(buffer: &mut [u8; SIZE], peers: &[u16]) -> Reconciliation {
    let mut pending = Pending::default();
    let result = pending.plan(buffer, peers);
    pending.apply_records(buffer);
    result
}

impl Pending {
    fn apply_records(&mut self, buffer: &mut [u8; SIZE]) {
        for (slot, update) in buffer[START..NAME]
            .as_chunks_mut::<PEER>()
            .0
            .iter_mut()
            .zip(&mut self.records)
        {
            if let Some(record) = update.take() {
                *slot = record;
            }
        }
    }

    fn plan(&mut self, buffer: &[u8; SIZE], peers: &[u16]) -> Reconciliation {
        let mut slots: [u16; CHANNELS] = core::array::from_fn(|i| {
            self.records[i]
                .map(|record| word(&record, 0))
                .unwrap_or_else(|| {
                    if buffer[CHANNEL] == 0xff {
                        u16::MAX
                    } else {
                        word(buffer, START + i * PEER)
                    }
                })
        });
        let mut result = Reconciliation::default();
        for &id in peers {
            if id != u16::MAX && slots.contains(&id) {
                continue;
            }
            if let Some(i) = slots.iter().position(|slot| *slot == u16::MAX) {
                slots[i] = id;
                self.records[i] = Some(empty(id));
                result.commit_requests += 1;
                result.added += usize::from(id != u16::MAX);
            } else {
                result.skipped += 1;
            }
        }
        for (i, id) in slots.into_iter().enumerate() {
            if id == u16::MAX || !peers.contains(&id) {
                self.records[i] = Some(empty(u16::MAX));
                result.commit_requests += 1;
                result.removed += usize::from(id != u16::MAX);
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus::image::eeprom::{Eeprom, Operation};

    #[test]
    fn a_shorter_name_retains_the_previous_tail_and_overlong_names_are_rejected() {
        let mut cache = [0; NAME_LEN];
        assert!(cache_name(&mut cache, b"example"));
        assert!(cache_name(&mut cache, b"new"));
        assert_eq!(&cache[..8], b"newmple\0");
        let before = cache;
        assert!(!cache_name(&mut cache, &[1; NAME_LEN + 1]));
        assert_eq!(cache, before);
    }

    #[test]
    fn queued_records_stay_on_the_channel_selected_when_each_edit_arrived() {
        let mut image = [0xff; SIZE];
        let mut pending = Pending::default();
        for i in 0..CHANNELS {
            let id = i as u8;
            let connection = Edit::Connection {
                id: id.into(),
                address: [id; 6],
            };
            let name = [0x80 + id; NAME_LEN];
            pending.queue(&image, Edit::Channel(id)).unwrap();
            for edit in [Edit::Name(&name), connection] {
                assert!(pending.queue(&image, edit).unwrap());
                assert!(!pending.queue(&image, edit).unwrap());
            }
        }
        pending
            .queue(
                &image,
                Edit::Peers {
                    expected: 3,
                    ids: Some(&[0, 2, 4]),
                },
            )
            .unwrap();
        pending.queue(&image, Edit::Channel(1)).unwrap();
        pending
            .queue(&image, Edit::Name(&[0xaa; NAME_LEN]))
            .unwrap();
        pending.apply(&mut image);
        for (i, slot) in image[START..NAME].as_chunks::<PEER>().0.iter().enumerate() {
            let mut expected = empty(u16::MAX);
            if i % 2 == 0 {
                expected = empty(i as u16);
                expected[2..8].fill(i as u8);
                expected[8..].fill(0x80 + i as u8);
            } else if i == 1 {
                expected[8..].fill(0xaa);
            }
            assert_eq!(slot, &expected);
        }
        assert_eq!(image[CHANNEL], 1);
        assert!(
            !pending
                .queue(&image, Edit::Name(&[0xaa; NAME_LEN]))
                .unwrap()
        );
    }

    #[test]
    fn failed_enumeration_preserves_queued_edits_but_confirmed_empty_resets_references() {
        let mut image = [0xff; SIZE];
        replay(&mut image).unwrap();
        reconcile(&mut image, &[11, 12, 13]);
        let mut pending = Pending::default();
        pending.queue(&image, Edit::Force(true)).unwrap();
        pending
            .queue(
                &image,
                Edit::Peers {
                    expected: 2,
                    ids: Some(&[11, 13]),
                },
            )
            .unwrap();
        for (expected, ids, error) in [
            (0, None, Error::IncompleteList),
            (1, Some(&[][..]), Error::IncompleteList),
            (1, Some(&[11, 13][..]), Error::IncompleteList),
            (2, Some(&[11, 11][..]), Error::InvalidPeer),
            (1, Some(&[u16::MAX][..]), Error::InvalidPeer),
        ] {
            assert_eq!(
                pending.queue(&image, Edit::Peers { expected, ids }),
                Err(error)
            );
        }
        let mut expected = image;
        set_force(&mut expected, true);
        reconcile(&mut expected, &[11, 13]);
        pending.apply(&mut image);
        assert!(image == expected);
        pending
            .queue(
                &image,
                Edit::Peers {
                    expected: 0,
                    ids: Some(&[]),
                },
            )
            .unwrap();
        pending.apply(&mut image);
        assert_eq!(replay(&mut image).unwrap().referenced, [false; CHANNELS]);
        assert_eq!(image[FORCE], 1);
    }

    #[test]
    fn every_occupancy_and_replacement_count_converges_in_two_passes() {
        let mut cases = 0;
        let mut skipped = 0;
        for occupied in 0u8..32 {
            for retained in 0u8..32 {
                if retained & !occupied != 0 {
                    continue;
                }
                let keep = retained.count_ones() as usize;
                for added in 0..=CHANNELS - keep {
                    let mut image = [0xff; SIZE];
                    replay(&mut image).unwrap();
                    let mut ids = [0u16; CHANNELS];
                    let mut next = 0;
                    for index in 0..CHANNELS {
                        let id = index as u16;
                        if occupied & (1 << index) != 0 {
                            let at = START + PEER * index;
                            image[at..at + 2].copy_from_slice(&id.to_le_bytes());
                        }
                        if retained & (1 << index) != 0 {
                            ids[next] = id;
                            next += 1;
                        }
                    }
                    for i in 0..added {
                        ids[next + i] = 10 + i as u16;
                    }
                    let peers = &ids[..next + added];
                    let mut queued = image;
                    let mut pending = Pending::default();
                    for _ in 0..2 {
                        pending
                            .queue(
                                &queued,
                                Edit::Peers {
                                    expected: peers.len(),
                                    ids: Some(peers),
                                },
                            )
                            .unwrap();
                    }
                    pending.apply(&mut queued);
                    let first = reconcile(&mut image, peers);
                    let free = CHANNELS - occupied.count_ones() as usize;
                    assert_eq!(first.skipped, added.saturating_sub(free));
                    cases += 1;
                    skipped += usize::from(first.skipped > 0);
                    let second = reconcile(&mut image, peers);
                    assert!(queued == image);
                    assert_eq!(second.added, first.skipped);
                    assert_eq!(second.skipped, 0);
                    assert!(
                        peers
                            .iter()
                            .all(|id| (0..CHANNELS).any(|i| word(&image, START + PEER * i) == *id))
                    );
                    let stable = image;
                    let third = reconcile(&mut image, peers);
                    assert_eq!(third.commit_requests, CHANNELS - peers.len());
                    assert!(image == stable);
                }
            }
        }
        assert_eq!((cases, skipped), (1053, 405));
    }

    #[test]
    fn full_table_skips_new_peer_until_the_next_initialisation() {
        let mut image = [0xff; SIZE];
        replay(&mut image).unwrap();
        let original = [1, 2, 3, 4, 5];
        assert_eq!(reconcile(&mut image, &original).added, 5);
        image[CHANNEL] = 2;
        image[START + 8] = 17;
        let previous = image;
        let replacement = [1, 2, 6, 4, 5];
        assert_eq!(
            reconcile(&mut image, &replacement),
            Reconciliation {
                commit_requests: 1,
                added: 0,
                removed: 1,
                skipped: 1
            }
        );
        assert!(!replay(&mut image).unwrap().referenced[2]);
        assert_eq!(reconcile(&mut image, &replacement).added, 1);
        assert_eq!(word(&image, START + 2 * PEER), 6);
        assert_eq!(
            reconcile(&mut image, &replacement),
            Reconciliation::default()
        );
        assert!(image[..START + 2 * PEER] == previous[..START + 2 * PEER]);
        assert!(image[START + 3 * PEER..] == previous[START + 3 * PEER..]);
    }

    #[test]
    fn empty_slots_request_commits_even_when_the_buffer_is_unchanged() {
        let mut image = [0xff; SIZE];
        replay(&mut image).unwrap();
        let before = image;
        let result = reconcile(&mut image, &[]);
        assert_eq!((result.commit_requests, result.removed), (5, 0));
        assert!(image == before);
        let mut storage = Eeprom::begin(before);
        for _ in 0..result.commit_requests {
            storage.put(&image);
            storage.commit(0);
        }
        assert_eq!(storage.flush(), Operation::Idle);
        assert_eq!(reconcile(&mut image, &[8, 8, 9]).added, 2);
        assert_eq!(reconcile(&mut image, &[8, 9]).commit_requests, 3);
        assert_eq!(reconcile(&mut image, &[]).removed, 2);
        assert!(image == before);
    }

    #[test]
    fn erased_channel_resets_all_records_only_once_and_preserves_name_tail() {
        let mut image = [0x5a; SIZE];
        image[1893] = 0xff;
        let first = replay(&mut image).unwrap();
        assert!(first.initialised);
        assert_eq!(first.channel, 0);
        assert!(!first.force_ble);
        assert_eq!(first.referenced, [false; 5]);
        assert_eq!(&image[1861..1870], b"Defy-BLE\0");
        assert!(image[1870..1893].iter().all(|&b| b == 0x5a));
        for record in image[1661..1861].as_chunks::<40>().0 {
            assert_eq!(record[..8], [0xff; 8]);
            assert_eq!(record[8..], [0; 32]);
        }
        assert!(
            image[..1661]
                .iter()
                .chain(&image[1895..])
                .all(|&b| b == 0x5a)
        );
        let saved = image;
        assert_eq!(
            replay(&mut image),
            Ok(Startup {
                initialised: false,
                ..first
            })
        );
        assert!(image == saved);
    }

    #[test]
    fn all_channel_values_and_peer_masks_are_bounded() {
        let mut image = [0xff; SIZE];
        replay(&mut image).unwrap();
        for channel in 0..=254 {
            image[CHANNEL] = channel;
            for mask in 0..32 {
                for index in 0..CHANNELS {
                    image[START + PEER * index] = if mask & (1 << index) != 0 { 1 } else { 0xff };
                }
                image[FORCE] = mask & 1;
                let before = image;
                let result = replay(&mut image);
                assert!(before == image);
                if channel >= 5 {
                    assert_eq!(result, Err(Error::Channel));
                } else {
                    let info = result.unwrap();
                    assert_eq!(info.channel, channel);
                    assert_eq!(info.force_ble, mask & 1 != 0);
                    assert_eq!(
                        info.referenced,
                        core::array::from_fn(|i| mask & (1 << i) != 0)
                    );
                }
            }
        }
        image[CHANNEL] = 1;
        image[FORCE] = 2;
        assert_eq!(replay(&mut image), Err(Error::ForceFlag));
        image[FORCE] = 0;
        image[NAME..CHANNEL].fill(1);
        assert_eq!(replay(&mut image), Err(Error::UnterminatedName));
    }
}
