use super::*;

static ATTACHED: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Read settings without writing, saving or entering the loader.
/// Run with `cargo test -p configurator an_attached_keyboard_loads -- --ignored`.
#[test]
#[ignore = "needs an attached keyboard"]
fn an_attached_keyboard_loads() {
    let _attached = ATTACHED.lock().unwrap();
    use std::{sync::mpsc::channel, time::Duration};

    let (changes, queue) = channel();
    let found = crate::device::native::scan()
        .expect("look for keyboards")
        .into_iter()
        .find(|f| std::env::var("ATTACHED").map_or(true, |name| f.name == name))
        .expect("an attached keyboard");
    let post: crate::device::native::Post = Box::new(move |change| {
        let _ = changes.send(change);
    });
    let (worker, name) = crate::device::native::open(&found, post).expect("open the keyboard");
    let mut s = State::new();
    s.device = Some(found);
    s.opened(Port::Native(worker), name);
    while s.loading || s.pending > 0 {
        let change = queue
            .recv_timeout(Duration::from_secs(40))
            .expect("the keyboard stopped answering");
        change(&mut s);
    }
    assert!(matches!(s.link, Link::Connected(_)), "{:?}", s.link);
    assert_eq!(s.pending, 0);
    let kb = s.ready().expect("settings");
    let layout = kb.layout.expect("a known keyboard");
    if let Some(sides) = kb.sides {
        println!(
            "Links {:?}, scanner versions {:?}, battery % {:?}, wireless idle {}s, sleep enabled {}, sleep delay {}s",
            sides.map(|side| side.link()),
            kb.scanner_versions(),
            sides.map(|side| side.level),
            kb.settings.lighting.wireless.idle_timeout_s,
            kb.settings.power.sleep_enabled,
            kb.settings.power.sleep_delay_s,
        );
    }
    if layout.features.lighting {
        println!(
            "Mode {}, brightness {:?}, palette {:?}, first LEDs {:?}",
            kb.mode,
            kb.settings.brightness(),
            &kb.tables[Table::Palette as usize][..8],
            &kb.tables[Table::Colors as usize][..8]
        );
    }
    assert_eq!(
        kb.positions(),
        usize::from(layout.rows) * usize::from(layout.columns)
    );
    assert_eq!(kb.keys.len(), kb.positions() * usize::from(kb.layers()));
    assert!(!kb.fields.is_empty() && !kb.dirty);
    let record = s.record().expect("a backup record");
    assert!(keyboard_settings::Model::decode_record(&record).is_ok());
    for &field in kb.fields.iter().flatten() {
        let (min, max) = field.range();
        assert!((min..=max).contains(&field.get(&kb.settings)), "{field:?}");
    }
    println!(
        "{} {} on {}, firmware {}, protocol {}: {} layers, {} macros, {} multi_actions, {} chords, {} scalars, store {:?}",
        kb.device.vendor,
        kb.device.model,
        kb.device.board,
        kb.device.version,
        kb.device.protocol,
        kb.layers(),
        kb.macros.len(),
        kb.multi_actions.len(),
        kb.chords.len(),
        kb.fields.len(),
        kb.save,
    );
}

