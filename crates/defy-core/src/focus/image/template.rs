use super::{Focus, SUPER};
use crate::macros::{Player, macro_id};

#[derive(Default)]
pub struct Supplied {
    pub macro_bytes: usize,
    pub superkey_words: usize,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct References {
    pub retained_macros: usize,
    pub missing_macros: usize,
    pub incomplete_superkeys: usize,
}

impl Supplied {
    pub fn references(&self, focus: &Focus) -> References {
        let mut result = References::default();
        let mut player = Player::default();
        let map = &focus.settings.macros;
        let supplied = &map[..self.macro_bytes.min(map.len())];
        for &key in &focus.custom {
            let code = focus.aliases.read(key);
            if let Some(id) = macro_id(code) {
                if !player.start(supplied, id, 0) {
                    if player.start(map, id, 0) {
                        result.retained_macros += 1;
                    } else {
                        result.missing_macros += 1;
                    }
                }
                player.cancel();
            } else if (SUPER..=54107).contains(&code) {
                let end = (usize::from(code - SUPER) + 1) * 6;
                result.incomplete_superkeys += usize::from(end > self.superkey_words);
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus::image::tests::send;

    #[test]
    fn direct_bindings_count_partial_programs_records_and_aliases() {
        let mut focus = Focus::default();
        send(&mut focus, "macros.map 8 4 0 8 5 0 0");
        send(&mut focus, "superkeys.map 4 224 1 1 1 1 5 224 1 1 1 1");
        send(
            &mut focus,
            "keymap.custom 53852 53853 53853 53854 53980 53981 53981",
        );
        let supplied = Supplied {
            macro_bytes: 4,
            superkey_words: 7,
        };
        assert_eq!(
            supplied.references(&focus),
            References {
                retained_macros: 2,
                missing_macros: 1,
                incomplete_superkeys: 2
            }
        );
        let full = Supplied {
            macro_bytes: 7,
            superkey_words: 12,
        };
        assert_eq!(
            full.references(&focus),
            References {
                missing_macros: 1,
                ..Default::default()
            }
        );
    }
}
