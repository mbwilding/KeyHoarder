use super::*;

type Values = std::collections::HashMap<&'static str, (Vec<u16>, bool)>;

pub(crate) fn validated_export(mut json: Value) -> Result<Values> {
    adapt_tables(&mut json)?;
    let commands = entries(&json, Format::Export)?;
    let initial = Journal::factory();
    let saved = restart(&initial, &commands, Replay::Full)?;
    let mut cold = image::restore(saved.selected()).map_err(|_| "cannot reopen compared export")?;
    check(&mut cold, &commands, "compared export", true)?;
    check_stock_starts(saved.selected(), &commands)?;
    volume::check_restore(initial.selected(), &commands, &commands, saved.selected())?;
    Ok(commands
        .into_iter()
        .map(|entry| (entry.name, (entry.expected, entry.truncates_on_stock)))
        .collect())
}

fn differences(first: &[u8], second: &[u8]) -> Result<(usize, Vec<&'static str>)> {
    let parse = |data: &[u8]| {
        validated_export(serde_json::from_slice(data).map_err(|_| "invalid backup JSON")?)
    };
    let left = parse(first)?;
    let right = parse(second)?;
    let mut compared = 0;
    let mut changed = Vec::new();
    for name in image::backup_commands() {
        if [&left, &right]
            .iter()
            .any(|values| values.get(name).is_some_and(|(_, truncates)| *truncates))
        {
            eprintln!(
                "Stock 2.6.0 would truncate a single decimal for {name}. Check its low and high bytes."
            );
        }
        if left.contains_key(name) || right.contains_key(name) {
            compared += 1;
            if left.get(name) != right.get(name) {
                changed.push(name);
            }
        }
    }
    Ok((compared, changed))
}

pub(crate) fn compare(first: &[u8], second: &[u8]) -> Result<()> {
    let (compared, changed) = differences(first, second)?;
    println!(
        "Compared {compared} numeric settings offline. Pairing, device identity and metadata excluded."
    );
    if !changed.is_empty() {
        return Err(format!("Changed or missing settings: {}", changed.join(", ")).into());
    }
    println!("Supplied numeric settings match. This cannot verify how either export was captured.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::{export, replace};
    use super::*;
    fn encode(json: &Value) -> Vec<u8> {
        serde_json::to_vec(json).unwrap()
    }

    #[test]
    fn compares_scalars_tables_and_omissions_without_values() {
        let json = export();
        let mut other = json.clone();
        other["backup"].as_array_mut().unwrap().reverse();
        assert!(differences(&encode(&json), &encode(&other)).is_err());
        other = json.clone();
        let backup = other["backup"].as_array_mut().unwrap();
        let at = |name: &str| {
            backup
                .iter()
                .position(|entry| entry["command"] == name)
                .unwrap()
        };
        let pair = (at("led.brightness"), at("led.brightnessUG"));
        backup.swap(pair.0, pair.1);
        other["neuronID"] = Value::String("private".into());
        assert_eq!(
            differences(&encode(&json), &encode(&other)).unwrap(),
            (43, vec![])
        );
        replace(&mut other, "led.brightness", "63");
        replace(
            &mut other,
            "macros.map",
            &format!("8 23 {}", "0 ".repeat(2046)),
        );
        other["backup"]
            .as_array_mut()
            .unwrap()
            .retain(|entry| entry["command"] != "combos.window");
        let (count, changed) = differences(&encode(&json), &encode(&other)).unwrap();
        assert_eq!(count, 43);
        assert_eq!(changed.len(), 3);
        for name in ["led.brightness", "macros.map", "combos.window"] {
            assert!(changed.contains(&name));
        }
        let message = compare(&encode(&json), &encode(&other))
            .unwrap_err()
            .to_string();
        assert!(!message.contains("63") && !message.contains("private"));
    }

    #[test]
    fn compare_with_an_independent_capture_catches_shifted_numeric_replies() {
        let original = export();
        let direct = encode(&original);
        let mut results = Vec::new();
        for value in ["0", "1", "63", "100"] {
            let mut equal = 0;
            let mut valid_changes = 0;
            let mut invalid = 0;
            for name in image::backup_commands() {
                let mut cached = original.clone();
                replace(&mut cached, name, value);
                let encoded = encode(&cached);
                match differences(&direct, &encoded) {
                    Ok((43, changed)) if changed.is_empty() => {
                        assert_eq!(cached, original);
                        equal += 1;
                    }
                    Ok((43, changed)) => {
                        assert_eq!(changed, [name]);
                        valid_changes += 1;
                    }
                    Err(_) => invalid += 1,
                    _ => unreachable!(),
                }
            }
            results.push((equal, valid_changes, invalid));
        }
        assert_eq!(results, [(6, 29, 8), (7, 28, 8), (0, 30, 13), (1, 29, 13)]);
    }

    #[test]
    fn matching_profiles_can_still_be_repaired_by_stock_on_boot() {
        for (name, stable, reset) in [
            ("mouse.speedDelay", "254 255", "255 255"),
            ("mouse.accelDelay", "254 255", "255 255"),
            ("mouse.wheelDelay", "254 255", "255 255"),
            ("qukeys.holdTimeout", "96 234", "97 234"),
            ("led.fade", "254", "255"),
        ] {
            let mut profile = export();
            replace(&mut profile, name, stable);
            let bytes = encode(&profile);
            assert!(compare(&bytes, &bytes).is_ok(), "{name}");
            replace(&mut profile, name, reset);
            let bytes = encode(&profile);
            let error = compare(&bytes, &bytes).unwrap_err().to_string();
            assert_eq!(error, format!("first stock startup mismatch for {name}"));
        }
    }

    #[test]
    fn distinguishes_stock_timing_truncation_and_rejects_partial_profiles() {
        let mut first = export();
        replace(&mut first, "mouse.speedDelay", "45 1");
        let mut other = first.clone();
        replace(&mut other, "mouse.speedDelay", "301");
        assert_eq!(
            differences(&encode(&first), &encode(&other)).unwrap().1,
            ["mouse.speedDelay"]
        );
        replace(&mut first, "mouse.speedDelay", "45 0");
        replace(&mut other, "mouse.speedDelay", "45");
        assert!(
            differences(&encode(&first), &encode(&other))
                .unwrap()
                .1
                .is_empty()
        );
        replace(&mut other, "superkeys.map", "63");
        assert!(differences(&encode(&first), &encode(&other)).is_err());
    }
}