#[test]
#[ignore = "needs two attached keyboards"]
fn two_attached_keyboards_load_concurrently() {
    let _attached = ATTACHED.lock().unwrap();
    use std::{sync::mpsc::channel, time::Duration};
    let (changes, queue) = channel();
    let mut s = State::new();
    for found in crate::device::native::scan().unwrap() {
        let mut session = State::new();
        let id = session.id;
        let tx = changes.clone();
        let post: crate::device::native::Post = Box::new(move |change| {
            let _ = tx.send((id, change));
        });
        let (worker, name) = crate::device::native::open(&found, post).unwrap();
        session.device = Some(found);
        session.opened(Port::Native(worker), name);
        s.manager.others.push(session);
    }
    let count = s.manager.others.len();
    assert!(count >= 2);
    while std::iter::once(&s)
        .chain(&s.manager.others)
        .any(|k| k.loading || k.pending > 0)
    {
        let (id, change) = queue.recv_timeout(Duration::from_secs(40)).unwrap();
        s.route(id, change);
    }
    assert!(s.ready().is_some());
    for session in std::iter::once(&s).chain(&s.manager.others) {
        assert!(
            session.ready().is_some(),
            "{:?}: {:?}",
            session.device.as_ref().map(|d| &d.name),
            session.link
        );
    }
    assert_eq!(s.sessions().count(), count);
    let records: Vec<_> = s.sessions().map(|k| (k.id, k.record().unwrap())).collect();
    for (id, record) in records {
        s.edit_session(id);
        assert_eq!(s.record().unwrap(), record);
        assert!(!s.ready().unwrap().dirty);
    }
}

#[test]
#[ignore = "requires DEFY_BASELINE and DEFY_OPERATION. Save operations write to the keyboard"]
fn bluetooth_record_trial() {
    let _attached = ATTACHED.lock().unwrap();
    use std::{env, fs, sync::mpsc::channel, time::Duration};
    let baseline = fs::read(env::var("DEFY_BASELINE").unwrap()).unwrap();
    let original = keyboard_settings::Model::decode_record(&baseline).unwrap();
    let mut trial = keyboard_settings::Model::decode_record(&baseline).unwrap();
    trial.set_layer_name(9, "BT test").unwrap();
    let changed = config_client::model::record(&trial).unwrap();
    let operation = env::var("DEFY_OPERATION").unwrap();
    let paths: Vec<_> = crate::device::native::scan()
        .unwrap()
        .into_iter()
        .filter(|f| {
            if operation == "usb-benchmark" {
                return f.id == Some((0x35ef, 0x0012));
            }
            f.bluetooth
        })
        .collect();
    assert_eq!(paths.len(), 1);
    let (tx, rx) = channel();
    let (worker, name) = crate::device::native::open(
        &paths[0],
        Box::new(move |change| {
            let _ = tx.send(change);
        }),
    )
    .unwrap();
    let mut s = State::new();
    s.device = Some(paths[0].clone());
    let start = std::time::Instant::now();
    s.opened(Port::Native(worker), name);
    let drain = |s: &mut State| {
        while s.loading || s.pending > 0 || s.saving {
            rx.recv_timeout(Duration::from_secs(50)).unwrap()(s);
        }
    };
    drain(&mut s);
    let kb = s.ready().expect("load failed");
    assert_eq!(kb.device.model, "defy");
    assert!(!kb.dirty);
    let before = s.record().unwrap();
    println!("save state {:?}, original {}", kb.save, before == baseline);
    let (expected, name, after) = match operation.as_str() {
        "bt-benchmark" | "usb-benchmark" => {
            println!("First load {:?}", start.elapsed());
            assert!(before == baseline);
            let reload = std::time::Instant::now();
            s.reload();
            drain(&mut s);
            println!("Cached load {:?}", reload.elapsed());
            assert!(s.record().unwrap() == baseline);
            return;
        }
        "read" => {
            assert!(before == baseline || before == changed);
            println!("Original record matches: {}", before == baseline);
            return;
        }
        "rename-and-save" => (&baseline, "BT test", &changed),
        "restore-and-save" => (&changed, original.layer_name(9).unwrap(), &baseline),
        _ => panic!(),
    };
    assert!(&before == expected);
    s.begin_rename(9);
    s.ui.layer_name = rune::TextEdit::new(name);
    s.rename_layer();
    drain(&mut s);
    assert!(&s.record().unwrap() == after && s.ready().unwrap().dirty);
    s.save();
    drain(&mut s);
    println!("result {:?}", s.notice);
    assert!(&s.record().unwrap() == after && !s.ready().unwrap().dirty);
}
