use super::*;
extern crate std;
use std::vec::Vec;

fn scalar(name: &str) -> usize {
    (0..Model::scalar_count())
        .find(|&i| Model::scalar_info(i).is_some_and(|(n, _, _)| n == name))
        .unwrap()
}

#[test]
fn scalars_reject_out_of_range_values() {
    for i in 0..Model::scalar_count() {
        let (name, min, max) = Model::scalar_info(i).unwrap();
        let max = if name == "wireless.rf.power" { 2 } else { max };
        for value in [min, max, min + (max - min) / 2] {
            let mut model = Model::default();
            model.set_scalar(i, value).unwrap();
            assert_eq!(model.scalar(i), Some(value), "{name}");
        }
        if max < u16::MAX {
            assert_eq!(
                Model::default().set_scalar(i, max + 1),
                Err(Rejected),
                "{name}"
            );
        }
    }
    assert_eq!(
        Model::default().set_scalar(Model::scalar_count(), 0),
        Err(Rejected)
    );
}

#[test]
fn keys_written_in_chunks_match_one_upload() {
    let keys: Vec<u16> = (0..120u16)
        .map(|i| match i % 9 {
            0 => entries::MULTI_ACTION + i % 7,
            4 => 53980,
            _ => 4 + i % 60,
        })
        .collect();
    let mut whole = Model::default();
    whole.set_multi_actions(0, &[8, 224, 1, 1, 1, 1]).unwrap();
    whole.set_keys(0, &keys).unwrap();
    let mut chunked = Model::default();
    chunked.set_multi_actions(0, &[8, 224, 1, 1, 1, 1]).unwrap();
    for (n, chunk) in keys.chunks(31).enumerate() {
        chunked.set_keys(n * 31, chunk).unwrap();
    }
    while whole.remap_step() {}
    while chunked.remap_step() {}
    assert_eq!(whole.custom, chunked.custom);
    assert_eq!(whole.transparency, chunked.transparency);
    assert_eq!(whole.entry_end, chunked.entry_end);
    for (i, &key) in keys.iter().enumerate() {
        assert_eq!(chunked.key(i), Some(key));
    }
    assert_eq!(chunked.set_keys(799, &[1, 2]), Err(Rejected));
}

fn configured() -> Model {
    let mut model = Model::default();
    model
        .set_multi_actions(0, &[8, 224, 1, 1, 1, 1, 5, 225, 1, 1, 1, 1])
        .unwrap();
    let keys: Vec<u16> = (0..model.custom.len() as u16)
        .map(|i| match i % 11 {
            0 => entries::MULTI_ACTION + i % 5,
            3 => 53980,
            7 => 65535,
            _ => 4 + i % 60,
        })
        .collect();
    model.set_keys(0, &keys).unwrap();
    let macros: Vec<u8> = (0..2048).map(|i| ((i * 7) % 256) as u8).collect();
    model.set_macros(0, &macros).unwrap();
    let palette: Vec<u8> = (0..64).map(|i| (i * 3) as u8).collect();
    model.set_palette(0, &palette).unwrap();
    let colors: Vec<u8> = (0..model.colors().len()).map(|i| (i % 16) as u8).collect();
    model.set_colors(0, &colors).unwrap();
    model
        .set_chords(&[0, 1, 2, 255, 255, 255, 255, 4, 5])
        .unwrap();
    model.set_mode(4).unwrap();
    model.set_scalar(scalar("mouse.speedLimit"), 90).unwrap();
    model.keyscan = 9;
    while model.remap_step() {}
    model.set_layer_name(2, "Gaming").unwrap();
    model
}

#[test]
fn s_with_right_ctrl_survives_removing_the_equivalent_multi_action_and_restarting() {
    let position = 46;
    let packed = 0xc427;
    for remove_first in [true, false] {
        let mut model = Model::default();
        model.set_multi_actions(0, &[22, 228, 1, 1, 1, 0]).unwrap();
        while model.remap_step() {}
        model.set_keys(position, &[entries::MULTI_ACTION]).unwrap();
        assert_eq!(model.key(position), Some(entries::MULTI_ACTION));
        model
            .set_keys(position, &[if remove_first { 22 } else { packed }])
            .unwrap();
        model.set_multi_actions(0, &[u16::MAX; 6]).unwrap();
        while model.remap_step() {}
        if remove_first {
            model.set_keys(position, &[packed]).unwrap();
        }
        let mut record = std::vec![0; MAX_RECORD];
        let n = model.encode_record(&mut record).unwrap();
        let mut cold = Model::decode_record(&record[..n]).unwrap();
        while cold.remap_step() {}
        assert_eq!(
            cold.key(position),
            Some(packed),
            "remove first {remove_first}"
        );
        assert_eq!(model.key(position), Some(packed));
    }
}

#[test]
fn records_round_trip_the_configured_model() {
    let model = configured();
    let mut record = std::vec![0u8; MAX_RECORD];
    let len = model.encode_record(&mut record).unwrap();
    assert!(len <= MAX_RECORD && len.is_multiple_of(4), "{len}");
    let mut loaded = Model::decode_record(&record[..len]).unwrap();
    while loaded.remap_step() {}
    assert_eq!(loaded.custom, model.custom);
    assert_eq!(loaded.transparency, model.transparency);
    assert_eq!(loaded.settings.multi_actions, model.settings.multi_actions);
    assert_eq!(loaded.settings.macros, model.settings.macros);
    assert_eq!(loaded.settings.palette, model.settings.palette);
    assert_eq!(loaded.settings.colors, model.settings.colors);
    assert_eq!(loaded.settings.chords, model.settings.chords);
    assert_eq!(loaded.settings.mode, 4);
    assert_eq!(loaded.keyscan, 9);
    assert_eq!(loaded.layer_name(2), Some("Gaming"));
    assert_eq!(loaded.layer_name(0), Some(""));
    for i in 0..Model::scalar_count() {
        assert_eq!(loaded.scalar(i), model.scalar(i));
    }
    let mut again = std::vec![0u8; MAX_RECORD];
    let len2 = loaded.encode_record(&mut again).unwrap();
    assert_eq!(&again[..len2], &record[..len]);
}

