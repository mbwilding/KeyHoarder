use super::*;
use serde_json::json;

pub(super) fn export() -> Value {
    let mut focus = Focus::default();
    command(&mut focus, "led.brightness 41").unwrap();
    command(&mut focus, "wireless.rf.channelHop 1").unwrap();
    let backup: Vec<_> = image::backup_commands()
        .map(|name| json!({"command": name, "data":command(&mut focus, name).unwrap().trim()}))
        .collect();
    json!({"backup":backup})
}

pub(super) fn replace(json: &mut Value, name: &str, data: &str) {
    let item = json["backup"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|item| item["command"] == name)
        .unwrap();
    item["data"] = json!(data);
}

fn replay(value: &Value) -> Result<()> {
    run(&serde_json::to_vec(value)?, None, false, Format::Export)
}

#[test]
fn complete_export_flags_missing_nested_and_combo_targets_without_rewriting_tables() {
    let mut json = export();
    replace(
        &mut json,
        "keymap.custom",
        &format!("53852 53853 {}", "0 ".repeat(798)),
    );
    replace(
        &mut json,
        "macros.map",
        &format!("5 210 93 0 {}", "0 ".repeat(2044)),
    );
    let mut combos = vec![
        "1", "0", "15", "255", "255", "255", "255", "0", "1", "53854",
    ];
    for _ in 1..32 {
        combos.extend(["255", "255", "255", "255", "255", "255", "0", "0", "0"]);
    }
    replace(&mut json, "combos.map", &combos.join(" "));
    let refs = apply(
        &mut Journal::factory(),
        &serde_json::to_vec(&json).unwrap(),
        false,
        Format::Export,
    )
    .unwrap();
    assert_eq!(
        refs,
        image::template::References {
            missing_macros: 2,
            missing_combo_macros: 1,
            ..Default::default()
        }
    );
}

#[test]
fn a_shifted_battery_reply_can_be_a_valid_brightness_but_not_a_complete_table() {
    let original = export();
    for name in [
        "keymap.custom",
        "macros.map",
        "palette",
        "colormap.map",
        "superkeys.map",
        "combos.map",
    ] {
        let mut shifted = original.clone();
        replace(&mut shifted, name, "63");
        assert!(replay(&shifted).is_err(), "{name}");
    }
    let mut shifted = original.clone();
    replace(&mut shifted, "led.brightness", "63");
    let mut journal = Journal::factory();
    apply(
        &mut journal,
        &serde_json::to_vec(&shifted).unwrap(),
        false,
        Format::Export,
    )
    .unwrap();
    let mut cold = image::restore(journal.selected()).unwrap();
    assert_eq!(command(&mut cold, "led.brightness").unwrap().trim(), "63");
}

#[test]
fn complete_and_partial_exports() {
    let mut json = export();
    assert_eq!(entries(&json, Format::Export).unwrap().len(), 43);
    replay(&json).unwrap();
    let backup = json["backup"].as_array_mut().unwrap();
    backup.retain(|item| item["command"] != "combos.map");
    backup.push(json!({"command":PAIRING,"data":"excluded"}));
    assert_eq!(entries(&json, Format::Export).unwrap().len(), 42);
    replay(&json).unwrap();
}

