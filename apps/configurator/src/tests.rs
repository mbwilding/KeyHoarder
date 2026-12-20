//! The whole app against the simulated keyboard: clicks go through the views, edits through the
//! protocol, and results are read back from the simulated settings.

use crate::app::{Link, Page, State, Tone};
use crate::device::Port;
use crate::model::{combos, keycode as kc, macros, multi_actions};
use config_protocol::{self as protocol, MAX_MESSAGE, Request, Response, Table};
use rune::{Env, Runtime};

fn sized(state: State, size: (f32, f32)) -> Runtime<State> {
    let env = Env {
        system_dark: true,
        scale: 1.0,
    };
    let mut rt = Runtime::new(state, crate::ui::view, size, env);
    rt.poll = Some(crate::poll);
    settle(&mut rt);
    rt
}

fn runtime(state: State) -> Runtime<State> {
    sized(state, (1360.0, 900.0))
}

fn connected() -> State {
    let mut s = State::new();
    s.connect_demo();
    s
}

/// Runs past every transition, so positions are final.
fn settle(rt: &mut Runtime<State>) {
    rt.frame(1.0);
    rt.frame(1.0);
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// Changes the state as a handler would, so the view is rebuilt.
fn change(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update(|s, _| f(s));
    settle(rt);
}

/// Reads a table straight from the simulated keyboard.
fn device_table(s: &mut State, table: Table, len: usize) -> Vec<u8> {
    let Port::Sim(sim) = &mut s.port else {
        panic!("not simulated")
    };
    let mut out = Vec::new();
    while out.len() < len {
        let chunk = (len - out.len()).min(protocol::MAX_CHUNK);
        let mut buffer = [0u8; MAX_MESSAGE];
        let request = Request::ReadTable {
            table,
            offset: out.len() as u16,
            len: chunk as u16,
        };
        let message = protocol::encode(&request, &mut buffer).unwrap().to_vec();
        let reply = sim.exchange(&message).unwrap();
        let Some(Response::Table(data)) = protocol::decode::<Response<'_>>(&reply) else {
            panic!("no table")
        };
        out.extend_from_slice(data);
    }
    out
}

fn device_words(s: &mut State, table: Table, len: usize) -> Vec<u16> {
    crate::model::words(&device_table(s, table, len * 2))
}

#[test]
fn connecting_reads_every_setting() {
    let s = connected();
    assert!(matches!(s.link, Link::Connected(_)));
    assert_eq!((s.page, s.pending, s.loading), (Page::Layout, 0, false));
    let kb = s.ready().unwrap();
    assert_eq!(kb.keys.len(), 800);
    assert_eq!((kb.key(0, 0), kb.key(1, 1)), (41, 0x3a));
    assert_eq!(kb.layout.unwrap().name, "Dygma Defy");
    assert_eq!(kb.scalars.len(), keyboard_settings::Model::scalar_count());
    assert_eq!(kb.scalar("taphold.hold").unwrap().1.value, 236);
    assert_eq!(kb.layer_names[..2], ["Base", "Numpad"]);
    assert_eq!(kb.layer_title(2), "Layer 3");
    assert_eq!(kb.keyscan, 15);
    assert_eq!(kb.active_layer, Some(0));
    assert!(kb.sides.is_some() && !kb.dirty);
    assert!(kb.macros.is_empty() && kb.multi_actions.is_empty() && kb.combos.is_empty());
}

#[test]
fn editor_pages_need_a_keyboard() {
    let mut rt = runtime(State::new());
    assert_eq!(rt.state.page, Page::Devices);
    click(&mut rt, "nav/Layout");
    assert_eq!(rt.state.page, Page::Devices);
    click(&mut rt, "nav/Firmware");
    assert_eq!(rt.state.page, Page::Firmware);
    click(&mut rt, "nav/Devices");
    click(&mut rt, "connect-demo");
    assert_eq!(rt.state.page, Page::Layout);
    assert!(rt.find("nav/Macros").is_none());
    click(&mut rt, "key/17");
    click(&mut rt, "picker-tab/Macros");
    click(&mut rt, "macro-new-here");
    assert!(rt.state.ui.macro_open && rt.find("macro-panel").is_some());
    assert!(rt.find("key/17").is_some(), "the keyboard stays in view");
    assert_eq!(rt.state.ready().unwrap().key(0, 17), kc::MACRO);
    click(&mut rt, "macro-back");
    assert!(!rt.state.ui.macro_open && rt.find("macro-panel").is_none());
    click(&mut rt, "macro-edit");
    assert_eq!((rt.state.ui.macro_open, rt.state.ui.macro_index), (true, 0));
    click(&mut rt, "nav/Firmware");
    assert!(!rt.state.ui.macro_open);
}

