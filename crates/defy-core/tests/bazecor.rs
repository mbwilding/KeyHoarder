use defy_core::focus::image::eeprom::{Eeprom, Operation, Outcome};
use defy_core::focus::image::journal::{Journal, Outcome as JournalOutcome, Progress, Session};
use defy_core::focus::{Focus, image};
use std::collections::HashSet;

const STOCK_HELP: &str = include_str!("../../../fixtures/defy-usb/focus-help.txt");

fn request(focus: &mut Focus, command: &str) -> String {
    for byte in command.bytes() {
        assert!(focus.push(byte).is_none());
    }
    let bytes = focus.push(b'\n').expect("missing Focus frame");
    let response = std::str::from_utf8(bytes).expect("non UTF-8 reply");
    let body = response
        .strip_suffix("\r\n.\r\n")
        .expect("incomplete reply");
    assert!(!body.split("\r\n").any(|line| line.ends_with('.')));
    body.trim().to_owned()
}

fn backup_names(help: &str) -> Vec<&str> {
    let skip = [
        "eeprom",
        "hardware",
        "settings.valid?",
        "settings.version",
        "settings.crc",
        "keymap.default",
        "layer",
        "help",
        "version",
        "led.mode",
        "led.theme",
        "led.at",
        "led.setMultiple",
        "led.getMultiple",
        "led.setAll",
        "macros.trigger",
        "macros.memory",
        "upgrade",
        "settings.printConfig",
        "settings.aliveInterval",
        "settings.spiSpeed",
        "settings.cpuSpeed",
        "settings.ledDriverPullUp",
        "settings.underGlow",
        "settings.ledDriver",
        "wireless.battery.left",
        "wireless.battery.right",
        "autoshift.state",
        "capsword.state",
        "combos.state",
        "wireless.rf.syncPairing",
    ];
    let mut names: Vec<_> = help
        .lines()
        .filter(|line| !line.trim().is_empty() && !skip.iter().any(|s| line.contains(s)))
        .collect();
    if !names.contains(&"led.brightnessUG") {
        names.push("led.brightnessUG");
    }
    names
}

fn fields(raw: &str) -> Vec<u16> {
    assert!(!raw.is_empty());
    raw.split(' ')
        .map(|token| token.parse().expect("invalid decimal field"))
        .collect()
}

fn edit(focus: &mut Focus, name: &str) {
    let initial = fields(&request(focus, name));
    let mut next = initial.clone();
    match name {
        "combos.map" => next[..10].copy_from_slice(&[1, 4, 5, 255, 255, 255, 255, 0, 1, 44]),
        "macros.map" => next = vec![6, 4, 0, 0],
        "superkeys.map" => next = vec![4, 1, 1, 1, 1, 0, 0],
        "keymap.custom" => {
            next.fill(65535);
            next[0] = 4;
            next[799] = 5;
        }
        "colormap.map" => next.fill(15),
        "palette" => next.fill(255),
        "combos.window" => next[0] = 48,
        "mouse.speedDelay" | "mouse.accelDelay" | "mouse.wheelDelay" => next[0] = 513,
        _ => {
            assert_eq!(initial.len(), 1, "{name}");
            next[0] ^= 1;
        }
    }
    let data = if name.starts_with("mouse.") && name.ends_with("Delay") {
        "1 2".to_owned()
    } else {
        next.iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(" ")
    };
    request(focus, &format!("{name} {data}"));
    let changed = fields(&request(focus, name));
    assert_ne!(initial, changed, "{name}");
    assert!(changed.starts_with(&next), "{name}");
}