#[test]
fn restore_preserves_omitted_fields_and_device_bytes() {
    let mut previous = export();
    replace(&mut previous, "combos.window", "42");
    replace(&mut previous, "autoshift.timeout", "201");
    replace(&mut previous, "capsword.continuation", "4");
    let mut next = export();
    replace(&mut next, "led.brightness", "78");
    next["backup"].as_array_mut().unwrap().retain(|item| {
        let name = item["command"].as_str().unwrap();
        !["combos.", "autoshift.", "capsword."]
            .iter()
            .any(|prefix| name.starts_with(prefix))
    });
    let previous = serde_json::to_vec(&previous).unwrap();
    let next = serde_json::to_vec(&next).unwrap();
    run(&next, Some(&previous), true, Format::Export).unwrap();
    assert!(run(&next, Some(b"{}"), false, Format::Export).is_err());
    assert!(run(b"{}", Some(&previous), false, Format::Export).is_err());

    let mut initial = *Journal::factory().selected();
    let opaque = [
        4..84,
        1634..1637,
        1661..1895,
        4460..4466,
        6851..6852,
        6856..8192,
    ];
    for range in opaque.clone() {
        for index in range {
            initial[index] = index.wrapping_mul(17) as u8;
        }
    }
    let mut journal = Journal::new(initial).unwrap();
    for profile in [&previous, &next] {
        apply(&mut journal, profile, false, Format::Export).unwrap();
        for range in opaque.clone() {
            assert_eq!(journal.selected()[range.clone()], initial[range]);
        }
    }
    let mut focus = image::restore(journal.selected()).unwrap();
    for (name, expected) in [
        ("combos.window", "42"),
        ("autoshift.timeout", "201"),
        ("capsword.continuation", "4"),
        ("led.brightness", "78"),
    ] {
        assert_eq!(command(&mut focus, name).unwrap().trim(), expected);
    }
}

#[test]
fn retries_cover_publication_and_retirement_only_for_changed_images() {
    let mut journal = Journal::factory();
    let data = export();
    let entries = entries(&data, Format::Export).unwrap();
    let bytes = serde_json::to_vec(&data).unwrap();
    let initial = journal.clone();
    let mirrored_then_restored = 2;
    apply(&mut journal, &bytes, false, Format::Export).unwrap();
    assert_eq!(
        interrupted_restores(initial.clone(), &entries, journal.selected())
            .unwrap()
            .retries,
        entries.len() + mirrored_then_restored + 1
    );
    assert_eq!(
        interrupted_restores(journal.clone(), &entries, journal.selected())
            .unwrap()
            .retries,
        entries.len() + mirrored_then_restored
    );
    assert_eq!(
        interrupted_transaction(initial.clone(), &entries, journal.selected(), true).unwrap(),
        (142, 4903)
    );
    assert_eq!(
        interrupted_transaction(journal.clone(), &entries, journal.selected(), true).unwrap(),
        (0, 0)
    );
    assert!(interrupted_transaction(journal.clone(), &entries, initial.selected(), true).is_err());
    assert!(retry(&journal, &entries, initial.selected()).is_err());
}

#[test]
fn previous_profile_can_block_an_otherwise_valid_restore() {
    let mut previous = export();
    replace(&mut previous, "superkeys.waitfor", "2000");
    let mut next = export();
    replace(&mut next, "superkeys.waitfor", "100");
    replay(&next).unwrap();
    let previous = serde_json::to_vec(&previous).unwrap();
    let next = serde_json::to_vec(&next).unwrap();
    assert_eq!(
        run(&next, Some(&previous), false, Format::Export)
            .unwrap_err()
            .to_string(),
        "live readback mismatch for superkeys.waitfor"
    );
}

#[test]
fn rejects_invalid_input_without_echoing_it() {
    assert!(run(b"{", None, false, Format::Export).is_err());
    let mut json = export();
    for data in ["1\nbootloader.reboot confirm", "65536", "1  2", "private"] {
        replace(&mut json, "led.fade", data);
        assert_eq!(
            replay(&json).unwrap_err().to_string(),
            "invalid decimal data for led.fade"
        );
    }
    let mut json = export();
    json["backup"]
        .as_array_mut()
        .unwrap()
        .push(json!({"command":"private","data":"private"}));
    assert_eq!(
        replay(&json).unwrap_err().to_string(),
        "unsupported backup command"
    );
    let duplicate = json["backup"][0].clone();
    json["backup"].as_array_mut().unwrap().push(duplicate);
    assert_eq!(
        replay(&json).unwrap_err().to_string(),
        "empty or duplicate backup command"
    );
}

#[test]
fn rejects_truncation_and_lossy_values() {
    let mut json = export();
    replace(&mut json, "keymap.custom", "0");
    assert!(replay(&json).is_err());
    let mut json = export();
    replace(&mut json, "colormap.map", &"16 ".repeat(1780));
    assert!(replay(&json).is_err());
    let mut json = export();
    replace(&mut json, "led.fade", "255");
    assert_eq!(
        replay(&json).unwrap_err().to_string(),
        "first stock startup mismatch for led.fade"
    );
}