#[test]
fn clicking_a_key_and_a_choice_remaps_it_live_and_save_persists() {
    let mut rt = runtime(connected());
    assert!(rt.find("key/17").is_some() && rt.find("key/7").is_none());
    click(&mut rt, "key/17");
    assert_eq!(rt.state.ui.selected, Some(17));
    click(&mut rt, "pick/4");
    assert_eq!(rt.state.ready().unwrap().key(0, 17), 4);
    assert_eq!(device_words(&mut rt.state, Table::Keys, 18)[17], 4);
    assert!(rt.state.ready().unwrap().dirty);

    click(&mut rt, "mod/Shift");
    assert_eq!(
        device_words(&mut rt.state, Table::Keys, 18)[17],
        4 + kc::SHIFT
    );
    click(&mut rt, "pick/transparent");
    assert_eq!(
        device_words(&mut rt.state, Table::Keys, 18)[17],
        kc::TRANSPARENT
    );

    click(&mut rt, "save");
    assert!(!rt.state.ready().unwrap().dirty);
    assert_eq!(rt.state.notice.as_ref().unwrap().0, Tone::Good);
    let Port::Sim(sim) = &rt.state.port else {
        panic!()
    };
    assert_eq!(sim.saves, 1);
}

#[test]
fn a_hold_action_makes_a_tap_hold_key() {
    let mut rt = runtime(connected());
    assert!(rt.find("action/1").is_some());
    click(&mut rt, "key/17");
    click(&mut rt, "picker-tab/Layers");
    assert!(rt.find("taphold/mod/1").is_none());
    click(&mut rt, &format!("pick/code/{}", kc::LAYER_SHIFT + 1));
    assert_eq!(rt.state.ready().unwrap().key(0, 17), kc::LAYER_SHIFT + 1);

    change(&mut rt, |s| s.pick(44));
    click(&mut rt, "action/1");
    click(&mut rt, "picker-tab/Keys");
    click(&mut rt, "pick/225");
    assert_eq!(
        rt.state.ready().unwrap().key(0, 17),
        kc::tap_hold_modifier(1, 44)
    );
    assert_eq!(rt.state.picked(), Some(225));
    click(&mut rt, "picker-tab/Layers");
    click(&mut rt, &format!("pick/code/{}", kc::LAYER_SHIFT + 2));
    assert_eq!(
        rt.state.ready().unwrap().key(0, 17),
        kc::tap_hold_layer(2, 44)
    );
    assert!(rt.state.ready().unwrap().multi_actions.is_empty());
    click(&mut rt, "picker-tab/Keys");
    click(&mut rt, "pick/none");
    assert_eq!(rt.state.ready().unwrap().key(0, 17), 44);
    assert_eq!(device_words(&mut rt.state, Table::Keys, 18)[17], 44);
}

#[test]
fn more_actions_take_a_multi_action_entry_and_free_it_again() {
    let mut rt = runtime(connected());
    click(&mut rt, "key/17");
    click(&mut rt, "pick/4");
    // A hold that is an ordinary key does not fit the packed tap-hold form.
    click(&mut rt, "action/1");
    click(&mut rt, "pick/5");
    let none = multi_actions::NONE;
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.key(0, 17), kc::MULTI_ACTION);
    assert_eq!(kb.multi_actions, vec![[4, 5, none, none, none]]);
    assert_eq!(kb.legend(kc::MULTI_ACTION).label, "A");

    click(&mut rt, "key/18");
    click(&mut rt, "pick/6");
    click(&mut rt, "action/3");
    click(&mut rt, "pick/7");
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.key(0, 18), kc::MULTI_ACTION + 1);
    assert_eq!(kb.multi_actions[1], [6, none, none, 7, none]);
    let words = device_words(&mut rt.state, Table::MultiActions, 12);
    assert_eq!(
        words,
        [4, 5, none, none, none, 0, 6, none, none, 7, none, 0]
    );

    // Clearing the first key's hold frees its entry and renumbers the second key.
    click(&mut rt, "key/17");
    click(&mut rt, "action/1");
    click(&mut rt, "pick/none");
    let kb = rt.state.ready().unwrap();
    assert_eq!((kb.key(0, 17), kb.key(0, 18)), (4, kc::MULTI_ACTION));
    assert_eq!(kb.multi_actions, vec![[6, none, none, 7, none]]);
    assert_eq!(
        device_words(&mut rt.state, Table::Keys, 19)[17..],
        [4, kc::MULTI_ACTION]
    );

    // An entry used by two keys changes for both and is kept when one would not need it.
    change(&mut rt, |s| s.set_key(0, 19, kc::MULTI_ACTION));
    click(&mut rt, "key/19");
    assert!(rt.find("actions-shared").is_some());
    click(&mut rt, "action/3");
    click(&mut rt, "pick/none");
    let kb = rt.state.ready().unwrap();
    assert_eq!(
        (kb.key(0, 18), kb.key(0, 19)),
        (kc::MULTI_ACTION, kc::MULTI_ACTION)
    );
    assert_eq!(kb.multi_actions, vec![[6, none, none, none, none]]);

    click(&mut rt, "action/1");
    change(&mut rt, |s| s.pick(kc::MULTI_ACTION));
    assert_eq!(rt.state.notice.as_ref().unwrap().0, Tone::Bad);
}

