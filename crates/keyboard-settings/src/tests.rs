use super::*;
extern crate std;
use std::vec::Vec;

#[test]
fn factory_lighting_reaches_the_display_before_the_first_save() {
    let mut model = Model::new();
    let mut display = Display::default();
    model.apply_lighting(&mut display);
    assert_eq!(display.state.palette.as_slice(), model.palette());
    assert_eq!(display.state.colors.unpack(), model.colors().unpack());
    assert_eq!(display.state.brightness, model.settings().brightness()[0]);
    assert_eq!(display.state.mode, model.mode());
}

#[test]
fn scalars_reject_out_of_range_values() {
    for i in 0..Model::scalar_count() {
        let (name, min, max) = Model::scalar_info(i).unwrap();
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
    let colors: Vec<u8> = (0..keyboard_engine::geometry::COLORS)
        .map(|i| (i % 16) as u8)
        .collect();
    model.set_colors(0, &colors).unwrap();
    model
        .set_chords(&[0, 1, 2, 255, 255, 255, 255, 4, 5])
        .unwrap();
    model.set_mode(4).unwrap();
    model.set(Field::MouseMaxSpeed, 90).unwrap();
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
    assert_eq!(loaded.tables.multi_actions, model.tables.multi_actions);
    assert_eq!(loaded.tables.macros, model.tables.macros);
    assert_eq!(loaded.tables.palette, model.tables.palette);
    assert_eq!(loaded.tables.colors, model.tables.colors);
    assert_eq!(loaded.tables.chords, model.tables.chords);
    assert_eq!(loaded.tables.mode, 4);
    assert_eq!(loaded.keyscan, 9);
    assert_eq!(loaded.layer_name(2), Some("Gaming"));
    assert_eq!(loaded.layer_name(0), model.layer_name(0));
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
    assert_eq!(loaded.tables.macros, model.tables.macros);
    let mut bad = [12, 0, 3, 0, 0x80 | Field::CapsWordEnabled as u8, 2, 63, 0];
    let loaded = Model::decode_record(&bad).unwrap();
    assert_eq!(loaded.settings, Settings::DEFAULT);
    bad[5] = 1;
    assert!(
        Model::decode_record(&bad)
            .unwrap()
            .settings
            .caps_word
            .enabled
    );
    bad[6] = 0xff;
    assert!(Model::decode_record(&bad).is_err());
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
    let mut model = Model::default();
    model.set(Field::ChordWindow, 10).unwrap();
    let mut record = std::vec![0u8; MAX_RECORD];
    let len = model.encode_record(&mut record).unwrap();
    let mut loaded = Model::decode_record(&record[..len]).unwrap();
    let mut keyboard = Keyboard::default();
    loaded.apply_settings(&mut keyboard, &mut |_| {});
    assert_eq!(loaded.settings.chords.window_ms, 10);
    assert_eq!(keyboard.chords.status()[1], 10);
}

#[test]
fn defy_factory_thumb_keys_send_the_greeting_and_editing_shortcuts() {
    fn reports(column: usize, held: impl Fn(u32) -> bool) -> Vec<(u8, usize)> {
        let mut keyboard = Keyboard::default();
        Configuration::new().apply_keyboard(&mut keyboard);
        let mut strokes = Vec::new();
        for now in 0..600 {
            keyboard.tick(now);
            let mut rows = [0; 5];
            if held(now) {
                rows[4] = 1 << column;
            }
            keyboard.scan_rows(
                rows,
                || {},
                |event| {
                    if let Output::Keyboard(report) = event {
                        for (i, &bits) in report[2..].iter().enumerate() {
                            if bits != 0 {
                                strokes.push((report[1], i * 8 + bits.trailing_zeros() as usize));
                            }
                        }
                    }
                },
            );
        }
        strokes
    }
    assert_eq!(reports(0, |t| t < 20), [(1, 6)]);
    assert_eq!(reports(0, |t| t < 300), [(1, 25)]);
    assert_eq!(reports(0, |t| t < 20 || (50..350).contains(&t)), [(3, 25)]);
    assert_eq!(reports(0, |t| t < 20 || (50..70).contains(&t)), [(1, 27)]);
    assert_eq!(
        reports(15, |t| t < 20),
        [
            (32, 11),
            (0, 8),
            (0, 28),
            (0, 54),
            (0, 44),
            (32, 7),
            (0, 28),
            (0, 10),
            (0, 16),
            (0, 4),
            (0, 23),
            (0, 8)
        ]
    );
}

#[test]
fn defy_navigation_is_one_shot_and_fkeys_is_momentary() {
    let mut keyboard = Keyboard::default();
    let mut scan = |time, second_row, thumbs| {
        keyboard.tick(time);
        keyboard.scan_rows([0, second_row, 0, 0, thumbs], || {}, |_| {});
        keyboard.top_layer()
    };
    assert_eq!(scan(0, 0, 1 << 12), 1);
    assert_eq!(scan(10, 0, 0), 1);
    assert_eq!(scan(50, 1 << 3, 0), 0);
    assert_eq!(scan(60, 0, 0), 0);
    assert_eq!(scan(100, 0, 2), 2);
    assert_eq!(scan(110, 0, 0), 0);
}

#[test]
fn a_live_edit_keeps_factory_fallthrough_on_navigation() {
    let mut keyboard = Keyboard::default();
    keyboard.activate(1, |_| {});
    let mut model = Model::default();
    model.set_keys(1, &[4]).unwrap();
    model.apply_keymap(&mut keyboard);
    let mut events = Vec::new();
    keyboard.scan_rows([0, 0, 0, 0, 4], || {}, |event| events.push(event));
    assert!(matches!(events.as_slice(), [Output::Keyboard(report)] if report[7] == 16));
}

#[test]
fn an_unsaved_keyboard_runs_the_settings_it_reports() {
    let model = Model::default();
    let settings = model.settings();
    let keyboard = Keyboard::default();
    assert_eq!(settings.chords.window_ms, 30);
    assert_eq!(keyboard.chords.status()[1], settings.chords.window_ms);
    assert_eq!(
        Configuration::new().engine_state(0),
        keyboard.chords.status()
    );
    assert!(!settings.auto_shift.enabled);
    assert_eq!(
        keyboard.shift.auto_state()[..2],
        [
            u16::from(settings.auto_shift.enabled),
            settings.auto_shift.hold_ms
        ]
    );
    assert_eq!(keyboard.entries.timing, settings.tap_hold);
}

#[test]
fn settings_match_the_board_capabilities() {
    use Field::*;
    assert_eq!(Field::from_id(16), None);
    assert!(!Settings::default().caps_word.enabled);
    assert_eq!(Configuration::new().engine_state(2), &[0, 0, 5000, 3]);
    for board in keyboards::ALL {
        let schema = Schema::for_board(board);
        let has = |field| schema.fields().contains(&field);
        let f = board.features;
        for field in [
            CapsWordEnabled,
            CapsWordIdleTimeout,
            ContinueOnDigits,
            ContinueOnBackspace,
        ] {
            assert_eq!(has(field), f.caps_word);
        }
        assert_eq!(has(WiredKeys), f.lighting);
        assert_eq!(has(AnimationSpeed), f.lighting && f.animations);
        assert_eq!(has(WiredUnderglow), f.lighting && !board.strips.is_empty());
        assert_eq!(has(WirelessKeys), f.lighting && f.wireless);
        assert_eq!(has(WirelessUnderglow), f.wireless && has(WiredUnderglow));
        assert_eq!(has(BatterySaving), f.battery);
        assert_eq!(has(ChannelHop), f.wireless);
        for &field in schema.fields() {
            assert_eq!(Field::from_id(field as u8), Some(field));
            assert_eq!(Field::from_name(field.name()), Some(field));
            assert_eq!(field.path().join("."), field.name());
        }
    }
    let mut board = keyboards::DYGMA_DEFY;
    board.features = Default::default();
    let schema = Schema::for_board(&board);
    assert_eq!(schema.fields(), &[AutoShiftEnabled, AutoShiftHold]);
}

#[test]
fn record_contains_only_the_compiled_settings() {
    let mut bytes = [0; MAX_RECORD];
    let len = Model::default().encode_record(&mut bytes).unwrap();
    let mut sections = Vec::new();
    let mut data = &bytes[..len];
    while let [id, 0, lo, hi, rest @ ..] = data {
        let length = usize::from(u16::from_le_bytes([*lo, *hi]));
        sections.push(*id);
        if *id == 12 {
            let mut bytes = &rest[..length];
            for &field in SCHEMA.fields() {
                assert_eq!(bytes[0] & 63, field as u8);
                bytes = &bytes[match bytes[0] >> 6 {
                    0 | 1 => 1,
                    2 => 2,
                    _ => 3,
                }..];
            }
            assert!(bytes.is_empty());
        }
        data = &rest[length.next_multiple_of(4)..];
    }
    assert!(data.is_empty() && sections.contains(&12));
    let features = keyboards::BOARD.features;
    for (id, present) in [
        (2, features.multi),
        (3, features.macros),
        (4, features.lighting),
        (13, features.lighting),
        (6, features.chords),
        (10, features.lighting),
    ] {
        assert_eq!(sections.contains(&id), present);
    }
}

#[test]
fn packed_settings_skip_unknown_tags_of_every_width() {
    let record = [
        12, 0, 11, 0, 0x3f, 0x7f, 0xbf, 0xa5, 0xff, 0xcd, 0xab, 0xc3, 0x34, 0x12, 0x45, 0,
    ];
    let model = Model::decode_record(&record).unwrap();
    assert_eq!(model.settings.caps_word.idle_timeout_ms, 0x1234);
    assert!(model.settings.auto_shift.enabled);
}

#[test]
fn a_truncated_setting_does_not_apply_earlier_edits() {
    let mut model = Model::default();
    model.set(Field::AutoShiftEnabled, 0).unwrap();
    for (len, tag) in [(2, 0xbf), (2, 0xff), (3, 0xff)] {
        let record = [12, 0, len, 0, 0x45, tag, 0x34, 0];
        assert_eq!(model.load_record(&record), Err(Rejected));
        assert!(!model.settings.auto_shift.enabled);
    }
}

#[test]
fn packed_settings_round_trip_the_minimum_and_maximum_of_each_field() {
    for max in [false, true] {
        let mut model = Model::default();
        for &field in SCHEMA.fields() {
            let (lo, hi) = field.range();
            model.set(field, if max { hi } else { lo }).unwrap();
        }
        let mut bytes = [0; MAX_RECORD];
        let len = model.encode_record(&mut bytes).unwrap();
        assert_eq!(
            Model::decode_record(&bytes[..len]).unwrap().settings,
            model.settings
        );
        for (i, chunk) in bytes[..len].chunks(29).enumerate() {
            let mut part = [0; 29];
            assert_eq!(model.encode_part(i * 29, &mut part), len);
            assert_eq!(chunk, &part[..chunk.len()]);
        }
        assert_eq!(
            model.record_checksum(),
            (settings_store::crc32(&bytes[..len]), len)
        );
    }
}

#[test]
fn colour_edits_preserve_the_neighbour_and_reject_invalid_indices_atomically() {
    let mut model = Model::default();
    if !keyboard_engine::geometry::LIGHTING {
        assert_eq!(model.set_colors(0, &[1]), Err(Rejected));
        return;
    }
    model.set_colors(0, &[1, 2, 3, 4]).unwrap();
    model.set_colors(1, &[15, 0]).unwrap();
    assert_eq!(&model.colors().packed()[..2], &[0xf1, 0x40]);
    assert_eq!(model.set_colors(1, &[2, 16]), Err(Rejected));
    assert_eq!(model.set_colors(usize::MAX, &[0]), Err(Rejected));
    assert_eq!(&model.colors().unpack()[..4], &[1, 15, 0, 4]);
}

#[test]
fn short_sections_replace_old_tails_and_keep_interior_padding() {
    let mut model = Model::default();
    model.set_multi_actions(0, &[u16::MAX; 774]).unwrap();
    model.set_multi_actions(0, &[8, u16::MAX, 5]).unwrap();
    model.set_macros(0, &[1, 0, 2]).unwrap();
    model
        .set_colors(0, &[0; keyboard_engine::geometry::COLORS])
        .unwrap();
    if keyboard_engine::geometry::LIGHTING {
        model.set_colors(0, &[15, 0, 0, 0, 7]).unwrap();
    }
    model
        .set_chords(&[1, 1, 2, 255, 255, 255, 255, 4, 5, 6])
        .unwrap();
    let mut record = [0; MAX_RECORD];
    let len = model.encode_record(&mut record).unwrap();
    let mut loaded = Model::default();
    loaded.set_macros(2047, &[42]).unwrap();
    loaded.set_chord_words(288, &[42]).unwrap();
    if let Some(last) = keyboard_engine::geometry::COLORS.checked_sub(1) {
        loaded.set_colors(last, &[14]).unwrap();
    }
    loaded.load_record(&record[..len]).unwrap();
    assert_eq!(loaded.multi_actions(), model.multi_actions());
    assert_eq!(loaded.macros(), model.macros());
    assert_eq!(loaded.colors(), model.colors());
    assert_eq!(loaded.chords(), model.chords());
    assert!(len < MAX_RECORD - 3_500);
}

#[test]
fn full_tables_still_fit_the_maximum_record() {
    let mut model = Model::default();
    model.set_macros(2047, &[1]).unwrap();
    model.set_chord_words(288, &[1]).unwrap();
    model.set_multi_actions(773, &[1]).unwrap();
    if let Some(last) = keyboard_engine::geometry::COLORS.checked_sub(1) {
        model.set_colors(last, &[15]).unwrap();
    }
    let mut bytes = [0; MAX_RECORD];
    assert_eq!(model.encode_record(&mut bytes), Ok(MAX_RECORD));
    assert_eq!(model.encode_record(&mut [0; MAX_RECORD - 1]), Err(Rejected));
    let loaded = Model::decode_record(&bytes).unwrap();
    assert_eq!(loaded.multi_actions(), model.multi_actions());
    assert_eq!(loaded.macros(), model.macros());
    assert_eq!(loaded.colors(), model.colors());
    assert_eq!(loaded.chords(), model.chords());
}