#[test]
fn bazecor_legacy_tables_survive_startup_in_defy_format() {
    let mut json = export();
    replace(&mut json, "palette", &"255 80 20 99 99 99 ".repeat(8));
    let combos = format!(
        "2 1 2 3 4 255 1 53980 5 6 255 255 9 1 65535 {}",
        "255 255 255 255 255 0 0 ".repeat(30)
    );
    replace(&mut json, "combos.map", &combos);
    let mut journal = Journal::factory();
    apply(
        &mut journal,
        &serde_json::to_vec(&json).unwrap(),
        false,
        Format::Export,
    )
    .unwrap();
    let mut focus = image::restore(journal.selected()).unwrap();
    assert_eq!(
        command(&mut focus, "palette").unwrap().trim(),
        "235 60 0 20 0 0 0 99 ".repeat(8).trim()
    );
    let expected = format!(
        "2 1 2 3 4 255 255 0 1 53980 5 6 255 255 255 255 9 1 65535 {}",
        "255 255 255 255 255 255 0 0 0 ".repeat(30)
    );
    assert_eq!(
        command(&mut focus, "combos.map").unwrap().trim(),
        expected.trim()
    );
    let legacy = serde_json::to_vec(&json).unwrap();
    replace(&mut json, "combos.map", &expected);
    replace(&mut json, "palette", &"235 60 0 20 0 0 0 99 ".repeat(8));
    compare(&legacy, &serde_json::to_vec(&json).unwrap()).unwrap();
    replace(&mut json, "palette", &"1 2 3 4 ".repeat(16));
    let original = json.clone();
    adapt_tables(&mut json).unwrap();
    assert_eq!(json, original);
}

#[test]
fn malformed_legacy_tables_never_reach_the_journal() {
    for invalid in [
        json!(true),
        json!(null),
        json!([]),
        json!({"backup":[false]}),
    ] {
        assert!(replay(&invalid).is_err());
    }
    for (name, data) in [
        ("palette", "256 1 1 ".repeat(16)),
        ("palette", "1 ".repeat(47)),
        ("combos.map", "0 ".repeat(224)),
        ("combos.map", "0 ".repeat(226)),
        ("combos.map", "0 ".repeat(288)),
    ] {
        let mut json = export();
        replace(&mut json, name, &data);
        let mut journal = Journal::factory();
        let original = *journal.selected();
        assert!(
            apply(
                &mut journal,
                &serde_json::to_vec(&json).unwrap(),
                false,
                Format::Export
            )
            .is_err()
        );
        assert!(journal.selected() == &original);
    }
}

#[test]
fn timing_replay_checks_combined_words_and_identifies_stock_truncation() {
    let mut split = export();
    let mut decimal = export();
    for name in [
        "mouse.speedDelay",
        "mouse.accelDelay",
        "mouse.wheelDelay",
        "qukeys.holdTimeout",
    ] {
        replace(&mut split, name, "1 2");
        replace(&mut decimal, name, "513");
        for invalid in ["256 0", "0 256", "1 2 3"] {
            assert_eq!(
                Entry::new(name, invalid).err().unwrap().to_string(),
                format!("invalid timing bytes for {name}")
            );
        }
        assert!(!Entry::new(name, "255").unwrap().truncates_on_stock);
        assert!(Entry::new(name, "256").unwrap().truncates_on_stock);
    }
    let mut previous = None;
    for (profile, risks) in [(split, 0), (decimal, 4)] {
        assert_eq!(
            entries(&profile, Format::Export)
                .unwrap()
                .iter()
                .filter(|entry| entry.truncates_on_stock)
                .count(),
            risks
        );
        let mut journal = Journal::factory();
        apply(
            &mut journal,
            &serde_json::to_vec(&profile).unwrap(),
            false,
            Format::Export,
        )
        .unwrap();
        if let Some(first) = previous {
            assert!(journal.selected() == &first);
        }
        previous = Some(*journal.selected());
    }
}