#[test]
fn the_keyboard_view_shows_held_keys_and_follows_layers() {
    let mut rt = runtime(connected());
    assert!(rt.find("nav/Live").is_none() && rt.find("live-layer").is_some());
    change(&mut rt, |s| s.set_key(0, 16, kc::LAYER_SHIFT + 1));

    // Keys take the color their layer's color map gives their LED.
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.led_color(0, 0), Some([255; 3]));
    assert_eq!(kb.led_color(1, 18), Some([0, 208, 255]));
    assert_eq!((kb.led_color(1, 17), kb.led_color(0, 7)), (None, None));

    // The view watches held keys from the start, and editing another key leaves them alone.
    change(&mut rt, |s| s.simulate_key(17));
    change(&mut rt, |s| s.simulate_key(0));
    let kb = rt.state.ready().unwrap();
    assert!(kb.is_held(17) && kb.is_held(0) && !kb.is_held(1));
    let before = kb.keys.clone();
    click(&mut rt, "key/20");
    click(&mut rt, "pick/4");
    let kb = rt.state.ready().unwrap();
    assert!(kb.is_held(17) && kb.is_held(0));
    let changed: Vec<usize> = (0..before.len())
        .filter(|&i| before[i] != kb.keys[i])
        .collect();
    assert_eq!(changed, [20]);
    change(&mut rt, |s| s.simulate_key(17));
    change(&mut rt, |s| s.simulate_key(0));
    assert_eq!(rt.state.ready().unwrap().held, [0; 16]);

    // A held layer key changes the keyboard's layer; the view follows only when asked.
    change(&mut rt, |s| s.simulate_key(16));
    assert_eq!(rt.state.ready().unwrap().active_layer, Some(1));
    assert_eq!(rt.state.ui.layer, 0);
    change(&mut rt, |s| s.simulate_key(16));
    click(&mut rt, "follow");
    change(&mut rt, |s| s.simulate_key(16));
    assert_eq!((rt.state.ui.layer, rt.state.ui.selected), (1, None));
    change(&mut rt, |s| s.simulate_key(16));
    assert_eq!(rt.state.ui.layer, 0);

    // Leaving the view stops the reports.
    change(&mut rt, |s| s.simulate_key(3));
    click(&mut rt, "nav/Firmware");
    assert_eq!(rt.state.ready().unwrap().held, [0; 16]);
    change(&mut rt, |s| s.simulate_key(5));
    assert_eq!(rt.state.ready().unwrap().held, [0; 16]);
}

#[test]
fn layers_switch_rename_copy_and_clear() {
    let mut rt = runtime(connected());
    click(&mut rt, "layer-select");
    click(&mut rt, "layer/2");
    assert_eq!(rt.state.ui.layer, 2);
    click(&mut rt, "layer-copy");
    click(&mut rt, "copy-from/0");
    assert!(rt.state.ui.dialog.is_none());
    let words = device_words(&mut rt.state, Table::Keys, 800);
    assert_eq!(words[160..240], words[..80]);

    click(&mut rt, "layer-clear");
    click(&mut rt, "clear/transparent");
    let words = device_words(&mut rt.state, Table::Keys, 800);
    assert!(words[160..240].iter().all(|&k| k == kc::TRANSPARENT));
    assert_eq!(words[159], 0x51);

    // Layer 3 has no factory layer in the manifest; layer 2 does.
    click(&mut rt, "layer-clear");
    assert!(rt.find("clear/factory").is_none());
    click(&mut rt, "dialog-cancel");
    click(&mut rt, "layer-select");
    click(&mut rt, "layer/1");
    click(&mut rt, "layer-clear");
    click(&mut rt, "clear/none");
    assert!(
        device_words(&mut rt.state, Table::Keys, 800)[80..160]
            .iter()
            .all(|&k| k == 0)
    );
    click(&mut rt, "layer-clear");
    click(&mut rt, "clear/factory");
    let words = device_words(&mut rt.state, Table::Keys, 800);
    assert_eq!(words[80..160], *keyboards::DYGMA_DEFY.layers[1].keys);
    click(&mut rt, "layer-select");
    click(&mut rt, "layer/2");

    click(&mut rt, "layer-rename");
    change(&mut rt, |s| {
        s.ui.layer_name = rune::TextEdit::new("Symbols")
    });
    click(&mut rt, "layer-name-apply");
    assert_eq!(rt.state.ready().unwrap().layer_title(2), "Symbols");
    change(&mut rt, |s| {
        s.open_dialog(crate::app::Dialog::RenameLayer);
        s.ui.layer_name = rune::TextEdit::new("A name that is too long");
        s.rename_layer();
    });
    assert_eq!(rt.state.notice.as_ref().unwrap().0, Tone::Bad);
    assert_eq!(rt.state.ready().unwrap().layer_title(2), "Symbols");

    click(&mut rt, "dialog-cancel");
    click(&mut rt, "layer-show");
    assert_eq!(rt.state.ready().unwrap().active_layer, Some(2));
}

