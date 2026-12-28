//! The multi-action table: six words per key, five actions and a zero, ended by a slot of `0xFFFF`.

pub const ACTIONS: usize = 5;
/// An action slot with nothing assigned.
pub const NONE: u16 = 1;
const SLOT: usize = ACTIONS + 1;

pub type MultiAction = [u16; ACTIONS];

pub fn action_names() -> [&'static str; ACTIONS] {
    [
        tr!("actions.tap"),
        tr!("actions.hold"),
        tr!("actions.tap_and_hold"),
        tr!("actions.double_tap"),
        tr!("actions.double_tap_and_hold"),
    ]
}

pub fn capacity(words: usize) -> usize {
    words / SLOT
}

pub fn parse(words: &[u16]) -> Vec<MultiAction> {
    let mut keys = Vec::new();
    for slot in words.as_chunks::<SLOT>().0 {
        if slot.iter().all(|&w| w == u16::MAX) {
            break;
        }
        keys.push([slot[0], slot[1], slot[2], slot[3], slot[4]]);
    }
    // Stock tables end with zero slots before the erased fill.
    while keys.last().is_some_and(|k| k.iter().all(|&w| w == 0)) {
        keys.pop();
    }
    keys
}

/// The whole table. `None` when there are more keys than slots.
pub fn encode(keys: &[MultiAction], words: usize) -> Option<Vec<u16>> {
    if keys.len() > capacity(words) {
        return None;
    }
    let mut out = Vec::with_capacity(words);
    for key in keys {
        out.extend(key);
        out.push(0);
    }
    out.resize(words, u16::MAX);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_stops_at_the_erased_fill() {
        let keys = vec![[4, 224, NONE, NONE, NONE], [5, NONE, NONE, 6, NONE]];
        let words = encode(&keys, 774).unwrap();
        assert_eq!(words.len(), 774);
        assert_eq!(&words[..7], &[4, 224, 1, 1, 1, 0, 5]);
        assert_eq!(words[12], u16::MAX);
        assert_eq!(parse(&words), keys);
        assert!(parse(&[u16::MAX; 774]).is_empty());
        assert!(parse(&[0; 774]).is_empty());
        assert_eq!(capacity(774), 129);
        assert!(encode(&vec![[NONE; 5]; 130], 774).is_none());
    }
}