#[test]
fn detects_superkey_overlap_overwritten_by_a_later_minimum_hold_or_missing_from_backup() {
    let mut profile = export();
    replace(&mut profile, "qukeys.minimumHoldTime", "57");
    replace(&mut profile, "superkeys.overlap", "42");
    replay(&profile).unwrap();
    let backup = profile["backup"].as_array_mut().unwrap();
    let index = backup
        .iter()
        .position(|item| item["command"] == "superkeys.overlap")
        .unwrap();
    let item = backup.remove(index);
    backup.insert(0, item);
    let mismatch = "live readback mismatch for superkeys.overlap";
    assert_eq!(replay(&profile).unwrap_err().to_string(), mismatch);
    profile["backup"].as_array_mut().unwrap().remove(0);
    assert_eq!(replay(&profile).unwrap_err().to_string(), mismatch);
}

#[test]
fn interrupted_cross_table_restore_identifies_mixed_macro_bindings_in_either_order() {
    let start = Journal::factory();
    let original = restart(
        &start,
        &[Entry::new("macros.map", "8 23 0 0").unwrap()],
        Replay::Remaining,
    )
    .unwrap();
    let mut edits = [
        Entry::new("keymap.custom", "53852").unwrap(),
        Entry::new("combos.map", "1 0 15 255 255 255 255 0 1 53852").unwrap(),
        Entry::new("macros.map", "8 28 0 0").unwrap(),
    ];
    let expected = restart(&original, &edits, Replay::Remaining).unwrap();
    let mut focus = image::restore(expected.selected()).unwrap();
    for entry in &mut edits {
        entry.expected = decimal(command(&mut focus, entry.name).unwrap().trim()).unwrap();
    }
    let stops = |initial: &Journal, entries: &[Entry<'_>]| {
        let result = interrupted_restores(initial.clone(), entries, expected.selected()).unwrap();
        (
            result.mixed_positions,
            result.mixed_combos,
            result.mixed_resumes,
        )
    };
    assert_eq!(stops(&original, &edits), (2, 1, 2));
    assert_eq!(stops(&expected, &edits), (0, 0, 0));
    edits.reverse();
    assert_eq!(stops(&original, &edits), (0, 0, 2));
}

#[test]
fn moving_a_superkey_can_change_either_hand_after_a_suffix_retry() {
    let initial = restart(
        &Journal::factory(),
        &[
            Entry::new("superkeys.map", "4 7 1 1 1 1").unwrap(),
            Entry::new("keymap.custom", "53980 0").unwrap(),
        ],
        Replay::Remaining,
    )
    .unwrap();
    let mut entries = [
        Entry::new("superkeys.map", "6 25 1 1 1 1").unwrap(),
        Entry::new("keymap.custom", "0 53980").unwrap(),
        Entry::new("led.brightness", "55").unwrap(),
    ];
    let expected = restart(&initial, &entries, Replay::Remaining).unwrap();
    let mut focus = image::restore(expected.selected()).unwrap();
    for entry in &mut entries {
        entry.expected = decimal(command(&mut focus, entry.name).unwrap().trim()).unwrap();
    }
    for _ in 0..2 {
        let result = interrupted_restores(initial.clone(), &entries, expected.selected()).unwrap();
        assert_eq!((result.mixed_actions, result.resumed_actions), (1, 3));
        assert_eq!(result.mixed_resumes, 0);
        entries.swap(0, 1);
    }
}

#[test]
fn cached_restore_can_hide_persistent_and_volatile_setter_loss() {
    let initial = Journal::factory();
    let entries = [
        Entry::new("led.brightness", "17").unwrap(),
        Entry::new(VOLATILE, "37").unwrap(),
        Entry::new("qukeys.holdTimeout", "45 1").unwrap(),
    ];
    let end = restart(&initial, &entries, Replay::Full).unwrap();
    assert_eq!(
        cached_retry(&initial, &entries, end.selected()).unwrap(),
        CachedRetry { live: 3, saved: 2 }
    );
    assert_eq!(
        cached_retry(&end, &entries, end.selected()).unwrap(),
        CachedRetry { live: 1, saved: 0 }
    );
}

