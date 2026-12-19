use super::{Focus, SUPER};
pub use crate::macros::dependencies::StockCache;
use crate::macros::{
    dependencies::{Dependencies, stock_cache},
    macro_id,
};
use crate::{combos::Combos, roles::Roles};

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
            stock_cache: stock_cache(&focus.model.settings.macros, self.macro_bytes),
            ..Default::default()
        };
        let roles = roles(focus);
        let macros = Dependencies::new(&focus.model.settings.macros, self.macro_bytes);
        for &key in &focus.model.custom {
            let code = focus.model.aliases.read(key);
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
            Combos::configured_rows(&focus.model.settings.combos).filter_map(|row| macro_id(row[8]))
        {
            let (retained, missing) = macros.check(id);
            result.retained_combo_macros += usize::from(retained);
            result.missing_combo_macros += usize::from(missing);
        }
        result
    }
}

fn roles(focus: &Focus) -> Roles {
    let mut roles = Roles::default();
    roles.install_map(&focus.model.settings.superkeys, &focus.model.aliases);
    roles
}

fn combos(focus: &Focus) -> impl Iterator<Item = [u16; 9]> + '_ {
    Combos::configured_rows(&focus.model.settings.combos).map(|mut row| {
        row[..6].sort_unstable();
        row[7] &= 1;
        row
    })
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Mixed {
    pub actions: usize,
    pub positions: usize,
    pub combos: usize,
}

pub fn mixed_bindings(before: &Focus, current: &Focus, after: &Focus) -> Mixed {
    let mut mixed = Mixed::default();
    let map = &current.model.settings.macros;
    let index = Dependencies::new(map, map.len());
    let old = index.changed(&before.model.settings.macros);
    let new = index.changed(&after.model.settings.macros);
    let prior = roles(before);
    let active = roles(current);
    let final_roles = roles(after);
    for (position, &key) in current.model.custom.iter().enumerate() {
        let actions = active.binding_actions(key);
        let original = prior.binding_actions(before.model.custom[position]);
        let target = final_roles.binding_actions(after.model.custom[position]);
        mixed.actions += usize::from(actions != original && actions != target);
        for (slot, action) in actions.into_iter().enumerate() {
            let Some(id) = macro_id(action) else { continue };
            let calls = index.reachable(id);
            if (calls & old == 0 && original[slot] == action)
                || (calls & new == 0 && target[slot] == action)
            {
                continue;
            }
            mixed.positions += 1;
            break;
        }
    }
    for row in combos(current) {
        if let Some(id) = macro_id(row[8]) {
            let calls = index.reachable(id);
            if (calls & old == 0 && combos(before).any(|other| other == row))
                || (calls & new == 0 && combos(after).any(|other| other == row))
            {
                continue;
            }
            mixed.combos += 1;
        }
    }
    mixed
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::image::tests::send;
    use std::format;

    #[test]
    fn mixed_actions_compare_tap_hold_gestures_and_flagged_aliases() {
        let profile = |keys: &str, roles: &str| {
            let mut focus = Focus::default();
            send(&mut focus, &format!("superkeys.map {roles}"));
            send(&mut focus, &format!("keymap.custom {keys}"));
            focus
        };
        for (old, new) in [
            ("4 7 1 1 1 1", "4 8 1 1 1 1"),
            ("4 7 23 1 1 1", "4 7 28 1 1 1"),
            ("4 224 1 1 1 1", "260 224 1 1 1 1"),
        ] {
            let before = profile("53980 0", old);
            let after = profile("0 53980", new);
            for current in [profile("53980 0", new), profile("0 53980", old)] {
                assert_eq!(
                    mixed_bindings(&before, &current, &after),
                    Mixed {
                        actions: 1,
                        ..Default::default()
                    },
                    "{old}"
                );
            }
        }
    }

    #[test]
    fn mixed_bindings_follow_changed_children_and_ignore_program_offsets() {
        let profile = |key: &str, combo: &str, program: &str| {
            let mut focus = Focus::default();
            send(&mut focus, &format!("macros.map {program}"));
            send(&mut focus, "superkeys.map 53852 53852 1 1 1 1");
            send(&mut focus, &format!("keymap.custom {key}"));
            send(
                &mut focus,
                &format!("combos.map 1 {combo} 255 255 255 255 0 1 53852"),
            );
            focus
        };
        let old = "5 210 94 0 8 5 0 8 23 0 0";
        let new = "5 210 94 0 8 5 0 8 28 0 0";
        let before = profile("0 0 53852", "0 15", old);
        let after = profile("53852 53980 0", "1 14", new);
        for (key, combo, program, positions) in [
            ("53852 53980 0", "14 1", old, 2),
            ("0 0 53852", "0 15", new, 1),
        ] {
            assert_eq!(
                mixed_bindings(&before, &profile(key, combo, program), &after),
                Mixed {
                    actions: 0,
                    positions,
                    combos: 1
                }
            );
        }
        let shifted = profile("53852 53980 0", "14 1", "5 210 94 0 8 5 8 6 0 8 28 0 0");
        assert_eq!(mixed_bindings(&before, &shifted, &after), Mixed::default());
    }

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