#[test]
fn macros_are_written_assigned_and_renumbered_on_delete() {
    let mut rt = runtime(connected());
    change(&mut rt, |s| s.open_macros());
    click(&mut rt, "macro-new");
    change(&mut rt, |s| s.ui.macro_text = rune::TextEdit::new("Hi"));
    click(&mut rt, "macro-text-add");
    click(&mut rt, "macro-action/Delay");
    click(&mut rt, "macro-delay-add");
    click(&mut rt, "macro-action/Keys");
    click(&mut rt, "pick/40");
    click(&mut rt, "macro-new");
    click(&mut rt, "pick/5");
    let expected = vec![
        vec![
            macros::Step::Down(225),
            macros::Step::Tap(11),
            macros::Step::Up(225),
            macros::Step::Tap(12),
            macros::Step::Delay(100),
            macros::Step::Tap(40),
        ],
        vec![macros::Step::Tap(5)],
    ];
    assert_eq!(rt.state.ready().unwrap().macros, expected);
    assert_eq!(
        macros::parse(&device_table(&mut rt.state, Table::Macros, 2048)),
        expected
    );

    // Step editing on the first macro.
    click(&mut rt, "macro-select");
    click(&mut rt, "macro/0");
    click(&mut rt, "step-cycle/3");
    click(&mut rt, "step/3");
    click(&mut rt, "step-left");
    click(&mut rt, "step-delete/2");
    let first = &rt.state.ready().unwrap().macros[0];
    assert_eq!(first.len(), 5);
    assert_eq!(first[2], macros::Step::Up(225));

    // Keys that run the macros follow a deletion.
    rt.state.set_key(0, 17, kc::MACRO);
    rt.state.set_key(0, 18, kc::MACRO + 1);
    rt.state.ui.macro_index = 0;
    rt.state.delete_macro();
    let kb = rt.state.ready().unwrap();
    assert_eq!((kb.key(0, 17), kb.key(0, 18)), (0, kc::MACRO));
    assert_eq!(kb.macros, vec![vec![macros::Step::Tap(5)]]);
    let words = device_words(&mut rt.state, Table::Keys, 19);
    assert_eq!((words[17], words[18]), (0, kc::MACRO));
}

#[test]
fn the_macro_memory_limit_is_enforced() {
    let mut s = connected();
    s.open_macros();
    s.add_macro();
    s.ui.macro_text = rune::TextEdit::new("a".repeat(1020));
    s.add_text();
    assert_eq!(s.ready().unwrap().macros[0].len(), 1020);
    s.ui.macro_text = rune::TextEdit::new("bbbb");
    s.add_text();
    assert_eq!(s.ready().unwrap().macros[0].len(), 1020);
    assert_eq!(s.notice.as_ref().unwrap().0, Tone::Bad);
}

#[test]
fn multi_actions_and_combos_survive_a_reload() {
    let mut rt = runtime(connected());
    click(&mut rt, "key/17");
    click(&mut rt, "pick/4");
    click(&mut rt, "action/1");
    click(&mut rt, "pick/224");
    click(&mut rt, "action/3");
    click(&mut rt, "pick/5");
    let key = [4, 224, multi_actions::NONE, 5, multi_actions::NONE];
    assert_eq!(rt.state.ready().unwrap().multi_actions, vec![key]);
    assert_eq!(rt.state.ready().unwrap().key(0, 17), kc::MULTI_ACTION);

    assert!(rt.find("nav/Combos").is_none());
    click(&mut rt, "picker-tab/Combos");
    assert!(rt.find("action/0").is_none());
    click(&mut rt, "combo-new");
    click(&mut rt, "key/17");
    click(&mut rt, "key/18");
    click(&mut rt, "key/19");
    click(&mut rt, "key/19");
    assert!(rt.find("combo-warning").is_some());
    click(&mut rt, "combo-result");
    assert!(rt.find("combo-picking").is_some());
    click(&mut rt, "pick/41");
    assert!(rt.find("combo-warning").is_none() && rt.find("combos").is_some());
    assert_eq!(rt.state.ready().unwrap().key(0, 17), kc::MULTI_ACTION);
    click(&mut rt, "combo-layer/1");
    let combo = combos::Combo {
        keys: vec![17, 18],
        layer: 1,
        enabled: true,
        flags: 0,
        action: 41,
    };

    rt.state.reload();
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.multi_actions, vec![key]);
    assert_eq!(kb.combos, vec![combo]);
    assert!(matches!(rt.state.link, Link::Connected(_)));
    assert_eq!(rt.state.page, Page::Layout);
}

#[test]
fn settings_write_scalars_layout_and_mode() {
    let mut rt = sized(connected(), (1360.0, 2600.0));
    click(&mut rt, "nav/Preferences");
    click(&mut rt, "default-layer/3");
    click(&mut rt, "setting/autoshift.enabled");
    let (index, _) = rt.state.ready().unwrap().scalar("taphold.hold").unwrap();
    rt.state.set_scalar(index, 300);
    rt.state.set_scalar(index, 300);
    click(&mut rt, "prefs-tab/Lighting");
    click(&mut rt, "led-mode/2");
    click(&mut rt, "prefs-tab/Wireless");
    click(&mut rt, "setting/wireless.rf.power/2");
    click(&mut rt, "prefs-tab/Advanced");
    assert!(rt.find("keyscan").is_some());

    rt.state.reload();
    let kb = rt.state.ready().unwrap();
    assert_eq!((kb.default_layer, kb.mode), (3, 2));
    assert_eq!(kb.scalar("autoshift.enabled").unwrap().1.value, 1);
    assert_eq!(kb.scalar("taphold.hold").unwrap().1.value, 300);
    assert_eq!(kb.scalar("wireless.rf.power").unwrap().1.value, 2);
}