fn restore(focus: &mut Focus, mut backup: Vec<(&str, String)>) {
    let mut seen = HashSet::new();
    let allowed = backup_names(STOCK_HELP);
    let help = request(focus, "help");
    let supported = backup_names(&help);
    for (name, _) in &backup {
        assert!(allowed.contains(name) && supported.contains(name) && seen.insert(*name));
    }
    let index = |name| backup.iter().position(|(cmd, _)| *cmd == name).unwrap();
    let (keys, supers) = (index("keymap.custom"), index("superkeys.map"));
    if supers > keys {
        let item = backup.remove(supers);
        backup.insert(keys, item);
    }
    let mut initial = [0xff; image::SIZE];
    image::save(focus, &mut initial).unwrap();
    let mut storage = Eeprom::begin(initial);
    let mut journal = Journal::new(initial).unwrap();
    let mut paired = Journal::new(initial).unwrap();
    let mut session = Session::open(&mut paired).unwrap();
    let mut last_commit = 0;
    assert_eq!(storage.poll(0), Operation::Idle);
    for (index, (name, data)) in backup.iter().enumerate() {
        let now = (index as u32 + 1) * 10;
        let _ = fields(data);
        request(focus, &format!("{name} {data}"));
        let commit = storage.capture(focus, now).unwrap();
        assert_eq!(commit, *name != "wireless.rf.channelHop", "{name}");
        if commit {
            last_commit = now;
        }
        assert_eq!(storage.poll(now), Operation::Idle);
        assert!(storage.pages() == &initial);
        let mut reset = storage.clone();
        let mut paused = storage.clone();
        assert_eq!(paused.poll(last_commit + 1000), Operation::Idle);
        if storage.pending() {
            assert_eq!(reset.flush(), Operation::Erase);
            assert_eq!(paused.poll(last_commit + 1001), Operation::Erase);
            for fork in [&mut reset, &mut paused] {
                assert_eq!(fork.finish(Outcome::Completed), Operation::Write);
                assert_eq!(fork.finish(Outcome::Completed), Operation::Idle);
            }
        }
        assert!(reset.pages() == paused.pages());
        let previous = *journal.selected();
        assert_eq!(
            journal.install(reset.pages(), |cut| {
                assert!(cut.selected() == &previous || cut.selected() == reset.pages());
                true
            }),
            Ok(JournalOutcome::Complete)
        );
        assert!(journal.selected() == reset.pages());
        request(session.focus(), &format!("{name} {data}"));
        let start = index as u32 * 2000;
        let state = session.poll(start);
        if commit {
            assert_eq!(state, Progress::Wait(1001));
            assert_eq!(session.poll(start + 1000), Progress::Wait(1));
        } else {
            assert_eq!(state, Progress::Idle);
        }
        assert!((0..512).any(|_| {
            let state = session.poll(start + 1001);
            let selected = session.journal().selected();
            assert!(selected == &previous || selected == reset.pages(), "{name}");
            assert!(matches!(state, Progress::More | Progress::Idle));
            state == Progress::Idle
        }));
        assert!(session.journal().selected() == reset.pages(), "{name}");
        let mut boot = image::restore(journal.selected()).unwrap();
        if *name != "wireless.rf.channelHop" {
            assert!(fields(&request(&mut boot, name)) == fields(data), "{name}");
        }
    }
    request(focus, "led.mode 0");
    assert!(!storage.capture(focus, last_commit + 100).unwrap());
    assert_eq!(storage.poll(last_commit + 1000), Operation::Idle);
    assert_eq!(storage.poll(last_commit + 1001), Operation::Erase);
    assert_eq!(storage.finish(Outcome::Completed), Operation::Write);
    assert_eq!(storage.finish(Outcome::Completed), Operation::Idle);
    let mut boot = image::restore(storage.pages()).unwrap();
    let mut first = image::boot::replay(storage.pages()).unwrap();
    let mut second = image::boot::replay(&first.buffer).unwrap();
    assert!(first.buffer == *storage.pages());
    assert!(first.buffer == second.buffer);
    for (name, data) in backup {
        let received = request(focus, name);
        assert!(
            fields(&received) == fields(&data),
            "readback mismatch for {name}"
        );
        let restored = request(&mut boot, name);
        for startup in [&mut first.focus, &mut second.focus] {
            assert!(
                request(startup, name) == restored,
                "startup mismatch for {name}"
            );
        }
        if name == "wireless.rf.channelHop" {
            assert_eq!(restored, "0");
        } else {
            assert!(
                fields(&restored) == fields(&data),
                "reset mismatch for {name}"
            );
        }
    }
}