#[test]
fn records_skip_unknown_sections_and_keep_defaults_for_bad_values() {
    let model = configured();
    let mut record = std::vec![0u8; MAX_RECORD + 16];
    let len = model.encode_record(&mut record[8..]).unwrap();
    record[..8].copy_from_slice(&[0x99, 0x7f, 3, 0, 1, 2, 3, 0]);
    let loaded = Model::decode_record(&record[..len + 8]).unwrap();
    assert_eq!(loaded.settings.macros, model.settings.macros);
    let limit = Model::scalar_count();
    let mut bad = std::vec![0u8; 4 + limit * 2];
    // Section 7 held the scalars in an older order and is no longer read.
    bad[..2].copy_from_slice(&7u16.to_le_bytes());
    bad[2..4].copy_from_slice(&((limit * 2) as u16).to_le_bytes());
    bad[4..].fill(0xff);
    let skipped = Model::decode_record(&bad).unwrap();
    for i in 0..limit {
        assert_eq!(skipped.scalar(i), Model::default().scalar(i));
    }
    bad[..2].copy_from_slice(&11u16.to_le_bytes());
    let loaded = Model::decode_record(&bad).unwrap();
    for i in 0..limit {
        let (_, _, max) = Model::scalar_info(i).unwrap();
        let expected = if max == u16::MAX {
            u16::MAX
        } else {
            Model::default().scalar(i).unwrap()
        };
        assert_eq!(
            loaded.scalar(i),
            Some(expected),
            "{:?}",
            Model::scalar_info(i)
        );
    }
    assert!(Model::decode_record(&record[..len + 8 - 2]).is_err());
}

#[test]
fn layer_names_are_bounded_utf8() {
    let mut model = Model::default();
    assert!(model.set_layer_name(0, "Ångström 1").is_ok());
    assert_eq!(model.layer_name(0), Some("Ångström 1"));
    assert_eq!(model.set_layer_name(0, &"x".repeat(13)), Err(Rejected));
    assert_eq!(model.set_layer_name(10, "x"), Err(Rejected));
    assert_eq!(model.set_layer_name(1, "a\0b"), Err(Rejected));
}

#[test]
fn tables_reject_writes_past_their_end() {
    let mut model = Model::default();
    assert_eq!(model.set_mode(11), Err(Rejected));
    assert_eq!(model.set_macros(2047, &[1, 2]), Err(Rejected));
    assert_eq!(model.set_palette(63, &[1, 2]), Err(Rejected));
    assert_eq!(model.set_colors(1779, &[1, 2]), Err(Rejected));
    assert_eq!(model.set_multi_actions(773, &[1, 2]), Err(Rejected));
    assert_eq!(model.set_chord_words(288, &[1, 2]), Err(Rejected));
    assert_eq!(model.set_chords(&[]), Err(Rejected));
}

#[test]
fn layer_edits_respect_the_layer_limit() {
    let mut config = Configuration::default();
    assert!(config.move_to_layer(9));
    assert!(!config.move_to_layer(10));
    assert!(!config.set_layer_mask(1 << 10));
    assert!(config.set_layer_mask(0b101));
    assert_eq!(config.layers().1, 0b101);
    config.set_default_layer(0x7f);
    assert_eq!(config.default_layer(), 0x7e);
}

#[test]
fn a_session_reset_fails_a_pending_save_and_drops_requests() {
    let mut config = Configuration::default();
    config.set_bootloader_available(true);
    assert!(config.request_loader());
    assert!(config.trigger_macro(3));
    assert!(!config.trigger_macro(128));
    config.save_state = SaveState::Pending;
    config.reset_session();
    assert_eq!(config.save_state, SaveState::Failed);
    assert!(!config.take_bootloader_request());
    assert!(config.trigger.is_none());
}

#[test]
fn a_saved_chord_window_overrides_the_factory_default() {
    let window = scalar("chords.window");
    let mut model = Model::default();
    model.set_scalar(window, 10).unwrap();
    let mut record = std::vec![0u8; MAX_RECORD];
    let len = model.encode_record(&mut record).unwrap();
    let mut loaded = Model::decode_record(&record[..len]).unwrap();
    let mut keyboard = Keyboard::default();
    loaded.apply_settings(&mut keyboard, &mut |_| {});
    assert_eq!(loaded.scalar(window), Some(10));
    assert_eq!(keyboard.chords.status()[1], 10);
}

#[test]
fn an_unsaved_keyboard_runs_the_settings_it_reports() {
    let model = Model::default();
    let get = |name| model.scalar(scalar(name)).unwrap();
    let keyboard = Keyboard::default();
    assert_eq!(get("chords.window"), 30);
    assert_eq!(keyboard.chords.status()[1], get("chords.window"));
    assert_eq!(
        Configuration::new().engine_state(0),
        keyboard.chords.status()
    );
    assert_eq!(get("autoshift.enabled"), 0);
    assert_eq!(
        keyboard.shift.auto_state()[..2],
        [get("autoshift.enabled"), get("autoshift.timeout")]
    );
    let timing = keyboard.entries.timing;
    assert_eq!(
        [timing.hold, timing.tap_window].map(u32::from),
        [get("taphold.hold"), get("taphold.tapWindow")].map(u32::from)
    );
}