#[test]
fn a_backup_restores_every_setting() {
    let mut s = connected();
    s.set_key(0, 17, 4);
    s.add_macro();
    s.ui.macro_text = rune::TextEdit::new("ok");
    s.add_text();
    s.ui.selected = Some(18);
    s.ui.slot = 3;
    s.pick(5);
    s.ui.selected = None;
    s.ui.layer = 3;
    s.ui.layer_name = rune::TextEdit::new("Games");
    s.rename_layer();
    s.set_mode(3);
    s.set_default_layer(2);
    s.set_keyscan(20);
    let (index, _) = s.ready().unwrap().scalar("taphold.hold").unwrap();
    s.set_scalar(index, 321);
    let record = s.record().unwrap();
    assert!(record.len() < keyboard_settings::MAX_RECORD);
    assert!(keyboard_settings::Model::decode_record(&record).is_ok());

    let mut other = connected();
    other.restore(b"not a backup");
    assert_eq!(other.notice.as_ref().unwrap().0, Tone::Bad);
    assert!(!other.ready().unwrap().dirty);

    other.restore(&record);
    assert_eq!(other.notice.as_ref().unwrap().0, Tone::Good);
    assert_eq!(other.pending, 0);
    let (a, b) = (s.ready().unwrap(), other.ready().unwrap());
    assert_eq!(a.tables, b.tables);
    assert_eq!((&a.macros, &a.multi_actions), (&b.macros, &b.multi_actions));
    assert_eq!(a.layer_names, b.layer_names);
    assert_eq!(
        (a.mode, a.default_layer, a.keyscan),
        (b.mode, b.default_layer, b.keyscan)
    );
    assert_eq!(b.scalar("taphold.hold").unwrap().1.value, 321);
    assert_eq!(b.key(0, 17), 4);
    assert_eq!(other.record().unwrap(), record);
    assert!(b.dirty);
}

#[test]
fn a_rejected_change_is_reported() {
    let mut s = connected();
    s.set_mode(99);
    let (tone, line) = s.notice.clone().unwrap();
    assert_eq!(tone, Tone::Bad);
    assert!(line.contains("OutOfRange"), "{line}");
    assert!(s.ready().is_some());
}

#[test]
fn disconnecting_returns_to_the_keyboard_manager() {
    let mut rt = runtime(connected());
    click(&mut rt, "nav/Devices");
    click(&mut rt, "disconnect");
    assert_eq!(rt.state.link, Link::Idle);
    assert!(rt.state.kb.is_none() && !rt.state.port.is_open());
    rt.state.set_key(0, 0, 4);
    rt.state.save();
    assert!(!rt.state.saving);
}

#[test]
fn every_page_renders_at_small_and_large_sizes() {
    for size in [(1024.0, 700.0), (1920.0, 1200.0)] {
        for page in Page::ALL {
            let mut s = connected();
            s.add_macro();
            s.add_combo();
            s.go(page);
            let rt = sized(s, size);
            assert!(rt.find(&format!("nav/{page:?}")).is_some());
        }
        let mut s = connected();
        s.add_macro();
        s.open_macros();
        let rt = sized(s, size);
        assert!(rt.find("macro-back").is_some() && rt.find("timeline").is_some());
    }
}

/// Reads every setting from an attached keyboard through the desktop transport. It sends no
/// write, save or loader request. Run with `cargo test -- --ignored attached`.
#[test]
#[ignore = "needs an attached keyboard"]
#[cfg(target_os = "linux")]
fn an_attached_keyboard_loads() {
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
    let (worker, name) = crate::device::native::open(&found.path, post).expect("open the keyboard");
    let mut s = State::new();
    s.opened(Port::Native(worker), name);
    while s.loading || s.pending > 0 {
        let change = queue
            .recv_timeout(Duration::from_secs(5))
            .expect("the keyboard stopped answering");
        change(&mut s);
    }
    assert!(matches!(s.link, Link::Connected(_)), "{:?}", s.link);
    assert_eq!(s.pending, 0);
    let kb = s.ready().expect("settings");
    let layout = kb.layout.expect("a known keyboard");
    assert_eq!(
        kb.positions(),
        usize::from(layout.rows) * usize::from(layout.columns)
    );
    assert_eq!(kb.keys.len(), kb.positions() * usize::from(kb.layers()));
    assert!(!kb.scalars.is_empty() && !kb.dirty);
    let record = s.record().expect("a backup record");
    assert!(keyboard_settings::Model::decode_record(&record).is_ok());
    for scalar in &kb.scalars {
        assert!(
            (scalar.min..=scalar.max).contains(&scalar.value),
            "{}",
            scalar.name
        );
    }
    println!(
        "{} {} on {}, firmware {}, protocol {}: {} layers, {} macros, {} multi_actions, {} combos, {} scalars, store {:?}",
        kb.device.vendor,
        kb.device.model,
        kb.device.board,
        kb.device.version,
        kb.device.protocol,
        kb.layers(),
        kb.macros.len(),
        kb.multi_actions.len(),
        kb.combos.len(),
        kb.scalars.len(),
        kb.save,
    );
}

#[test]
fn discard_changes_writes_the_loaded_settings_back() {
    let mut rt = runtime(connected());
    let before = rt.state.record().unwrap();
    assert!(rt.find("discard").is_some());
    click(&mut rt, "key/17");
    click(&mut rt, "pick/4");
    change(&mut rt, |s| {
        let scalar = &s.ready().unwrap().scalars[0];
        let other = if scalar.value == scalar.min {
            scalar.max
        } else {
            scalar.min
        };
        s.set_scalar(0, other);
        s.ui.layer_name = rune::TextEdit::new("Scratch");
        s.rename_layer();
    });
    assert_ne!(rt.state.record().unwrap(), before);
    assert!(rt.state.ready().unwrap().dirty);
    click(&mut rt, "discard");
    settle(&mut rt);
    let kb = rt.state.ready().unwrap();
    assert!(!kb.dirty);
    assert_ne!(kb.key(0, 17), 4);
    assert_eq!(rt.state.record().unwrap(), before);
    assert_eq!(
        device_words(&mut rt.state, Table::Keys, 18)[17],
        rt.state.ready().unwrap().key(0, 17)
    );
}