#[test]
fn serial_discovery_and_layout_editor() {
    let mut focus = Focus::default();
    focus.set_device_id([0x1234_abcd, 0x5678_ef98]);
    request(&mut focus, "hardware.wireless");
    request(&mut focus, "hardware.layout");
    assert!(request(&mut focus, "hardware.chip_id").eq_ignore_ascii_case("5678ef981234abcd"));
    let help = request(&mut focus, "help");
    assert!(help.lines().any(|name| name == "hardware.chip_id"));
    assert!(request(&mut focus, "version").starts_with('v'));
    for (name, count) in [
        ("keymap.default", 160),
        ("keymap.custom", 800),
        ("keymap.onlyCustom", 1),
        ("palette", 64),
        ("colormap.map", 1780),
        ("macros.map", 2048),
        ("superkeys.map", 774),
        ("combos.map", 289),
    ] {
        let values = fields(&request(&mut focus, name));
        assert_eq!(values.len(), count, "{name}");
    }
}

#[test]
fn back_up_and_restore_advertised_settings() {
    let mut source = Focus::default();
    source.set_device_id([7, 9]);
    source.set_bootloader_available(true);
    let help = request(&mut source, "help");
    assert!(
        !help
            .lines()
            .any(|name| matches!(name, "wireless.rf.syncPairing" | "bootloader.reboot"))
    );
    let names = backup_names(&help);
    let expected = backup_names(STOCK_HELP);
    assert_eq!(expected.len(), 43);
    assert_eq!(
        image::backup_commands().collect::<HashSet<_>>(),
        expected.iter().copied().collect()
    );
    assert_eq!(names.len(), expected.len());
    assert!(expected.iter().all(|name| names.contains(name)));
    for name in &names {
        edit(&mut source, name);
    }
    let backup = names
        .into_iter()
        .map(|name| (name, request(&mut source, name)))
        .collect();
    assert!(!source.take_bootloader_request());
    let mut target = Focus::default();
    target.set_bootloader_available(true);
    restore(&mut target, backup);
    assert!(!target.take_bootloader_request());
}

#[test]
#[ignore = "requires the local Bazecor export via DYGMA_BACKUP"]
fn private_backup_in_memory() {
    let path = std::env::var_os("DYGMA_BACKUP").expect("set DYGMA_BACKUP");
    let bytes = std::fs::read(path).expect("cannot read export");
    let document: serde_json::Value =
        serde_json::from_slice(&bytes).unwrap_or_else(|_| panic!("invalid export"));
    let mut backup = Vec::new();
    for item in document["backup"].as_array().expect("missing settings") {
        let name = item["command"].as_str().expect("missing command");
        if name != "wireless.rf.syncPairing" {
            backup.push((
                name,
                item["data"]
                    .as_str()
                    .expect("missing data")
                    .trim()
                    .to_owned(),
            ));
        }
    }
    assert_eq!(backup.len(), 35);
    restore(&mut Focus::default(), backup);
}

#[test]
fn every_radio_setter_value_matches_the_released_numeric_handlers() {
    let mut focus = Focus::default();
    let mut power = 0;
    for value in 0..=u16::MAX {
        if value as u8 <= 2 {
            power = value as u8;
        }
        assert!(request(&mut focus, &format!("wireless.rf.power {value}")).is_empty());
        assert_eq!(request(&mut focus, "wireless.rf.power"), power.to_string());
        assert!(request(&mut focus, &format!("wireless.rf.channelHop {value}")).is_empty());
        assert_eq!(
            request(&mut focus, "wireless.rf.channelHop"),
            value.to_string()
        );
    }
}