#[test]
fn suffix_replay_separates_unsaved_edits_from_volatile_values() {
    let start = Journal::factory();
    let entries = [
        Entry::new("led.brightness", "17").unwrap(),
        Entry::new(VOLATILE, "9").unwrap(),
        Entry::new("led.fade", "1").unwrap(),
    ];
    let mut saved = start.clone();
    let mut session = Session::open(&mut saved).unwrap();
    for entry in &entries {
        write(session.focus(), entry).unwrap();
    }
    flush(&mut session).unwrap();
    let result = interrupted_restores(start, &entries, saved.selected()).unwrap();
    assert_eq!(
        result,
        Restarts {
            retries: 5,
            repaired_resumes: 5,
            lost_before: 3,
            partial: 3,
            lost_partial: 2,
            lost_after: 0,
            volatile: 2,
            ..Default::default()
        }
    );
    let repeat = interrupted_restores(saved.clone(), &entries, saved.selected()).unwrap();
    assert_eq!(
        repeat,
        Restarts {
            retries: 3,
            lost_before: 0,
            partial: 3,
            lost_partial: 0,
            lost_after: 0,
            volatile: 2,
            ..Default::default()
        }
    );
}

#[test]
fn split_rehearsal_preserves_unrelated_words_and_existing_byte_pairs() {
    let initial = Journal::factory();
    for value in [256, 257, 511, 512, 1000, 2000, 0x1234, 0xabcd, 65534, 65535] {
        let decimal = value.to_string();
        let entries = [
            Entry::new("mouse.speedDelay", &decimal).unwrap(),
            Entry::new("mouse.accelDelay", "0 2").unwrap(),
            Entry::new("mouse.wheelDelay", "255").unwrap(),
            Entry::new("qukeys.holdTimeout", &decimal).unwrap(),
            Entry::new("superkeys.timeout", "4321").unwrap(),
        ];
        let original = restart(&initial, &entries, Replay::Full).unwrap();
        let split = restart(&initial, &entries, Replay::SplitTimings).unwrap();
        assert!(original.selected() == split.selected());
        let mut cold = image::restore(split.selected()).unwrap();
        check(&mut cold, &entries, "split", true).unwrap();
    }
}

#[test]
fn template_replays_only_the_supplied_prefixes_and_retains_nonzero_tails() {
    let mut json = export();
    replace(&mut json, "macros.map", "  8 23 0 0  ");
    replace(&mut json, "superkeys.map", "4 224 1 1 1 1 0 ");
    assert!(entries(&json, Format::Export).is_err());
    let backup = json["backup"].as_array_mut().unwrap();
    for name in ["macs", "peer_ids", "remove", "deviceName", "list"] {
        backup.push(json!({"command":format!("wireless.bluetooth.{name}"),"data":""}));
    }
    backup.push(json!({"command":PAIRING,"data":""}));
    let mut previous = *Journal::factory().selected();
    let mut focus = image::restore(&previous).unwrap();
    command(&mut focus, "macros.map 8 5 0 0 8 42 0 0").unwrap();
    command(&mut focus, "superkeys.map 7 224 1 1 1 1 0 8 224 1 1 1 1").unwrap();
    image::save(&mut focus, &mut previous).unwrap();
    let mut prefix = entries(&json, Format::Template).unwrap();
    let supplied = prepare_tables(&mut focus, Format::Template, &mut prefix).unwrap();
    assert_eq!((supplied.macro_bytes, supplied.superkey_words), (4, 7));
    let mut journal = Journal::new(previous).unwrap();
    apply(
        &mut journal,
        &serde_json::to_vec(&json).unwrap(),
        false,
        Format::Template,
    )
    .unwrap();
    let mut restored = image::restore(journal.selected()).unwrap();
    assert!(
        command(&mut restored, "macros.map")
            .unwrap()
            .starts_with("8 23 0 0 8 42 0 0 ")
    );
    assert!(
        command(&mut restored, "superkeys.map")
            .unwrap()
            .starts_with("4 224 1 1 1 1 0 8 224 1 1 1 1 ")
    );
}