#[test]
fn recording_adds_typed_keys_to_the_macro() {
    let mut s = connected();
    s.open_macros();
    s.add_macro();
    let key = |key, ctrl| rune::KeyEvent {
        key,
        mods: rune::Mods {
            ctrl,
            ..Default::default()
        },
    };
    assert!(!s.record_key(&key(rune::Key::Text("a".into()), false)));
    s.toggle_recording();
    assert!(s.record_key(&key(rune::Key::Text("a".into()), false)));
    assert!(s.record_key(&key(rune::Key::Text("c".into()), true)));
    assert!(s.record_key(&key(rune::Key::Enter, false)));
    assert!(s.record_key(&key(rune::Key::Escape, false)));
    assert!(!s.ui.macro_recording);
    assert_eq!(
        s.ready().unwrap().macros[0],
        vec![
            macros::Step::Tap(4),
            macros::Step::Down(224),
            macros::Step::Tap(6),
            macros::Step::Up(224),
            macros::Step::Tap(40),
        ]
    );
}

#[test]
fn f13_menu_picks_a_key_and_closes() {
    let mut rt = runtime(connected());
    click(&mut rt, "key/17");
    assert!(rt.find("pick/104").is_none());
    click(&mut rt, "pick/more");
    click(&mut rt, "pick/110");
    assert!(!rt.state.ui.fn_menu && rt.find("pick/110").is_none());
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.key(rt.state.ui.layer, 17), 110);
}

#[test]
fn only_known_modifier_symbols_replace_words() {
    use crate::platform::{Modifier, Os};
    assert_eq!(
        Modifier::from_label("L CTRL"),
        Some(("L", Modifier::Control))
    );
    assert_eq!(
        Modifier::from_label("Right Shift"),
        Some(("R", Modifier::Shift))
    );
    assert_eq!(Modifier::from_label("AltGr"), Some(("R", Modifier::Alt)));
    assert_eq!(Modifier::from_label("OS"), Some(("", Modifier::Os)));
    assert_eq!(Modifier::from_label("L SPACE"), None);
    assert_eq!(Modifier::from_label("Layer 1"), None);
    assert!(Os::Mac.icon(Modifier::Alt).is_some() && Os::Linux.icon(Modifier::Alt).is_none());
    assert!(Os::Mac.icon(Modifier::Control).is_none() && Os::Mac.icon(Modifier::Shift).is_none());
    assert_eq!(
        Os::Windows.icon(Modifier::Os).map(|g| g.path),
        Some(Os::Windows.super_icon().path)
    );
}

#[test]
fn user_agents_name_their_system() {
    use crate::platform::Os;
    for (agent, os) in [
        ("Mozilla/5.0 (Windows NT 10.0; Win64; x64)", Os::Windows),
        ("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", Os::Mac),
        ("Mozilla/5.0 (X11; Linux x86_64)", Os::Linux),
    ] {
        assert_eq!(Os::from_user_agent(agent), os);
    }
}

