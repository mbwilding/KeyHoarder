use crate::focus::{
    Settings,
    image::{
        AUTO_SHIFT, BRIGHTNESS, COMBO_VERSION, COMBOS, Error, FIELDS, SCALAR_INDICES, SIZE,
        decode_scalar, header,
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Validation {
    Scalars(usize),
    Combos(usize),
    Header,
}

impl Validation {
    pub(super) fn advance(self, data: &[u8; SIZE]) -> Result<Option<Self>, Error> {
        match self {
            Self::Scalars(start) => {
                let end = (start + 4).min(FIELDS.len());
                for index in start..end {
                    let value = decode_scalar(data, index)?;
                    if !Settings::accepts_scalar(SCALAR_INDICES[index], value) {
                        return Err(Error::Field(FIELDS[index].0));
                    }
                }
                Ok(Some(if end < FIELDS.len() {
                    Self::Scalars(end)
                } else {
                    Self::Combos(0)
                }))
            }
            Self::Combos(start) => {
                let entries = data[COMBOS + 6..AUTO_SHIFT].as_chunks::<10>().0;
                let end = (start + 8).min(entries.len());
                for entry in &entries[start..end] {
                    if entry[..6].iter().any(|&pos| pos >= 80 && pos != 255) {
                        return Err(Error::Field("combos.map"));
                    }
                }
                Ok(Some(if end < entries.len() {
                    Self::Combos(end)
                } else {
                    Self::Header
                }))
            }
            Self::Header => {
                header(data, false)?;
                if data[BRIGHTNESS + 4] != 0 {
                    return Err(Error::Field("led.brightness"));
                }
                if data[COMBOS + 3] != COMBO_VERSION {
                    return Err(Error::Field("combos.version"));
                }
                if data[COMBOS + 2] > 32 {
                    return Err(Error::Field("combos.map"));
                }
                Ok(None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus::image::{journal::tests::fixture, restore};

    fn accepted(data: &[u8; SIZE]) -> bool {
        let mut check = Validation::Scalars(0);
        for _ in 0..14 {
            match check.advance(data) {
                Err(_) => return false,
                Ok(None) => return true,
                Ok(Some(next)) => check = next,
            }
        }
        panic!("validation exceeded the poll budget");
    }

    #[test]
    fn single_bit_damage_can_survive_layout_and_field_checks() {
        use crate::focus::image::{CAPS_WORD, KEYMAP, MACROS, PALETTE};
        let (_, mut data) = fixture();
        let mut rejected = [0usize; 4];
        for offset in 0..SIZE {
            for bit in 0..8 {
                data[offset] ^= 1 << bit;
                let valid = accepted(&data);
                assert_eq!(valid, restore(&data).is_ok(), "offset {offset}, bit {bit}");
                if !valid {
                    let group = match offset {
                        KEYMAP..PALETTE => 0,
                        MACROS..COMBOS => 1,
                        n if n >= CAPS_WORD + 4 => 2,
                        _ => 3,
                    };
                    rejected[group] += 1;
                }
                data[offset] ^= 1 << bit;
            }
        }
        assert_eq!(rejected, [0, 0, 0, 1724]);
    }

    #[test]
    fn staged_validation_matches_cold_boot_at_every_byte() {
        let (_, mut data) = fixture();
        assert!(accepted(&data));
        for offset in 0..SIZE {
            data[offset] ^= 0xff;
            assert_eq!(accepted(&data), restore(&data).is_ok(), "offset {offset}");
            data[offset] ^= 0xff;
        }
        for offset in [0, 1, COMBOS + 2, COMBOS + 3, COMBOS + 6, BRIGHTNESS + 4] {
            let initial = data[offset];
            for byte in 0..=u8::MAX {
                data[offset] = byte;
                assert_eq!(
                    accepted(&data),
                    restore(&data).is_ok(),
                    "offset {offset} byte {byte}"
                );
            }
            data[offset] = initial;
        }
        assert!(!accepted(&[0xff; SIZE]));
    }
}
