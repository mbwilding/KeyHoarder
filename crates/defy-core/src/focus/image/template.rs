use super::{Focus, SUPER};
pub use crate::macros::dependencies::StockCache;
use crate::macros::{
    dependencies::{Dependencies, stock_cache},
    macro_id,
};

#[derive(Default)]
pub struct Supplied {
    pub macro_bytes: usize,
    pub superkey_words: usize,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct References {
    pub stock_cache: StockCache,
    pub retained_macros: usize,
    pub missing_macros: usize,
    pub incomplete_superkeys: usize,
    pub retained_combo_macros: usize,
    pub missing_combo_macros: usize,
}

impl Supplied {
    pub fn references(&self, focus: &Focus) -> References {
        let mut result = References {
            stock_cache: stock_cache(&focus.settings.macros, self.macro_bytes),
            ..Default::default()
        };
        let mut roles = crate::roles::Roles::default();
        roles.install_map(&focus.settings.superkeys, &focus.aliases);
        let macros = Dependencies::new(&focus.settings.macros, self.macro_bytes);
        for &key in &focus.custom {
            let code = focus.aliases.read(key);
            let mut retained = false;
            let mut missing = false;
            for id in roles.binding_actions(key).into_iter().filter_map(macro_id) {
                let (uses_tail, missing_call) = macros.check(id);
                retained |= uses_tail;
                missing |= missing_call;
            }
            result.retained_macros += usize::from(retained);
            result.missing_macros += usize::from(missing);
            if (SUPER..=54107).contains(&code) {
                let end = (usize::from(code - SUPER) + 1) * 6;
                result.incomplete_superkeys += usize::from(end > self.superkey_words);
            }
        }
        for id in
            crate::combos::Combos::configured_actions(&focus.settings.combos).filter_map(macro_id)
        {
            let (retained, missing) = macros.check(id);
            result.retained_combo_macros += usize::from(retained);
            result.missing_combo_macros += usize::from(missing);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus::image::tests::send;

    #[test]
    fn combo_actions_skip_disabled_duplicate_and_out_of_count_rows() {
        let mut focus = Focus::default();
        send(&mut focus, "macros.map 5 210 93 0 8 23 0 0");
        send(
            &mut focus,
            concat!(
                "combos.map 4 ",
                "0 15 255 255 255 255 0 1 53852 ",
                "1 14 255 255 255 255 0 0 53853 ",
                "2 2 255 255 255 255 0 1 53853 ",
                "3 12 255 255 255 255 0 1 53854 ",
                "4 11 255 255 255 255 0 1 53853"
            ),
        );
        let supplied = Supplied {
            macro_bytes: 4,
            superkey_words: 0,
        };
        assert_eq!(
            supplied.references(&focus),
            References {
                stock_cache: StockCache::RetainedEnd,
                retained_combo_macros: 1,
                missing_combo_macros: 1,
                ..Default::default()
            }
        );
    }

    #[test]
    fn superkey_actions_share_one_count_and_stop_at_erased_rows() {
        let mut focus = Focus::default();
        send(&mut focus, "macros.map 5 210 93 0 8 23 0 0");
        send(
            &mut focus,
            "superkeys.map 53852 53853 53854 1 1 1 65535 65535 65535 65535 65535 65535 53852 4 1 1 1 1",
        );
        send(&mut focus, "keymap.custom 53980 53982 54107");
        let supplied = Supplied {
            macro_bytes: 4,
            superkey_words: 774,
        };
        assert_eq!(
            supplied.references(&focus),
            References {
                stock_cache: StockCache::RetainedEnd,
                retained_macros: 1,
                missing_macros: 1,
                incomplete_superkeys: 0,
                ..Default::default()
            }
        );
    }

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
                stock_cache: StockCache::RetainedEnd,
                retained_macros: 2,
                missing_macros: 1,
                incomplete_superkeys: 2,
                ..Default::default()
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
