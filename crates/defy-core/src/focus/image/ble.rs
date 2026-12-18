//! Host model of the BLE manager's EEPROM slice. Peer Manager bonds live elsewhere.
use super::{KEYSCAN, SIZE, offset, word};

const START: usize = offset(7);
const NAME_LEN: usize = 32;
const CHANNELS: usize = 5;
const PEER: usize = 2 + 6 + NAME_LEN;
const NAME: usize = START + CHANNELS * PEER;
const CHANNEL: usize = NAME + NAME_LEN;
const FORCE: usize = CHANNEL + 1;
const DEFAULT_NAME: &[u8] = b"Defy-BLE\0";
const _: () = assert!(FORCE + 1 == KEYSCAN);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Channel,
    ForceFlag,
    UnterminatedName,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Startup {
    pub initialised: bool,
    pub channel: u8,
    pub force_ble: bool,
    pub referenced: [bool; CHANNELS],
}

/// Model startup without a specification name override on a disposable buffer.
pub fn replay(buffer: &mut [u8; SIZE]) -> Result<Startup, Error> {
    let initialised = buffer[CHANNEL] == 0xff;
    if initialised {
        for peer in buffer[START..NAME].as_chunks_mut::<PEER>().0 {
            peer[..8].fill(0xff);
            peer[8..].fill(0);
        }
        buffer[NAME..NAME + DEFAULT_NAME.len()].copy_from_slice(DEFAULT_NAME);
        buffer[CHANNEL] = 0;
        buffer[FORCE] = 0;
    }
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

#[cfg(test)]
mod tests {
    use super::*;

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
