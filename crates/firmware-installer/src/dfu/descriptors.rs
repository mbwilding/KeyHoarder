const CONFIGURATION: u8 = 2;
#[cfg(any(target_arch = "wasm32", test))]
const STRING: u8 = 3;
const INTERFACE: u8 = 4;

pub(super) fn config_length(header: &[u8]) -> Option<u16> {
    let [9, CONFIGURATION, lo, hi, _, 1, _, _, _] = *header else {
        return None;
    };
    let length = u16::from_le_bytes([lo, hi]);
    (18..=4096).contains(&length).then_some(length)
}

pub(super) fn map_index(config: &[u8]) -> Option<u8> {
    if usize::from(config_length(config.get(..9)?)?) != config.len() {
        return None;
    }
    let mut index = None;
    let mut rest = &config[9..];
    while !rest.is_empty() {
        let len = usize::from(*rest.first()?);
        if len < 2 {
            return None;
        }
        let (item, tail) = rest.split_at_checked(len)?;
        if let [_, INTERFACE, 0, 0, ..] = item {
            let [9, _, _, _, 0, 0xfe, 1, 2, id] = *item else {
                return None;
            };
            if id == 0 || index.replace(id).is_some() {
                return None;
            }
        }
        rest = tail;
    }
    index
}

#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn words(descriptor: &[u8]) -> Option<Vec<u16>> {
    let [len, STRING, payload @ ..] = descriptor else {
        return None;
    };
    let (pairs, remainder) = payload.as_chunks::<2>();
    if usize::from(*len) != descriptor.len() || pairs.is_empty() || !remainder.is_empty() {
        return None;
    }
    Some(pairs.iter().copied().map(u16::from_le_bytes).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const VOYAGER: &[u8] = &[
        9, 2, 27, 0, 1, 1, 0, 0xc0, 50, 9, 4, 0, 0, 0, 0xfe, 1, 2, 4, 9, 0x21, 9, 255, 0, 0, 8,
        0x1a, 1,
    ];

    #[test]
    fn selects_only_the_dfu_map_for_alternate_zero() {
        assert_eq!(map_index(VOYAGER), Some(4));
        for end in 0..VOYAGER.len() {
            assert_eq!(map_index(&VOYAGER[..end]), None);
        }
        for (at, value) in [
            (9, 0),
            (11, 1),
            (12, 1),
            (14, 0),
            (16, 1),
            (17, 0),
            (18, 10),
        ] {
            let mut bad = VOYAGER.to_vec();
            bad[at] = value;
            assert_eq!(map_index(&bad), None);
        }
        let mut other = VOYAGER.to_vec();
        other.extend([9, 4, 0, 1, 0, 0xfe, 1, 2, 5]);
        other[2] = other.len() as u8;
        assert_eq!(map_index(&other), Some(4));
        other[30] = 0;
        assert_eq!(map_index(&other), None);
    }

    #[test]
    fn string_descriptors_have_a_complete_utf16_payload() {
        assert_eq!(words(&[4, 3, 9, 4]), Some(vec![0x0409]));
        assert_eq!(words(&[6, 3, 64, 0, 73, 0]), Some(vec![64, 73]));
        for bad in [&[2, 3][..], &[3, 3, 7], &[4, 2, 9, 4], &[6, 3, 9, 4]] {
            assert_eq!(words(bad), None);
        }
    }
}