#[test]
fn template_does_not_accept_peer_operations_or_malformed_tables() {
    let mut json = export();
    json["backup"]
        .as_array_mut()
        .unwrap()
        .push(json!({"command":"wireless.bluetooth.remove","data":"1"}));
    assert!(entries(&json, Format::Template).is_err());
    replace(&mut json, "wireless.bluetooth.remove", "");
    assert!(entries(&json, Format::Export).is_err());
    for (name, data) in [
        ("macros.map", "".to_string()),
        ("macros.map", "0 ".repeat(2049)),
        ("superkeys.map", "0 ".repeat(775)),
        ("keymap.custom", "4 ".repeat(799)),
    ] {
        let mut bad = json.clone();
        replace(&mut bad, name, &data);
        assert!(
            run(
                &serde_json::to_vec(&bad).unwrap(),
                None,
                false,
                Format::Template
            )
            .is_err()
        );
    }
    let template = serde_json::to_vec(&json).unwrap();
    assert!(run(&template, Some(&template), false, Format::Template).is_err());
}

#[test]
fn recovery_rejects_malformed_rows_after_valid_settings() {
    let mut profile = export();
    profile["neuronID"] = json!("abc");
    let check = |v: &Value| crate::backup(v.to_string().as_bytes(), "abc");
    assert!(check(&profile).is_ok());
    for replacement in [
        json!(null),
        json!({}),
        json!({"command":"led.brightness"}),
        json!({"command":"unsupported","data":"1"}),
    ] {
        let mut malformed = profile.clone();
        malformed["backup"]
            .as_array_mut()
            .unwrap()
            .push(replacement);
        assert!(check(&malformed).is_err());
    }
    for value in [
        json!(null),
        json!({}),
        json!([]),
        json!(true),
        json!(17),
        json!(""),
        json!("private"),
        json!("999"),
        json!("17 18"),
    ] {
        let mut malformed = profile.clone();
        let rows = malformed["backup"].as_array_mut().unwrap();
        let index = rows
            .iter()
            .position(|row| row["command"] == "led.brightness")
            .unwrap();
        let mut row = rows.remove(index);
        row["data"] = value;
        rows.push(row);
        let error = check(&malformed).unwrap_err().to_string();
        assert!(!error.contains("private"));
    }
}

#[test]
fn export_padding_matches_bazecor_before_numeric_validation() {
    let original = export();
    for pad in [" ", "  ", "\t", "\r\n", "\u{a0}", "\u{feff}", " \t\r\n"] {
        let mut padded = original.clone();
        for row in padded["backup"].as_array_mut().unwrap() {
            row["data"] = json!(format!("{pad}{}{pad}", row["data"].as_str().unwrap()));
        }
        assert_eq!(
            validated_export(padded).unwrap(),
            validated_export(original.clone()).unwrap()
        );
    }
    for sep in [
        "  ", "\t", ",", ";", "\r", "\n", "\u{a0}", "\u{feff}", "\u{85}",
    ] {
        let mut invalid = original.clone();
        replace(
            &mut invalid,
            "macros.map",
            &format!("3{sep}7{}", " 0".repeat(2046)),
        );
        assert!(validated_export(invalid).is_err());
    }
    for pad in ["\u{85}", ",", ";"] {
        let mut invalid = original.clone();
        replace(&mut invalid, "led.brightness", &format!("17{pad}"));
        assert!(validated_export(invalid).is_err());
    }
}

#[test]
fn legacy_palette_count_precedes_trimming() {
    let rgb = "3 7 8 ".repeat(16);
    for pad in [" ", "\t ", "\r\n", "\u{feff}"] {
        let mut json = export();
        replace(&mut json, "palette", &format!("{}{pad}", rgb.trim_end()));
        adapt_tables(&mut json).unwrap();
        assert_eq!(
            entries(&json, Format::Export)
                .unwrap()
                .iter()
                .find(|entry| entry.name == "palette")
                .unwrap()
                .data,
            "0 4 5 3 ".repeat(16).trim_end()
        );
    }
    for pad in [" \t", " \r\n", " \u{feff}", " \u{a0}"] {
        let mut json = export();
        replace(&mut json, "palette", &format!("{}{pad}", rgb.trim_end()));
        assert_eq!(
            validated_export(json).unwrap_err().to_string(),
            "Bazecor would skip RGB palette conversion"
        );
    }
}
