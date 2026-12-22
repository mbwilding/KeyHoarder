//! The chord table: a count, then nine words per chord.

pub const KEYS: usize = 6;
const ROW: usize = KEYS + 3;
const UNUSED: u16 = 255;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chord {
    /// Keymap indexes of the keys pressed together.
    pub keys: Vec<u8>,
    pub layer: u8,
    pub enabled: bool,
    /// Flag bits other than the enable bit, kept as read.
    pub flags: u16,
    pub action: u16,
}

impl Chord {
    pub fn new(layer: u8) -> Self {
        Self {
            keys: Vec::new(),
            layer,
            enabled: true,
            flags: 0,
            action: 0,
        }
    }

    /// The firmware runs a chord only with two or more keys and an action.
    pub fn complete(&self) -> bool {
        self.keys.len() >= 2 && self.action != 0
    }
}

pub fn capacity(words: usize) -> usize {
    words.saturating_sub(1) / ROW
}

pub fn parse(words: &[u16]) -> Vec<Chord> {
    let count = usize::from(words.first().copied().unwrap_or(0));
    words
        .get(1..)
        .unwrap_or(&[])
        .as_chunks::<ROW>()
        .0
        .iter()
        .take(count)
        .map(|row| Chord {
            keys: row[..KEYS]
                .iter()
                .filter(|&&k| k < UNUSED)
                .map(|&k| k as u8)
                .collect(),
            layer: row[KEYS] as u8,
            enabled: row[KEYS + 1] & 1 != 0,
            flags: row[KEYS + 1] & 0xfe,
            action: row[KEYS + 2],
        })
        .collect()
}

pub fn encode(chords: &[Chord], words: usize) -> Option<Vec<u16>> {
    if chords.len() > capacity(words) || chords.iter().any(|c| c.keys.len() > KEYS) {
        return None;
    }
    let mut out = vec![chords.len() as u16];
    for chord in chords {
        let mut keys = [UNUSED; KEYS];
        for (slot, &key) in keys.iter_mut().zip(&chord.keys) {
            *slot = key.into();
        }
        out.extend(keys);
        out.extend([
            chord.layer.into(),
            chord.flags | u16::from(chord.enabled),
            chord.action,
        ]);
    }
    while out.len() + ROW <= words {
        out.extend([UNUSED; KEYS]);
        out.extend([0; 3]);
    }
    out.resize(words, 0);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_pads_like_the_firmware_default() {
        let chords = vec![
            Chord {
                keys: vec![17, 18],
                layer: 0,
                enabled: true,
                flags: 0,
                action: 41,
            },
            Chord {
                keys: vec![1, 2, 3],
                layer: 2,
                enabled: false,
                flags: 2,
                action: 53852,
            },
        ];
        let words = encode(&chords, 289).unwrap();
        assert_eq!(words.len(), 289);
        assert_eq!(&words[..10], &[2, 17, 18, 255, 255, 255, 255, 0, 1, 41]);
        assert_eq!(&words[19..28], &[255, 255, 255, 255, 255, 255, 0, 0, 0]);
        assert_eq!(parse(&words), chords);
        assert_eq!(capacity(289), 32);
        assert!(encode(&vec![Chord::new(0); 33], 289).is_none());
        assert!(parse(&[]).is_empty());
        assert!(!Chord::new(0).complete());
    }
}