#[test]
fn dragging_a_key_onto_another_swaps_mapping_and_color() {
    let mut rt = runtime(connected());
    change(&mut rt, |s| s.show_layer(1));
    let kb = rt.state.ready().unwrap();
    let (a, b) = (kb.key(1, 18), kb.key(1, 2));
    let (ca, cb) = (kb.led_entry(1, 9), kb.led_entry(1, 2));
    assert!(a != b && ca != cb);
    let (x0, y0) = rt.find("key/18").unwrap();
    let (x1, y1) = rt.find("key/2").unwrap();
    rt.pointer_down(x0, y0);
    for step in 1..=10 {
        let t = step as f32 / 10.0;
        rt.pointer_move(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
    }
    rt.pointer_up(x1, y1);
    settle(&mut rt);
    let kb = rt.state.ready().unwrap();
    assert_eq!((kb.key(1, 18), kb.key(1, 2)), (b, a));
    assert_eq!((kb.led_entry(1, 9), kb.led_entry(1, 2)), (cb, ca));
    assert_eq!(rt.state.ui.selected, None);
    let keys = device_words(&mut rt.state, Table::Keys, 80 + 19);
    assert_eq!((keys[80 + 18], keys[80 + 2]), (b, a));
}

#[test]
fn color_mode_paints_keys_strips_and_edits_the_palette() {
    let mut rt = runtime(connected());
    assert!(rt.find("colors").is_none());
    click(&mut rt, "picker-tab/Colors");
    assert!(rt.find("colors").is_some() && rt.find("pick/4").is_none());
    click(&mut rt, "color/6");
    assert_eq!(rt.state.ui.color_hex.text, "#00d0ff");
    click(&mut rt, "key/0");
    let kb = rt.state.ready().unwrap();
    assert_eq!((kb.led_entry(0, 0), kb.led_entry(0, 1)), (Some(6), Some(0)));
    assert!(kb.dirty && rt.state.ui.selected.is_none());
    assert_eq!(device_table(&mut rt.state, Table::Colors, 2), [6, 0]);

    click(&mut rt, "paint/strip/0");
    let colors = device_table(&mut rt.state, Table::Colors, 178);
    assert!(colors[70..123].iter().all(|&c| c == 6) && colors[123] == 7);
    click(&mut rt, "color/1");
    click(&mut rt, "paint/keys");
    let colors = device_table(&mut rt.state, Table::Colors, 356);
    assert!(colors[..70].iter().all(|&c| c == 1) && colors[70] == 6);
    assert_eq!(colors[178], 0, "other layers keep their colors");

    click(&mut rt, "glow/123");
    let colors = device_table(&mut rt.state, Table::Colors, 178);
    assert_eq!(colors[123..125], [1, 7], "one underglow LED painted");

    assert!(rt.find("color-white").is_some());
    rt.state.ui.hsv = rune_kit::Hsv::from_hex("#102030").unwrap();
    rt.state.set_white(0x40);
    assert_eq!(
        device_table(&mut rt.state, Table::Palette, 8)[4..],
        [0x10, 0x20, 0x30, 0x40]
    );
    assert_eq!(
        rt.state.ready().unwrap().led_color(0, 0),
        Some([0x50, 0x60, 0x70])
    );

    click(&mut rt, "picker-tab/Keys");
    assert!(rt.find("colors").is_none() && rt.find("pick/more").is_some());
}

fn firmware_image(len: usize) -> Vec<u8> {
    let mut data = vec![0x5a; len];
    data[..4].copy_from_slice(&0x2002_0000u32.to_le_bytes());
    data[4..8].copy_from_slice(&0x0002_e101u32.to_le_bytes());
    data
}

#[test]
fn firmware_update_installs_on_the_simulated_keyboard_and_checks_settings() {
    let mut rt = runtime(connected());
    click(&mut rt, "nav/Firmware");
    assert!(rt.find("flash-instructions").is_some());
    assert!(!rt.state.can_flash());
    change(&mut rt, |s| {
        s.take_firmware("bad.bin".into(), Ok(vec![0; 64]))
    });
    assert!(rt.state.firmware.is_none());
    change(&mut rt, |s| {
        s.take_firmware("defy.bin".into(), Ok(firmware_image(9000)))
    });
    assert!(rt.find("firmware-file").is_some() && rt.state.can_flash());

    click(&mut rt, "firmware-install");
    assert_eq!(rt.state.flash, crate::app::Flash::Confirm);
    click(&mut rt, "firmware-cancel");
    assert_eq!(rt.state.flash, crate::app::Flash::Idle);
    click(&mut rt, "firmware-install");
    click(&mut rt, "firmware-confirm");
    assert_eq!(rt.state.flash, crate::app::Flash::Done);
    assert_eq!(rt.state.page, Page::Firmware);
    assert!(rt.state.ready().is_some() && rt.find("flash-done").is_some());
}

#[test]
fn the_simulated_loader_reports_progress_through_every_stage() {
    use neuron_loader::{Image, Stage};
    let image = Image::from_bin(&firmware_image(9000)).unwrap();
    let mut seen = Vec::new();
    crate::device::loader::simulate(&image, |stage, done, total| {
        assert!(done <= total && total == 9000);
        if seen.last() != Some(&stage) {
            seen.push(stage);
        }
    })
    .unwrap();
    assert_eq!(
        seen,
        [
            Stage::Loader,
            Stage::Radio,
            Stage::Erase,
            Stage::Write,
            Stage::Verify,
            Stage::Start
        ]
    );
}

#[test]
fn voyager_shows_its_flash_instructions_without_the_defy_installer() {
    let mut s = State::new();
    s.connect_virtual(&keyboards::ZSA_VOYAGER);
    let mut rt = runtime(s);
    click(&mut rt, "nav/Firmware");
    assert!(rt.find("flash-instructions").is_some());
    assert!(rt.find("firmware-choose").is_none());
    assert!(rt.find("firmware-install").is_none());
    assert!(!rt.state.supports_flash());
}

#[test]
fn a_virtual_voyager_loads_its_factory_layers() {
    let mut s = State::new();
    s.connect_virtual(&keyboards::ZSA_VOYAGER);
    let mut rt = runtime(s);
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.layout.unwrap().name, "ZSA Voyager");
    assert_eq!(kb.positions(), 60);
    assert_eq!(kb.keys[..60], *keyboards::ZSA_VOYAGER.layers[0].keys);
    assert_eq!(kb.keys[60..120], *keyboards::ZSA_VOYAGER.layers[1].keys);
    assert_eq!(kb.keys[52], 51218 + 0x100 + 0x28);
    rt.state.go(Page::Layout);
    settle(&mut rt);
}

#[test]
fn a_virtual_voyager_takes_a_backup_back_and_discards_changes() {
    let mut s = State::new();
    s.connect_virtual(&keyboards::ZSA_VOYAGER);
    let kb = s.ready().unwrap();
    assert_eq!((kb.device.tables[0], kb.device.tables[5]), (1200, 520));
    let before = (kb.keys.clone(), kb.tables.clone());
    let record = s.record().unwrap();
    let same = |s: &State| {
        let kb = s.ready().unwrap();
        kb.keys == before.0 && kb.tables == before.1
    };
    for restore in [false, true] {
        for (key, code) in [(0, 5), (599, 6)] {
            s.kb.as_mut().unwrap().keys[key] = code;
            s.write_keys(key, key + 1);
        }
        assert!(!same(&s));
        if restore {
            s.restore(&record);
        } else {
            s.discard();
        }
        assert!(same(&s), "restore {restore}");
        assert_eq!(s.pending, 0);
    }
}

#[test]
fn several_keyboards_are_offered_by_name() {
    use crate::device::native::Found;
    let mut rt = runtime(State::new());
    let found = |name: &str, path: &str| Found {
        path: path.into(),
        name: name.into(),
        id: None,
    };
    let both = vec![
        found("Dygma Defy", "/dev/hidraw9"),
        found("ZSA Voyager", "/dev/hidraw11"),
    ];
    change(&mut rt, |s| {
        s.page = Page::Devices;
        s.scanned(both);
    });
    assert!(!rt.state.port.is_open());
    assert!(rt.find("connect-found/0").is_some() && rt.find("connect-found/1").is_some());
    change(&mut rt, |s| s.scanned(Vec::new()));
    assert!(matches!(rt.state.link, Link::Failed(_)));
    assert!(rt.find("connect-found/0").is_none());
}

#[test]
fn a_notice_counts_down_unless_the_pointer_is_on_it() {
    let mut s = State::new();
    s.notify(Tone::Good, "Saved");
    assert_eq!(s.notice_tick(10.0), (true, Some(14.0)));
    assert_eq!(s.notice_tick(11.0), (false, Some(14.0)));
    s.notice_clock.hover = true;
    assert_eq!(s.notice_tick(12.0), (true, None), "the bar fills again");
    assert_eq!(s.notice_tick(30.0), (false, None), "held while hovered");
    s.notice_clock.hover = false;
    assert_eq!(s.notice_tick(31.0), (true, Some(35.0)));
    assert!(!s.notice_tick(34.9).0);
    assert_eq!(s.notice_tick(35.0), (true, None));
    assert!(s.notice.is_none());
}

#[test]
fn a_failure_stays_longer_and_work_stays_until_it_ends() {
    let mut s = State::new();
    s.notify(Tone::Bad, "No");
    assert_eq!(s.notice_tick(0.0).1, Some(8.0));
    s.working("Saving to the keyboard");
    assert_eq!(s.notice_tick(100.0), (false, None));
    assert_eq!(s.notice_tick(500.0), (false, None));
    assert!(s.notice_busy && s.notice.is_some());
    s.notify(Tone::Good, "Saved to the keyboard.");
    assert!(!s.notice_busy);
    assert_eq!(s.notice_tick(501.0).1, Some(505.0));
}

#[test]
fn saving_ends_in_a_timed_notice_in_the_corner() {
    let mut rt = runtime(connected());
    change(&mut rt, |s| s.set_key(0, 17, 4));
    click(&mut rt, "save");
    assert!(!rt.state.notice_busy);
    assert_eq!(
        rt.state.notice.as_ref().unwrap().1,
        "Saved to the keyboard."
    );
    let (x, y) = rt.find("notice").expect("the card");
    assert!(
        x > 900.0 && y > 700.0,
        "bottom right, not in the page flow: {x} {y}"
    );
    click(&mut rt, "notice-dismiss");
    assert!(rt.state.notice.is_none() && rt.find("notice").is_none());
}

#[test]
fn opening_the_layer_list_does_not_move_the_tools_beside_it() {
    let mut rt = runtime(connected());
    let before = (
        rt.find("layer-show").unwrap(),
        rt.find("layer-rename").unwrap(),
    );
    click(&mut rt, "layer-select");
    assert!(rt.find("menu").is_some());
    assert_eq!(rt.find("layer-show").unwrap(), before.0);
    assert_eq!(rt.find("layer-rename").unwrap(), before.1);
}

#[test]
fn the_notice_bar_runs_down_waits_under_the_pointer_and_the_card_then_goes() {
    let mut rt = runtime(connected());
    rt.update(|s, _| s.notify(Tone::Good, "Saved"));
    let bar = |rt: &Runtime<State>| {
        let id = rt.state.notice_clock.id;
        rt.find(&format!("notice-bar-{id}")).is_some()
    };
    assert!(
        !rt.state.notice_clock.running,
        "the bar is full before it starts"
    );
    rt.frame(0.1);
    assert!(rt.state.notice_clock.running && bar(&rt));
    let id = rt.state.notice_clock.id;
    rt.frame(3.9);
    assert!(rt.state.notice.is_some());

    let (x, y) = rt.find("notice").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.3);
    assert!(rt.state.notice_clock.hover && !rt.state.notice_clock.running);
    assert_ne!(rt.state.notice_clock.id, id, "a full bar is built again");
    assert!(bar(&rt));
    rt.frame(26.0);
    assert!(rt.state.notice.is_some(), "held while the pointer is on it");
    rt.pointer_move(5.0, 5.0);
    rt.frame(1.0);
    assert!(rt.state.notice.is_some(), "counts again from the start");
    rt.frame(5.0);
    assert!(rt.state.notice.is_none() && rt.find("notice").is_none());
}
