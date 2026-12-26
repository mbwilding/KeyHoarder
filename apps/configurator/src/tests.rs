//! The whole app against the simulated keyboard: clicks go through the views, edits through the
//! protocol, and results are read back from the simulated settings.

use crate::app::{Link, Page, State, Tone};
use crate::device::Port;
use crate::model::{chords, keycode as kc, macros, multi_actions};
use config_protocol::{self as protocol, MAX_MESSAGE, Request, Response, Table};
use keyboard_settings::Field;
use rune::{Env, Runtime};

fn sized(state: State, size: (f32, f32)) -> Runtime<State> {
    let env = Env {
        system_dark: true,
        scale: 1.0,
    };
    let mut rt = Runtime::new(state, crate::ui::view, size, env);
    rt.poll = Some(crate::poll);
    rt.on_key = Some(|s, event, _| s.record_key(event));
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

fn without_factory_actions() -> State {
    let mut s = connected();
    s.set_key(0, 64, 0);
    s.set_key(0, 79, 0);
    for (table, len) in [
        (Table::Macros, keyboards::DYGMA_DEFY.macros.len()),
        (Table::MultiActions, 12),
    ] {
        s.write(&Request::WriteTable {
            table,
            offset: 0,
            data: &vec![0; len],
        });
    }
    s.reload();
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

fn choose_virtual(rt: &mut Runtime<State>, board: &keyboards::Keyboard) {
    click_visible(rt, &format!("brand/{}", board.vendor));
    click_visible(rt, &format!("virtual/{}/{}", board.vendor, board.model));
}

fn open_manager(rt: &mut Runtime<State>) {
    click(rt, "keyboard-select");
    assert_eq!(rt.state.page, Page::Layout);
    assert!(rt.find("workspace-dialog").is_none());
    assert!(rt.find(&format!("switch/{}", rt.state.id)).is_some());
    click(rt, "manage-keyboards");
    assert_eq!(rt.state.page, Page::Devices);
}

fn click_visible(rt: &mut Runtime<State>, id: &str) {
    let ([x, y, w, h], _) = rt.presented("page-body").unwrap();
    let (_, centre) = rt.find(id).unwrap();
    if centre >= y + h {
        rt.wheel(x + w / 2., y + h / 2., y + h / 2. - centre);
        settle(rt);
    }
    click(rt, id);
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
fn keyboard_reads_show_progress_independently_and_clear_on_failure() {
    for size in [(320., 578.), (1360., 900.)] {
        let mut primary = connected();
        let key = format!("read-progress/{}", primary.id);
        primary.loading = true;
        primary.read_progress = (4, 10);
        let mut rt = sized(primary, size);
        assert!(rt.find(&key).is_some());
        change(&mut rt, |s| s.connect_failed("Disconnected".into()));
        assert!(rt.find(&key).is_none());
        assert_eq!(rt.state.read_progress, (0, 0));

        let mut manager = State::new();
        let mut session = State::new();
        session.link = Link::Connecting;
        let key = format!("read-progress/{}", session.id);
        manager.manager.others.push(session);
        let rt = sized(manager, size);
        assert!(rt.find(&key).is_some());
        assert!(rt.find("keyboard-empty").is_none());
    }
}

#[test]
fn connecting_reads_every_setting() {
    let s = connected();
    assert!(matches!(s.link, Link::Connected(_)));
    assert_eq!((s.page, s.pending, s.loading), (Page::Layout, 0, false));
    let (done, total) = s.read_progress;
    assert!(total > 0 && done == total);
    let kb = s.ready().unwrap();
    assert_eq!(kb.keys.len(), 800);
    assert_eq!((kb.key(0, 0), kb.key(2, 1)), (41, 0x3a));
    assert_eq!(kb.layout.unwrap().name, "Dygma Defy");
    assert_eq!(kb.fields.len(), keyboard_settings::Model::scalar_count());
    assert!(!kb.settings.caps_word.enabled);
    assert_eq!(kb.settings.tap_hold.hold_ms, 200);
    assert_eq!(kb.settings.chords.window_ms, 30);
    assert_eq!(kb.layer_names[..3], ["Base", "Navigation", "FKeys"]);
    assert_eq!(kb.layer_title(3), "Layer 4");
    assert_eq!(kb.keyscan, 15);
    assert_eq!(kb.active_layer, Some(0));
    assert!(kb.sides.is_some() && !kb.dirty);
    assert_eq!(kb.macros.len(), 1);
    assert_eq!(kb.multi_actions, [[262, 281, 2329, 283, 1]]);
    assert!(kb.chords.is_empty());
}

#[test]
fn every_manifest_opens_a_scene_with_its_factory_tables() {
    for board in keyboards::ALL {
        let path = format!("{}/{}", board.vendor, board.model);
        let (_, open) = crate::SCENES.iter().find(|(id, _)| *id == path).unwrap();
        let mut state = State::new();
        open(&mut state);
        assert_eq!(state.page, Page::Layout);
        let kb = state.ready().unwrap();
        assert_eq!(kb.layout, Some(board));
        for (i, layer) in board.layers.iter().enumerate() {
            assert_eq!(kb.layer_names[i], layer.name);
            for (pos, &code) in layer.keys.iter().enumerate() {
                assert_eq!(
                    kb.key(i as u8, pos),
                    code,
                    "{path} layer {i} position {pos}"
                );
            }
            for (led, &entry) in layer.colors.iter().enumerate() {
                assert_eq!(
                    kb.led_entry(i as u8, led as u16),
                    Some(entry),
                    "{path} LED {led}"
                );
            }
        }
    }
}

#[test]
fn manifest_features_control_the_layout_editor() {
    for board in keyboards::ALL {
        let mut state = State::new();
        state.connect_virtual(board);
        let mut rt = runtime(state);
        let features = board.features;
        for (id, enabled) in [
            ("actions", features.multi),
            ("action/0", features.multi),
            ("action/1", features.multi),
            ("picker-tab/Colors", features.lighting),
            ("picker-tab/Chords", features.chords),
            ("picker-tab/Macros", features.macros),
            ("picker-tab/Mouse", features.mouse),
            ("picker-tab/Wireless", features.battery || features.wireless),
        ] {
            assert_eq!(rt.find(id).is_some(), enabled, "{} {id}", board.name);
        }
        click(&mut rt, "nav/Preferences");
        for (id, enabled) in [
            ("setting/tap_hold.hold_ms", features.multi),
            ("setting/chords.window_ms", features.chords),
            ("setting/caps_word.enabled", features.caps_word),
            ("prefs-tab/Mouse", features.mouse),
            ("prefs-tab/Lighting", features.lighting),
            ("prefs-tab/Battery", features.battery),
            ("prefs-tab/Radio", features.wireless),
        ] {
            assert_eq!(rt.find(id).is_some(), enabled, "{} {id}", board.name);
        }
    }
}

#[test]
fn a_plain_keyboard_edits_the_whole_key_without_gesture_controls() {
    let mut s = without_factory_actions();
    static PLAIN: std::sync::LazyLock<keyboards::Keyboard> =
        std::sync::LazyLock::new(|| keyboards::Keyboard {
            features: Default::default(),
            ..keyboards::DYGMA_DEFY
        });
    s.kb.as_mut().unwrap().layout = Some(&PLAIN);
    let original = kc::tap_hold_modifier(1, 44);
    s.set_key(0, 17, original);
    let mut rt = runtime(s);
    for id in [
        "actions",
        "action/0",
        "action/1",
        "panel-divider",
        "picker-tab/Colors",
        "picker-tab/Chords",
        "picker-tab/Macros",
        "picker-tab/Mouse",
        "picker-tab/Wireless",
        "glow/70",
    ] {
        assert!(rt.find(id).is_none(), "{id}");
    }
    click(&mut rt, "key/17");
    assert_eq!(rt.state.picked(), Some(original));
    click(&mut rt, "pick/4");
    assert_eq!(rt.state.picked(), Some(4));
    assert_eq!(device_words(&mut rt.state, Table::Keys, 18)[17], 4);
    assert!(rt.state.ready().unwrap().multi_actions.is_empty());
    click(&mut rt, "nav/Preferences");
    assert!(rt.find("setting/auto_shift.enabled").is_some());
    for id in [
        "prefs-tab/Lighting",
        "prefs-tab/Battery",
        "prefs-tab/Radio",
        "prefs-tab/Mouse",
        "setting/tap_hold.hold_ms",
        "setting/mouse.speed",
        "setting/chords.window_ms",
    ] {
        assert!(rt.find(id).is_none(), "{id}");
    }
}

#[test]
fn manifest_previews_have_keycap_labels() {
    for action in keyboards::PREVIEW {
        let legend = kc::describe(action.code);
        assert_eq!(legend.top, action.top);
        assert_eq!(legend.label, action.label);
    }
}

#[test]
fn defy_install_and_retry_go_directly_to_the_keyboard() {
    use crate::app::install::Stage;
    let target = firmware_installer::targets()
        .find(|t| t.keyboard.model == "defy")
        .unwrap();
    let mut state = State::new();
    state.go(Page::Firmware);
    state.select_install(target, false);
    let mut rt = sized(state, (390., 720.));
    for stage in [Stage::Start, Stage::Stopped("Disconnected".into())] {
        change(&mut rt, |s| s.install.stage = stage);
        assert!(rt.find("stock-backup").is_none());
        assert_eq!(
            rt.find("install-action").is_some(),
            crate::device::supported()
        );
    }
    change(&mut rt, |s| {
        s.install.stage = Stage::Progress(firmware_installer::dygma::Step::Reading)
    });
    assert!(rt.find("install-action").is_none());
}

#[test]
fn verified_dfu_offers_connection_to_the_running_keyboard_even_after_cancellation() {
    use crate::app::install::Stage;
    for target in firmware_installer::targets()
        .filter(|target| target.profile.driver == firmware_installer::Driver::Stm32Dfu)
    {
        let mut state = State::new();
        state.go(Page::Firmware);
        state.select_install(target, false);
        state.install.stage = Stage::Done(None);
        let mut rt = sized(state, (412., 700.));
        assert_ne!(target.usb(), target.loader());
        for attempt in 0..2 {
            if attempt == 1 {
                change(&mut rt, |s| {
                    s.install.stage = Stage::Done(Some("No keyboard was chosen.".into()))
                });
            }
            assert_eq!(rt.find("dfu-connect").is_some(), crate::device::supported());
            assert!(rt.find("dfu-done").is_some());
            assert!(rt.find("dfu-download").is_none());
            assert!(!rt.state.flash.busy());
        }
        click_visible(&mut rt, "dfu-done");
        assert_eq!(rt.state.page, Page::Devices);
        assert!(rt.state.install.target.is_none());
    }
}

#[test]
fn editor_pages_need_a_keyboard() {
    let mut rt = runtime(State::new());
    assert_eq!(rt.state.page, Page::Devices);
    assert!(rt.find("nav/Layout").is_none());
    assert_eq!(rt.state.page, Page::Devices);
    click(&mut rt, "nav/Firmware");
    assert_eq!(rt.state.page, Page::Firmware);
    for target in firmware_installer::targets() {
        let key = format!("stock-{}", target.firmware.artifact);
        click_visible(&mut rt, &key);
        assert_eq!(
            rt.find("hosted-firmware").is_some(),
            cfg!(feature = "hosted-firmware")
        );
        assert!(rt.find("local-firmware").is_some());
        click(&mut rt, "stock-back");
    }
    click(&mut rt, "stock-back");
    assert_eq!(rt.state.page, Page::Devices);
    assert!(rt.find("virtual/dygma/defy").is_none());
    click(&mut rt, "add-virtual");
    assert!(rt.find("virtual/zsa/voyager").is_none());
    click_visible(&mut rt, "brand/zsa");
    assert!(rt.find("virtual/dygma/defy").is_none());
    assert!(rt.find("virtual/zsa/voyager").is_some());
    assert!(rt.find("virtual/zsa/moonlander").is_some());
    click(&mut rt, "virtual-back");
    assert!(rt.find("brand/zsa").is_some());
    click(&mut rt, "virtual-back");
    click(&mut rt, "add-virtual");
    choose_virtual(&mut rt, &keyboards::DYGMA_DEFY);
    assert_eq!(rt.state.page, Page::Layout);
    assert!(rt.find("nav/Macros").is_none());
    let original = rt.state.ready().unwrap().keys.clone();
    click(&mut rt, "picker-tab/Macros");
    click(&mut rt, "macro-create");
    assert!(rt.state.ui.macro_open && rt.find("macro-panel").is_some());
    assert!(rt.find("key/17").is_some());
    assert_eq!(rt.state.ready().unwrap().keys, original);
    click(&mut rt, "macro-back");
    assert!(!rt.state.ui.macro_open && rt.find("macro-panel").is_none());
    for key in [17, 18] {
        click(&mut rt, &format!("key/{key}"));
        click(&mut rt, &format!("pick/code/{}", kc::MACRO));
        assert_eq!(rt.state.ready().unwrap().key(0, key), kc::MACRO);
    }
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
fn saving_checks_the_device_before_committing_a_tap_hold() {
    for table in [Table::Keys, Table::MultiActions] {
        let mut s = connected();
        s.set_key(0, 46, kc::tap_hold_modifier(4, 22));
        s.send(
            &Request::WriteTable {
                table,
                offset: if table == Table::Keys { 92 } else { 0 },
                data: &kc::MULTI_ACTION.to_le_bytes(),
            },
            |_, reply| assert_eq!(reply, Response::Done),
        );
        s.save();
        assert!(!s.saving && s.ready().unwrap().dirty);
        assert_eq!(s.notice.as_ref().unwrap().0, Tone::Bad);
        let Port::Sim(sim) = &s.port else { panic!() };
        assert_eq!(sim.saves, 0);
    }
}

#[test]
fn converting_an_imported_s_and_right_ctrl_survives_save_and_reload() {
    let mut s = without_factory_actions();
    let data = [22u16, 228, 1, 1, 1, 0]
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    s.write(&Request::WriteTable {
        table: Table::MultiActions,
        offset: 0,
        data: &data,
    });
    s.set_key(0, 46, kc::MULTI_ACTION);
    s.reload();
    assert_eq!(s.ready().unwrap().key(0, 46), kc::MULTI_ACTION);
    s.ui.selected = Some(46);
    s.select_slot(1);
    s.pick(228);
    s.save();
    assert_eq!(s.notice.as_ref().unwrap().0, Tone::Good);
    s.reload();
    let kb = s.ready().unwrap();
    assert_eq!(kb.key(0, 46), kc::tap_hold_modifier(4, 22));
    assert_eq!(kb.slots(kb.key(0, 46)), [22, 228, 0, 0, 0]);
}

#[test]
fn the_bluetooth_icon_assigns_the_device_menu() {
    let mut rt = runtime(connected());
    click(&mut rt, "key/17");
    click(&mut rt, "picker-tab/Wireless");
    let code = hid_reports::names::BLUETOOTH_PAIRING;
    click(&mut rt, &format!("pick/code/{code}"));
    assert_eq!(rt.state.ready().unwrap().key(0, 17), code);
    assert_eq!(kc::action_label(code), "Bluetooth");
}

#[test]
fn a_hold_action_makes_a_tap_hold_key() {
    let mut rt = runtime(without_factory_actions());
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
fn tap_hold_legends_match_across_storage_formats() {
    let mut state = connected();
    let kb = state.kb.as_mut().unwrap();
    let empty = multi_actions::NONE;
    for hold in (224..=231).chain(kc::LAYER_SHIFT..kc::LAYER_SHIFT + 8) {
        kb.multi_actions = vec![[4, hold, empty, empty, empty]];
        let packed = kc::tap_hold(4, hold).unwrap();
        assert_eq!(kb.legend(kc::MULTI_ACTION), kb.legend(packed));
    }
}

#[test]
fn more_actions_take_a_multi_action_entry_and_free_it_again() {
    let mut rt = runtime(without_factory_actions());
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
    assert_eq!(kb.legend(kc::MULTI_ACTION).caption(), "B");

    click(&mut rt, "key/18");
    click(&mut rt, "pick/6");
    click(&mut rt, "action/3");
    click(&mut rt, "pick/7");
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.key(0, 18), kc::MULTI_ACTION + 1);
    assert_eq!(kb.multi_actions[1], [6, none, none, 7, none]);
    assert_eq!(kb.legend(kc::MULTI_ACTION + 1).caption(), "Multi");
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
fn live_keys_match_each_physical_switch_in_the_firmware_row_bitmap() {
    for board in keyboards::ALL {
        let mut state = State::new();
        state.connect_virtual(board);
        for key in board.keys {
            let index = board.index(key);
            let mut held = [0; protocol::KEY_BYTES];
            let offset = 2 * usize::from(key.row);
            held[offset..offset + 2].copy_from_slice(&(1u16 << key.column).to_le_bytes());
            state.device_event(protocol::Event::Keys(held));
            let kb = state.ready().unwrap();
            let lit: Vec<_> = (0..board.positions())
                .filter(|&pos| kb.is_held(pos))
                .collect();
            assert_eq!(
                lit,
                [index],
                "{} row {} column {}",
                board.name,
                key.row,
                key.column
            );
            state.device_event(protocol::Event::Keys([0; protocol::KEY_BYTES]));
            assert!(!state.ready().unwrap().is_held(index));
            state.simulate_key(index);
            assert_eq!(state.ready().unwrap().held, held);
            state.simulate_key(index);
            assert_eq!(state.ready().unwrap().held, [0; protocol::KEY_BYTES]);
        }
    }
}

#[test]
fn voyager_live_thumb_keys_and_both_halves_ignore_unused_bits() {
    let mut state = State::new();
    state.connect_virtual(&keyboards::ZSA_VOYAGER);
    let mut rows = [0u8; protocol::KEY_BYTES];
    rows[1] = 0xf8;
    rows[2] = 1;
    rows[8] = 0xf0;
    state.device_event(protocol::Event::Keys(rows));
    let kb = state.ready().unwrap();
    let lit: Vec<_> = (0..kb.positions()).filter(|&pos| kb.is_held(pos)).collect();
    assert_eq!(lit, [11, 12, 52, 53, 54, 55]);
    assert!(!kb.is_held(kb.positions()));
    state.device_event(protocol::Event::Keys([0; protocol::KEY_BYTES]));
    assert!((0..60).all(|index| !state.ready().unwrap().is_held(index)));
}

#[test]
fn the_keyboard_view_shows_held_keys_and_follows_layers() {
    let mut rt = runtime(connected());
    assert!(rt.find("nav/Live").is_none() && rt.find("live-layer").is_none());
    change(&mut rt, |s| s.set_key(0, 16, kc::LAYER_SHIFT + 1));

    // Keys take the color their layer's color map gives their LED.
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.led_color(0, 0), Some([214, 129, 255]));
    assert_eq!(kb.led_color(1, 18), Some([239, 219, 255]));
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

    assert!(rt.find("follow").is_none());
    change(&mut rt, |s| s.simulate_key(16));
    assert_eq!(rt.state.ready().unwrap().active_layer, Some(1));
    assert_eq!((rt.state.ui.layer, rt.state.ui.selected), (1, None));
    assert!(rt.state.ready().unwrap().is_held(16));
    change(&mut rt, |s| s.simulate_key(16));
    assert_eq!(rt.state.ui.layer, 0);

    click(&mut rt, "nav/Firmware");
    change(&mut rt, |s| s.simulate_key(16));
    assert!(rt.state.ready().unwrap().is_held(16));
    assert_eq!(rt.state.ui.layer, 1);
    change(&mut rt, State::reload);
    assert_eq!(rt.state.ui.layer, 1);
    assert!(rt.state.ready().unwrap().is_held(16));
    change(&mut rt, |s| s.go(Page::Layout));
    change(&mut rt, |s| s.simulate_key(16));
    assert_eq!(rt.state.ready().unwrap().held, [0; 16]);
    assert_eq!(rt.state.ui.layer, 0);
}

#[test]
fn layer_selection_and_events_stay_in_sync_through_reload_and_dialogs() {
    let mut rt = runtime(connected());
    assert!(rt.find("follow").is_none());
    click(&mut rt, "layer-select");
    click(&mut rt, "layer/2");
    assert_eq!(rt.state.ready().unwrap().active_layer, Some(2));
    change(&mut rt, State::reload);
    assert_eq!(rt.state.ui.layer, 2);
    open_manager(&mut rt);
    assert!(rt.find("home-preview").is_some());
    change(&mut rt, |s| s.device_event(protocol::Event::Layer(1)));
    assert_eq!(rt.state.ui.layer, 1);
    click(&mut rt, "nav/Layout");
    assert_eq!(rt.state.ready().unwrap().active_layer, Some(1));
    click(&mut rt, "layer-select");
    click(&mut rt, "layer/0");
    assert_eq!(rt.state.ready().unwrap().active_layer, Some(0));
}

#[test]
fn a_layer_change_while_clearing_keeps_the_original_target() {
    let mut rt = runtime(connected());
    click(&mut rt, "layer-select");
    click(&mut rt, "layer/2");
    let before = rt.state.ready().unwrap().keys.clone();
    click(&mut rt, "layer-select");
    click(&mut rt, "layer-clear/2");
    change(&mut rt, |s| s.device_event(protocol::Event::Layer(1)));
    assert_eq!(rt.state.ui.layer, 1);
    click(&mut rt, "clear/transparent");
    let kb = rt.state.ready().unwrap();
    assert_eq!(&kb.keys[..160], &before[..160]);
    assert!(kb.keys[160..240].iter().all(|&k| k == kc::TRANSPARENT));
}

#[test]
fn expanded_keyboard_tracks_events_and_returns_to_the_same_editor() {
    let mut s = connected();
    s.set_key(0, 16, kc::LAYER_SHIFT + 1);
    let mut rt = runtime(s);
    click(&mut rt, "key/17");
    let before = rt.presented("keyboard").unwrap().0;
    click(&mut rt, "expand");
    assert!(rt.find("picker").is_none() && rt.find("layer-select").is_none());
    assert!(rt.find("panel-divider").is_none());
    assert!(rt.presented("keyboard").unwrap().0[3] > before[3]);
    let [x, y, w, h] = rt.presented("key/18").unwrap().0;
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.pointer_up(x + w / 2., y + h / 2.);
    settle(&mut rt);
    assert_eq!(rt.state.ui.selected, Some(17));
    click(&mut rt, "collapse");
    assert_eq!(rt.presented("keyboard").unwrap().0, before);
    assert_eq!(rt.state.ui.selected, Some(17));
    click(&mut rt, "expand");
    change(&mut rt, |s| s.simulate_key(16));
    assert_eq!(rt.state.ui.layer, 1);
    assert!(rt.state.ready().unwrap().is_held(16));
    change(&mut rt, |s| s.simulate_key(16));
    assert_eq!(rt.state.ui.layer, 0);
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    settle(&mut rt);
    assert!(rt.find("picker").is_some());
    assert_eq!(rt.presented("keyboard").unwrap().0, before);
}

#[test]
fn expanded_keyboard_fits_all_boards_and_leaves_the_exit_clear() {
    for board in keyboards::ALL {
        for size in [
            (320., 700.),
            (1240., 780.),
            (1360., 768.),
            (1600., 950.),
            (3840., 2160.),
        ] {
            let mut s = State::new();
            s.connect_virtual(board);
            s.go(Page::Layout);
            let mut rt = sized(s, size);
            click(&mut rt, "expand");
            let [x, y, w, h] = rt.presented("keyboard").unwrap().0;
            let [left, top, bw, bh] = rt.presented("collapse").unwrap().0;
            assert!(left + bw <= size.0 && top >= 0.);
            assert!(
                x + w <= left || y >= top + bh,
                "{size:?} board {x} {y} {w} {h}, exit {left} {top} {bw} {bh}"
            );
            assert!(x >= 11. && y >= 11. && x + w <= size.0 - 11. && y + h <= size.1 - 11.);
            assert!(w >= size.0 - 25. || h >= size.1 - 69.);
        }
    }
}

#[test]
fn restoring_defy_base_keeps_custom_actions_and_reuses_the_factory_ones() {
    let mut s = without_factory_actions();
    s.add_macro();
    s.add_steps(vec![macros::Step::Tap(4)]);
    s.ui.selected = Some(17);
    s.ui.slot = 3;
    s.pick(5);
    let custom = s.ready().unwrap().multi_actions[0];
    for _ in 0..2 {
        s.restore_factory_layer();
        s.reload();
        let kb = s.ready().unwrap();
        assert_eq!(kb.key(0, 64), kc::MULTI_ACTION + 1);
        assert_eq!(kb.key(0, 79), kc::MACRO + 1);
        assert_eq!(kb.multi_actions, [custom, [262, 281, 2329, 283, 1]]);
        assert_eq!(kb.macros.len(), 2);
        assert_eq!(kb.macros[0], [macros::Step::Tap(4)]);
        assert_eq!(kb.macros[1], macros::parse(keyboards::DYGMA_DEFY.macros)[0]);
    }
}

#[test]
fn layer_row_actions_leave_the_typing_layer_and_key_selection_alone() {
    let mut rt = runtime(connected());
    let before = rt.state.ready().unwrap().active_layer;
    click(&mut rt, "key/17");
    click(&mut rt, "layer-select");
    click(&mut rt, "layer-copy/2");
    assert!(rt.find("copy-from/3").is_none());
    click(&mut rt, "copy-from/0");
    assert!(rt.state.ui.dialog.is_none());
    let words = device_words(&mut rt.state, Table::Keys, 800);
    assert_eq!(words[160..240], words[..80]);

    click(&mut rt, "layer-select");
    click(&mut rt, "layer-clear/2");
    click(&mut rt, "clear/transparent");
    let words = device_words(&mut rt.state, Table::Keys, 800);
    assert!(words[160..240].iter().all(|&k| k == kc::TRANSPARENT));
    assert_eq!(words[157], 98);

    click(&mut rt, "layer-select");
    click(&mut rt, "layer-clear/2");
    click(&mut rt, "clear/factory");
    assert_eq!(
        device_words(&mut rt.state, Table::Keys, 800)[160..240],
        *keyboards::DYGMA_DEFY.layers[2].keys
    );
    click(&mut rt, "layer-select");
    click(&mut rt, "layer-clear/1");
    click(&mut rt, "clear/none");
    assert!(
        device_words(&mut rt.state, Table::Keys, 800)[80..160]
            .iter()
            .all(|&k| k == 0)
    );
    click(&mut rt, "layer-select");
    click(&mut rt, "layer-clear/1");
    click(&mut rt, "clear/factory");
    let words = device_words(&mut rt.state, Table::Keys, 800);
    assert_eq!(words[80..160], *keyboards::DYGMA_DEFY.layers[1].keys);
    click(&mut rt, "layer-select");

    click(&mut rt, "layer-rename/2");
    rt.paste("Symbols");
    settle(&mut rt);
    click(&mut rt, "layer-name-apply");
    assert_eq!(rt.state.ready().unwrap().layer_title(2), "Symbols");
    assert!(rt.find("layer-name").is_none());
    click(&mut rt, "layer-rename/2");
    change(&mut rt, |s| {
        s.ui.layer_name.text = "A name that is too long".into();
        s.rename_layer();
    });
    assert_eq!(rt.state.notice.as_ref().unwrap().0, Tone::Bad);
    assert_eq!(rt.state.ready().unwrap().layer_title(2), "Symbols");

    click(&mut rt, "layer-name-cancel");
    assert!(rt.find("menu").is_some());
    assert!(rt.find("layer-name").is_none());
    press(&mut rt, rune::Key::Escape, Default::default());
    assert!(rt.find("menu").is_none());
    assert!(rt.find("layer-show").is_none());
    assert_eq!(rt.state.ready().unwrap().active_layer, before);
    assert_eq!(rt.state.ui.layer, 0);
    assert_eq!(rt.state.ui.selected, Some(17));
    change(&mut rt, State::reload);
    assert_eq!(rt.state.ready().unwrap().layer_title(2), "Symbols");
    assert_eq!(rt.state.ui.layer, 0);
}

#[test]
fn macros_are_written_assigned_and_renumbered_on_delete() {
    let mut rt = runtime(without_factory_actions());
    change(&mut rt, |s| s.open_macros());
    click(&mut rt, "macro-select");
    click(&mut rt, "macro-new");
    change(&mut rt, |s| s.ui.macro_text = rune::TextEdit::new("Hi"));
    click(&mut rt, "macro-text-add");
    click(&mut rt, "macro-action/Delay");
    click(&mut rt, "macro-delay-add");
    click(&mut rt, "macro-action/Keys");
    click(&mut rt, "pick/40");
    click(&mut rt, "macro-select");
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
    click(&mut rt, "macro-select");
    click(&mut rt, "macro-delete/0");
    let kb = rt.state.ready().unwrap();
    assert_eq!((kb.key(0, 17), kb.key(0, 18)), (0, kc::MACRO));
    assert_eq!(kb.macros, vec![vec![macros::Step::Tap(5)]]);
    let words = device_words(&mut rt.state, Table::Keys, 19);
    assert_eq!((words[17], words[18]), (0, kc::MACRO));
}

#[test]
fn the_macro_memory_limit_is_enforced() {
    let mut s = without_factory_actions();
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
fn the_action_strip_and_key_selection_stay_put_across_picker_tabs() {
    let mut rt = runtime(connected());
    click(&mut rt, "key/17");
    click(&mut rt, "action/1");
    let keyboard = rt.presented("keyboard").unwrap().0;
    let strip = rt.presented("actions").unwrap().0;
    let key = rt.state.ready().unwrap().key(0, 17);
    for target in [
        "picker-tab/Colors",
        "color/6",
        "key/18",
        "picker-tab/Chords",
        "chord-new",
        "key/17",
        "key/18",
        "chord-result",
        "chord-pick-cancel",
        "chord-result",
        "pick/41",
        "chord-apply",
        "picker-tab/Colors",
    ] {
        click(&mut rt, target);
        assert_eq!(rt.presented("keyboard").unwrap().0, keyboard, "{target}");
        assert_eq!(rt.presented("actions").unwrap().0, strip, "{target}");
        for i in 0..5 {
            assert!(rt.find(&format!("action/{i}")).is_some());
        }
        assert_eq!((rt.state.ui.selected, rt.state.ui.slot), (Some(17), 1));
    }
    click(&mut rt, "action/0");
    assert!(rt.find("pick/4").is_some());
    assert_eq!(rt.state.picked(), Some(key));
    assert_eq!(rt.state.ready().unwrap().chords[0].action, 41);
}

fn chord_editor(action: u16) -> Runtime<State> {
    let mut s = connected();
    s.ui.selected = Some(19);
    s.ui.slot = 1;
    s.open_chords();
    s.add_chord();
    s.toggle_chord_key(17);
    s.toggle_chord_key(18);
    s.set_chord_action(action);
    s.save();
    let mut rt = runtime(s);
    click(&mut rt, "chord-result");
    rt
}

fn press(rt: &mut Runtime<State>, key: rune::Key, mods: rune::Mods) {
    rt.key(rune::KeyEvent { key, mods });
    settle(rt);
}

#[test]
fn chord_shortcuts_can_start_with_the_modifiers_or_the_key() {
    let mut rt = chord_editor(kc::NO_KEY);
    let mut chords = rt.state.ready().unwrap().chords.clone();
    let keys = rt.state.ready().unwrap().keys.clone();
    let shortcut = kc::key(18, kc::CTRL | kc::SHIFT);
    for clicks in [
        ["mod/Control", "mod/Shift", "pick/18"],
        ["pick/18", "mod/Control", "mod/Shift"],
        ["mod/Shift", "pick/18", "mod/Control"],
    ] {
        for target in clicks {
            click(&mut rt, target);
        }
        assert_eq!(rt.state.picked(), Some(shortcut));
        assert!(!rt.state.ready().unwrap().dirty);
        assert_eq!(
            chords::parse(&device_words(&mut rt.state, Table::Chords, 10)),
            chords
        );
        click(&mut rt, "chord-pick-cancel");
        assert!(rt.state.editing_chord());
        assert_eq!((rt.state.ui.selected, rt.state.ui.slot), (Some(19), 1));
        click(&mut rt, "chord-result");
        assert_eq!(rt.state.picked(), Some(kc::NO_KEY));
    }
    click(&mut rt, "mod/Control");
    click(&mut rt, "chord-apply");
    assert!(rt.state.picking_result());
    click(&mut rt, "pick/5");
    click(&mut rt, "pick/18");
    click(&mut rt, "mod/Shift");
    click(&mut rt, "chord-apply");
    assert!(rt.state.editing_chord() && !rt.state.picking_result());
    assert_eq!((rt.state.ui.selected, rt.state.ui.slot), (Some(19), 1));
    assert!(rt.state.ready().unwrap().dirty);
    assert_eq!(rt.state.ready().unwrap().keys, keys);
    chords[0].action = shortcut;
    assert_eq!(
        chords::parse(&device_words(&mut rt.state, Table::Chords, 10)),
        chords
    );
}

#[test]
fn typing_a_chord_shortcut_captures_one_key_and_escapes_in_stages() {
    let mut rt = chord_editor(41);
    let control = rune::Mods {
        ctrl: true,
        ..Default::default()
    };
    for (key, usage) in [
        (rune::Key::Command('c'), 6),
        (rune::Key::Function(16), 107),
        (rune::Key::Enter, 40),
        (rune::Key::Tab, 43),
        (rune::Key::Text("!".into()), kc::SHIFT | 30),
    ] {
        click(&mut rt, "chord-record");
        press(&mut rt, key, control);
        press(&mut rt, rune::Key::Text("b".into()), Default::default());
        assert_eq!(rt.state.picked(), Some(kc::CTRL | usage));
        assert!(!rt.state.ready().unwrap().dirty);
    }
    click(&mut rt, "chord-record");
    press(&mut rt, rune::Key::Escape, Default::default());
    assert!(!rt.state.ui.chord_result.unwrap().listening);
    assert_eq!(rt.state.picked(), Some(kc::CTRL | kc::SHIFT | 30));
    press(&mut rt, rune::Key::Escape, Default::default());
    assert!(rt.state.editing_chord());
    assert_eq!(rt.state.ready().unwrap().chords[0].action, 41);
    assert_eq!((rt.state.ui.selected, rt.state.ui.slot), (Some(19), 1));
}

#[test]
fn shortcut_capture_takes_navigation_keys_before_the_focused_button() {
    let mut rt = chord_editor(kc::NO_KEY);
    for (key, usage) in [
        (rune::Key::Enter, 40),
        (rune::Key::Tab, 43),
        (rune::Key::Text(" ".into()), 44),
        (rune::Key::Right, 79),
    ] {
        click(&mut rt, "chord-record");
        press(&mut rt, key, Default::default());
        assert_eq!(rt.state.picked(), Some(usage));
    }
    click(&mut rt, "chord-apply");
    assert_eq!(rt.state.ready().unwrap().chords[0].action, 79);
}

#[test]
fn saving_waits_for_the_chord_result_to_be_applied_or_cancelled() {
    let mut rt = chord_editor(41);
    change(&mut rt, |s| s.set_key(0, 19, 4));
    click(&mut rt, "pick/5");
    click(&mut rt, "save");
    assert!(rt.state.ready().unwrap().dirty);
    assert_eq!(rt.state.ready().unwrap().chords[0].action, 41);
    click(&mut rt, "chord-apply");
    click(&mut rt, "save");
    assert!(!rt.state.ready().unwrap().dirty);
    assert_eq!(rt.state.ready().unwrap().chords[0].action, 5);
}

#[test]
fn navigation_and_focus_loss_stop_shortcut_capture() {
    let mut rt = chord_editor(kc::CTRL | 4);
    click(&mut rt, "chord-record");
    rt.window_focus(true);
    rt.window_focus(false);
    settle(&mut rt);
    assert!(!rt.state.ui.chord_result.unwrap().listening);
    click(&mut rt, "chord-record");
    click(&mut rt, "layer-select");
    assert!(rt.find("menu").is_some());
    assert!(!rt.state.ui.chord_result.unwrap().listening);
    press(&mut rt, rune::Key::Escape, Default::default());
    assert!(rt.find("menu").is_none() && rt.state.picking_result());
    click(&mut rt, "chord-record");
    click(&mut rt, "picker-tab/Layers");
    assert!(!rt.state.ui.chord_result.unwrap().listening);
    click(&mut rt, "chord-record");
    change(&mut rt, |s| s.go(Page::Preferences));
    press(&mut rt, rune::Key::Escape, Default::default());
    assert_eq!(rt.state.page, Page::Layout);
    assert!(!rt.state.ui.chord_result.unwrap().listening);
    press(&mut rt, rune::Key::Text("x".into()), Default::default());
    assert_eq!(rt.state.picked(), Some(kc::CTRL | 4));
    click(&mut rt, "chord-apply");
    assert!(!rt.state.ready().unwrap().dirty);
}

#[test]
fn multi_actions_and_chords_survive_a_reload() {
    let mut rt = runtime(without_factory_actions());
    click(&mut rt, "key/17");
    click(&mut rt, "pick/4");
    click(&mut rt, "action/1");
    click(&mut rt, "pick/224");
    click(&mut rt, "action/3");
    click(&mut rt, "pick/5");
    let key = [4, 224, multi_actions::NONE, 5, multi_actions::NONE];
    assert_eq!(rt.state.ready().unwrap().multi_actions, vec![key]);
    assert_eq!(rt.state.ready().unwrap().key(0, 17), kc::MULTI_ACTION);

    assert!(rt.find("nav/Chords").is_none());
    click(&mut rt, "picker-tab/Chords");
    assert!(rt.find("action/0").is_some());
    click(&mut rt, "chord-new");
    click(&mut rt, "key/17");
    click(&mut rt, "key/18");
    click(&mut rt, "key/19");
    click(&mut rt, "key/19");
    assert!(rt.find("chord-warning").is_some());
    click(&mut rt, "chord-result");
    assert!(rt.find("chord-picking").is_some());
    click(&mut rt, "pick/41");
    click(&mut rt, "chord-apply");
    assert!(rt.find("chord-warning").is_none() && rt.find("chords").is_some());
    assert_eq!(rt.state.ready().unwrap().key(0, 17), kc::MULTI_ACTION);
    click(&mut rt, "chord-layer/1");
    let chord = chords::Chord {
        keys: vec![17, 18],
        layer: 1,
        enabled: true,
        flags: 0,
        action: 41,
    };

    rt.state.reload();
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.multi_actions, vec![key]);
    assert_eq!(kb.chords, vec![chord]);
    assert!(matches!(rt.state.link, Link::Connected(_)));
    assert_eq!(rt.state.page, Page::Layout);
}

#[test]
fn chord_settings_are_editable_on_all_keyboards() {
    for board in keyboards::ALL.iter().filter(|b| b.features.chords) {
        let mut state = State::new();
        state.connect_virtual(board);
        let mut rt = sized(state, (1360., 1800.));
        assert!(rt.find("picker-tab/Chords").is_some());
        click(&mut rt, "nav/Preferences");
        for (field, initial, value) in [(Field::ChordWindow, 30, 45), (Field::ChordIdle, 100, 0)] {
            let name = field.name();
            assert!(rt.find(&format!("setting/{name}")).is_some());
            assert_eq!(field.get(&rt.state.ready().unwrap().settings), initial);
            rt.state.set_setting(field, value);
        }
        rt.state.reload();
        let kb = rt.state.ready().unwrap();
        assert_eq!(kb.settings.chords.window_ms, 45);
        assert_eq!(kb.settings.chords.idle_ms, 0);
    }
}

#[test]
fn all_settings_are_reachable_from_their_device_menus() {
    let mut rt = sized(connected(), (1360., 2600.));
    click(&mut rt, "nav/Preferences");
    assert!(rt.find("keyscan").is_none());
    let (x, y) = rt.find("prefs/Keys").unwrap();
    rt.wheel(x, y, -600.);
    settle(&mut rt);
    for field in [Field::ContinueOnDigits, Field::ContinueOnBackspace] {
        let key = format!("setting/{}", field.name());
        for expected in [0, 1] {
            click(&mut rt, &key);
            assert_eq!(field.get(&rt.state.ready().unwrap().settings), expected);
        }
    }
    click(&mut rt, "prefs-tab/Mouse");
    for field in [
        Field::MouseSpeed,
        Field::MouseRepeat,
        Field::MouseAcceleration,
        Field::MouseAccelerationInterval,
        Field::MouseMaxSpeed,
        Field::ScrollSpeed,
        Field::ScrollRepeat,
    ] {
        assert!(rt.find(&format!("setting/{}", field.name())).is_some());
    }
    click(&mut rt, "prefs-tab/Radio");
    assert!(rt.find("setting/rf.channel_hop").is_none());
    click(&mut rt, "prefs-tab/Backups");
    assert!(rt.find("backup-restore").is_some());
    assert!(rt.find("setting/rf.channel_hop").is_none());
}

#[test]
fn settings_write_scalars_layout_and_mode() {
    let mut rt = sized(connected(), (1360.0, 2600.0));
    click(&mut rt, "nav/Preferences");
    click(&mut rt, "default-layer/3");
    click(&mut rt, "setting/auto_shift.enabled");
    rt.state.set_setting(Field::HoldTime, 300);
    rt.state.set_setting(Field::HoldTime, 300);
    click(&mut rt, "prefs-tab/Lighting");
    click(&mut rt, "led-mode/2");
    click(&mut rt, "prefs-tab/Radio");
    click(&mut rt, "setting/rf.transmit_power/2");
    click(&mut rt, "prefs-tab/Backups");
    assert!(rt.find("backup-save").is_some());
    assert!(rt.find("keyscan").is_none());

    rt.state.reload();
    let kb = rt.state.ready().unwrap();
    assert_eq!((kb.default_layer, kb.mode), (3, 2));
    assert!(kb.settings.auto_shift.enabled);
    assert_eq!(kb.settings.tap_hold.hold_ms, 300);
    assert_eq!(kb.settings.rf.transmit_power, 2);
}

#[test]
fn battery_controls_keep_the_sleep_delay_separate_from_energy_saving() {
    let mut rt = sized(connected(), (1360., 1240.));
    click(&mut rt, "nav/Preferences");
    click(&mut rt, "prefs-tab/Battery");
    let delay = "setting/power.sleep_delay_s";
    assert!(rt.find(delay).is_some());
    click(&mut rt, "setting/power.sleep_enabled");
    click(&mut rt, "setting/power.battery_saving_mode");
    assert!(rt.find(delay).is_none());
    assert!(rt.find("sleep-summary").is_none());
    click(&mut rt, "setting/power.sleep_enabled");
    assert!(rt.find("sleep-summary").is_some());
    click(&mut rt, delay);
    let saved = rt.state.ready().unwrap().settings.power.sleep_delay_s;
    assert!((120..3600).contains(&saved));
    assert_eq!(saved % 60, 0);
    click(&mut rt, "setting/power.sleep_enabled");
    assert!(rt.find(delay).is_none());
    click(&mut rt, "setting/power.sleep_enabled");
    rt.state.save();
    rt.state.reload();
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.settings.power.battery_saving_mode, 0);
    assert!(kb.settings.power.sleep_enabled);
    assert_eq!(kb.settings.power.sleep_delay_s, saved);
    assert_eq!(kb.settings.lighting.wireless.idle_timeout_s, 300);
}

#[test]
fn factory_defaults_reset_the_entire_keyboard_and_can_be_discarded() {
    for board in keyboards::ALL {
        let mut s = State::new();
        s.connect_virtual(board);
        let factory = s.record().unwrap();
        let tables = s.ready().unwrap().tables.clone();
        for &field in keyboard_settings::Schema::for_board(board).fields() {
            let (lo, hi) = field.range();
            let value = field.get(&s.ready().unwrap().settings);
            s.set_setting(field, if value == lo { hi } else { lo });
        }
        s.set_keyscan(20);
        s.set_default_layer(2);
        s.set_key(0, 1, 6);
        s.set_key(9, 1, 5);
        s.begin_rename(9);
        s.ui.layer_name = rune::TextEdit::new("Custom");
        s.rename_layer();
        if board.features.lighting {
            s.set_mode(1);
            s.choose_color(1);
            s.ui.colour_editor.channel(0, 117);
            s.commit_color();
            s.paint_keys();
        }
        if board.features.multi {
            s.ui.selected = Some(1);
            s.ui.slot = 3;
            s.pick(7);
        }
        if board.features.macros {
            s.add_macro();
            s.add_steps(vec![macros::Step::Tap(5)]);
        }
        if board.features.chords {
            s.add_chord();
            s.toggle_chord_key(0);
            s.toggle_chord_key(1);
            s.set_chord_action(6);
        }
        s.select_layer(2);
        s.save();
        let custom = s.record().unwrap();
        assert_ne!(custom, factory);
        assert!(!s.ready().unwrap().dirty, "{}", board.name);
        for discard in [true, false] {
            s.restore_defaults();
            let kb = s.ready().unwrap();
            assert_eq!(kb.active_layer, Some(0));
            assert_eq!(kb.tables, tables, "{}", board.name);
            assert!(kb.dirty);
            assert_eq!(s.record().unwrap(), factory);
            assert_eq!(s.baseline.as_ref(), Some(&custom));
            s.reload();
            assert_eq!(s.record().unwrap(), factory);
            if discard {
                s.discard();
                s.reload();
                assert_eq!(s.record().unwrap(), custom);
            } else {
                s.save();
                assert_eq!(s.baseline.as_ref(), Some(&factory));
            }
            assert!(!s.ready().unwrap().dirty);
        }
    }
}

#[test]
fn restoring_defaults_requires_confirmation_on_large_and_small_screens() {
    for size in [(320., 568.), (844., 390.), (1360., 900.)] {
        let mut rt = sized(connected(), size);
        let initial = rt.state.record().unwrap();
        change(&mut rt, |s| s.set_key(0, 17, 4));
        click(&mut rt, "nav/Preferences");
        click(&mut rt, "prefs-tab/Backups");
        for cancel in [true, false] {
            click_visible(&mut rt, "backup-defaults");
            assert_eq!(rt.state.ready().unwrap().key(0, 17), 4);
            let [x, y, w, h] = rt.presented("defaults-confirm").unwrap().0;
            assert!(
                x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1,
                "{size:?}"
            );
            if cancel {
                click(&mut rt, "dialog-cancel");
                assert_eq!(rt.state.ready().unwrap().key(0, 17), 4);
                assert_eq!(rt.state.page, Page::Preferences);
            } else {
                click(&mut rt, "defaults-confirm");
            }
        }
        assert_eq!(rt.state.page, Page::Layout);
        assert_eq!(rt.state.record().unwrap(), initial);
        assert!(!rt.state.ready().unwrap().dirty);
        let Port::Sim(sim) = &rt.state.port else {
            panic!()
        };
        assert_eq!(sim.saves, 0);
    }
}

#[test]
fn incompatible_keyboard_tables_block_defaults_before_any_writes() {
    let mut s = connected();
    let before = s.record().unwrap();
    s.kb.as_mut().unwrap().device.tables[Table::Colors as usize] -= 2;
    assert!(s.factory_board().is_none());
    s.restore_defaults();
    assert_eq!(s.notice.as_ref().unwrap().0, Tone::Bad);
    assert_eq!(s.record().unwrap(), before);
    assert!(!s.ready().unwrap().dirty);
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
    s.begin_rename(3);
    s.ui.layer_name = rune::TextEdit::new("Games");
    s.rename_layer();
    s.set_mode(3);
    s.set_default_layer(2);
    s.set_keyscan(20);
    s.set_setting(Field::HoldTime, 321);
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
    assert_eq!(b.settings.tap_hold.hold_ms, 321);
    assert_eq!(b.key(0, 17), 4);
    assert_eq!(other.record().unwrap(), record);
    assert!(b.dirty);
}

#[test]
fn a_rejected_change_is_reported() {
    let mut s = connected();
    s.write(&config_protocol::Request::WriteMode { mode: 99 });
    let (tone, line) = s.notice.clone().unwrap();
    assert_eq!(tone, Tone::Bad);
    assert!(line.contains("OutOfRange"), "{line}");
    assert!(s.ready().is_some());
}

#[test]
fn disconnecting_returns_to_the_keyboard_manager() {
    let mut rt = runtime(connected());
    open_manager(&mut rt);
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
            s.add_chord();
            s.go(page);
            let rt = sized(s, size);
            assert_eq!(rt.find("workspace-dialog").is_some(), page != Page::Layout);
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
fn reload_skips_only_an_unchanged_record() {
    let mut s = connected();
    let requests = |s: &State| {
        let Port::Sim(sim) = &s.port else {
            unreachable!()
        };
        sim.served
    };
    let first = requests(&s);
    let baseline = s.record().unwrap();
    s.reload();
    assert_eq!(baseline, s.record().unwrap());
    let cached = requests(&s) - first;
    s.begin_rename(0);
    s.ui.layer_name = rune::TextEdit::new("Scratch");
    s.rename_layer();
    let changed = s.record().unwrap();
    assert_ne!(changed, baseline);
    let before = requests(&s);
    s.reload();
    assert_eq!(requests(&s) - before, cached + 1);
    assert_eq!(changed, s.record().unwrap());
    assert!(s.ready().unwrap().dirty);
}

#[test]
fn discard_changes_writes_the_loaded_settings_back() {
    let mut rt = runtime(connected());
    let before = rt.state.record().unwrap();
    assert!(rt.find("discard").is_some());
    click(&mut rt, "key/17");
    click(&mut rt, "pick/4");
    change(&mut rt, |s| {
        s.set_setting(Field::ChordWindow, 40);
        s.begin_rename(0);
        s.ui.layer_name = rune::TextEdit::new("Scratch");
        s.rename_layer();
    });
    assert_ne!(rt.state.record().unwrap(), before);
    assert!(rt.state.ready().unwrap().dirty);
    let Port::Sim(sim) = &rt.state.port else {
        unreachable!()
    };
    let before_requests = sim.served;
    let selected = rt.state.ui.selected;
    click(&mut rt, "discard");
    settle(&mut rt);
    let Port::Sim(sim) = &rt.state.port else {
        unreachable!()
    };
    assert_eq!(sim.served - before_requests, 4);
    assert_eq!(rt.state.ui.selected, selected);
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
    let mut s = without_factory_actions();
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
        Modifier::from_label("L Ctrl"),
        Some(("L", Modifier::Control))
    );
    assert_eq!(
        Modifier::from_label("Right Shift"),
        Some(("R", Modifier::Shift))
    );
    assert_eq!(
        Modifier::from_label("Right Alt"),
        Some(("R", Modifier::Alt))
    );
    let key = crate::platform::current().super_key();
    assert_eq!(Modifier::from_label(key.short), Some(("", Modifier::Os)));
    assert_eq!(Modifier::from_label("L SPACE"), None);
    assert_eq!(Modifier::from_label("Layer 1"), None);
    assert!(Os::Mac.icon(Modifier::Alt).is_some() && Os::Linux.icon(Modifier::Alt).is_none());
    assert!(Os::Mac.icon(Modifier::Control).is_none() && Os::Mac.icon(Modifier::Shift).is_none());
    for (os, short, name) in [
        (Os::Linux, "Super", "Super"),
        (Os::Windows, "Win", "Windows"),
        (Os::Mac, "Cmd", "Command"),
    ] {
        assert_eq!((os.super_key().short, os.super_key().name), (short, name));
        assert!(os.icon(Modifier::Os).is_none());
    }
}

#[test]
fn shifted_symbols_and_right_alt_keep_their_editable_key_codes() {
    let mut rt = runtime(connected());
    click(&mut rt, "key/17");
    click(&mut rt, "pick/30");
    click(&mut rt, "mod/Shift");
    assert_eq!(rt.state.picked(), Some(kc::SHIFT | 30));
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.legend(kb.key(0, 17)).label, "!");
    click(&mut rt, "action/1");
    click(&mut rt, "pick/230");
    let kb = rt.state.ready().unwrap();
    let code = kb.key(0, 17);
    assert_eq!(kb.legend(code).caption(), "R Alt");
    assert_eq!(kb.legend(code).label, "!");
    assert_eq!(kb.slots(code), [kc::SHIFT | 30, 230, 0, 0, 0]);
    click(&mut rt, "key/18");
    click(&mut rt, "pick/4");
    click(&mut rt, "mod/Right Alt");
    assert_eq!(device_words(&mut rt.state, Table::Keys, 19)[18], 0x0404);
}

#[test]
fn platform_shortcut_and_picker_keep_the_gui_key_codes() {
    let key = crate::platform::current().super_key();
    let mut rt = runtime(connected());
    click(&mut rt, "key/17");
    click(&mut rt, "pick/4");
    click(&mut rt, &format!("mod/{}", key.name));
    assert_eq!(
        device_words(&mut rt.state, Table::Keys, 18)[17],
        kc::GUI | 4
    );
    assert_eq!(kc::name(kc::GUI | 4), format!("{} + A", key.name));
    assert_eq!(kc::mods_prefix(kc::GUI), format!("{}+", key.short));
    click(&mut rt, &format!("mod/{}", key.name));
    for (usage, side) in [(227, "Left"), (231, "Right")] {
        click(&mut rt, &format!("pick/{usage}"));
        assert_eq!(device_words(&mut rt.state, Table::Keys, 18)[17], usage);
        assert_eq!(kc::name(usage), format!("{side} {}", key.name));
    }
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
fn small_pointer_movements_select_the_key_without_starting_a_swap() {
    let mut rt = runtime(connected());
    let (x, y) = rt.find("key/18").unwrap();
    let near = x + rune::drag_out::DRAG_THRESHOLD + 1.;
    rt.pointer_down(x, y);
    rt.pointer_move(near, y);
    settle(&mut rt);
    assert!(rt.state.ui.key_drag.is_none());
    rt.pointer_up(near, y);
    settle(&mut rt);
    assert_eq!(rt.state.ui.selected, Some(18));
    assert!(!rt.state.ready().unwrap().dirty);
}

#[test]
fn drag_preview_follows_the_pointer_without_committing_a_swap() {
    use crate::ui::{components::keyboard::Face, theme::Theme};

    let mut rt = runtime(connected());
    change(&mut rt, |s| s.show_layer(1));
    let (x, y) = rt.find("key/18").unwrap();
    let (tx, ty) = rt.find("key/2").unwrap();
    let kb = rt.state.ready().unwrap();
    let keys = kb.keys.clone();
    let colours = kb.tables[Table::Colors as usize].clone();
    rt.pointer_down(x, y);
    settle(&mut rt);
    assert!(rt.presented("drag-key").is_none());
    rt.pointer_move(tx, ty);
    settle(&mut rt);
    let [left, top, w, h] = rt.presented("drag-key").unwrap().0;
    assert!((left + w / 2. - tx).abs() < 1. && top + h < ty);
    assert!(rt.presented("swap-badge").is_some());
    assert!(rt.presented("drag-origin-layer").is_none());
    let kb = rt.state.ready().unwrap();
    let mut face = Face::default();
    let drag = rt.state.ui.key_drag.unwrap();
    drag.preview_swap(kb, &Theme::default().palette(true), 1, 18, &mut face);
    assert_eq!(face.legend, kb.legend(kb.key(1, 2)));
    assert_eq!(face.led, kb.led_color(1, 2));
    assert_eq!(kb.keys, keys);
    assert_eq!(kb.tables[Table::Colors as usize], colours);
    rt.pointer_move(680., 255.);
    settle(&mut rt);
    assert!(rt.presented("swap-badge").is_none());
    let [left, ..] = rt.presented("drag-key").unwrap().0;
    rt.pointer_move(698., 260.);
    settle(&mut rt);
    assert!((rt.presented("drag-key").unwrap().0[0] - left - 18.).abs() < 1.);
    rt.pointer_move(x, y);
    settle(&mut rt);
    assert!(rt.presented("swap-badge").is_none());
    rt.pointer_move(tx, ty);
    settle(&mut rt);
    press(&mut rt, rune::Key::Escape, Default::default());
    rt.pointer_up(tx, ty);
    settle(&mut rt);
    assert!(rt.state.ui.key_drag.is_none());
    assert!(rt.presented("drag-key").is_none());
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.keys, keys);
    assert_eq!(kb.tables[Table::Colors as usize], colours);
}

#[test]
fn dragging_thumb_keys_off_the_board_cancels_on_every_layout() {
    for board in keyboards::ALL {
        let mut s = State::new();
        s.connect_virtual(board);
        let mut rt = sized(s, (390., 720.));
        let thumb = board
            .keys
            .iter()
            .max_by(|a, b| a.r.abs().total_cmp(&b.r.abs()))
            .unwrap();
        let key = format!("key/{}", board.index(thumb));
        let (x, y) = rt.find(&key).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(382., 385.);
        settle(&mut rt);
        let [left, _, w, _] = rt.presented("drag-key").unwrap().0;
        assert!(left + w < 390.);
        assert!(rt.presented("swap-badge").is_none());
        rt.pointer_up(382., 385.);
        settle(&mut rt);
        assert!(rt.presented("drag-key").is_none());
        assert!(!rt.state.ready().unwrap().dirty);
        assert_eq!(rt.state.ui.selected, None);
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
fn follow_swaps_keys_and_colours_from_the_pressed_layer_to_the_drop_layer() {
    for (start_drag_first, target) in [(true, 2), (false, 2), (true, 18)] {
        let mut rt = runtime(connected());
        let source = 18;
        let layer = 1usize;
        change(&mut rt, |s| {
            s.set_key(0, 16, kc::LAYER_SHIFT + 1);
            s.set_key(0, source, 4);
            s.set_key(layer as u8, target, 5);
            s.choose_color(4);
            s.paint_key(source);
        });
        let kb = rt.state.ready().unwrap();
        let mut keys = kb.keys.clone();
        let mut colours = kb.tables[Table::Colors as usize].clone();
        let a = usize::from(kb.key_led(source).unwrap());
        let b = layer * kb.leds() + usize::from(kb.key_led(target).unwrap());
        assert_ne!(colours[a], colours[b]);
        keys.swap(source, layer * kb.positions() + target);
        colours.swap(a, b);

        let (x0, y0) = rt.find("key/18").unwrap();
        rt.pointer_down(x0, y0);
        if start_drag_first {
            rt.pointer_move(x0 + 24.0, y0);
            rt.pointer_move(x0, y0);
        }
        settle(&mut rt);
        assert!(rt.presented("swap-badge").is_none());
        change(&mut rt, |s| s.simulate_key(16));
        assert_eq!(rt.state.ui.layer, layer as u8);
        assert_eq!(rt.presented("swap-badge").is_some(), start_drag_first);
        let (x1, y1) = rt.find(&format!("key/{target}")).unwrap();
        rt.pointer_move(x1, y1);
        settle(&mut rt);
        assert!(rt.presented("drag-origin-layer").is_some());
        assert!(rt.presented("swap-badge").is_some());
        rt.pointer_up(x1, y1);
        settle(&mut rt);
        assert!(rt.state.ui.key_drag.is_none());
        assert!(rt.presented("drag-key").is_none());
        change(&mut rt, |s| s.simulate_key(16));
        assert_eq!(rt.state.ui.layer, 0);
        change(&mut rt, State::reload);
        let kb = rt.state.ready().unwrap();
        assert_eq!(kb.keys, keys);
        assert_eq!(kb.tables[Table::Colors as usize], colours);
    }
}

#[test]
fn every_outline_led_can_be_painted_independently() {
    let mut s = connected();
    s.open_colors();
    s.choose_color(6);
    let mut rt = runtime(s);
    let mut expected = device_table(&mut rt.state, Table::Colors, 178);
    for led in 70..176 {
        click(&mut rt, &format!("glow/{led}"));
        expected[led] = 6;
        assert_eq!(
            device_table(&mut rt.state, Table::Colors, 178),
            expected,
            "LED {led}"
        );
    }
}

fn replace_colour_field(rt: &mut Runtime<State>, key: &str, value: &str) {
    click(rt, key);
    press(
        rt,
        rune::Key::Command('a'),
        rune::Mods {
            cmd: true,
            ..Default::default()
        },
    );
    rt.paste(value);
    settle(rt);
}

#[test]
fn color_mode_paints_keys_strips_and_edits_the_palette() {
    let mut rt = runtime(connected());
    assert!(rt.find("colors").is_none());
    click(&mut rt, "picker-tab/Colors");
    assert!(rt.find("colors").is_some() && rt.find("pick/4").is_none());
    click(&mut rt, "color/6");
    assert_eq!(rt.state.ui.colour_editor.hex.text, "#ff00e800");
    click(&mut rt, "key/0");
    let kb = rt.state.ready().unwrap();
    assert_eq!((kb.led_entry(0, 0), kb.led_entry(0, 1)), (Some(6), Some(4)));
    assert!(kb.dirty && rt.state.ui.selected.is_none());
    assert_eq!(device_table(&mut rt.state, Table::Colors, 2), [6, 4]);

    click(&mut rt, "paint/strip/0");
    let colors = device_table(&mut rt.state, Table::Colors, 178);
    assert!(colors[70..123].iter().all(|&c| c == 6) && colors[123] == 4);
    click(&mut rt, "color/1");
    click(&mut rt, "paint/keys");
    let colors = device_table(&mut rt.state, Table::Colors, 356);
    assert!(colors[..70].iter().all(|&c| c == 1) && colors[70] == 6);
    assert_eq!(colors[178], 10, "other layers keep their colors");

    click(&mut rt, "glow/123");
    let colors = device_table(&mut rt.state, Table::Colors, 178);
    assert_eq!(colors[123..125], [1, 4], "one underglow LED painted");
    click(&mut rt, "paint/strip/2");
    let colors = device_table(&mut rt.state, Table::Colors, 178);
    assert_eq!(colors[175..], [4, 1, 1], "only the Neuron changed");
    click(&mut rt, "paint/strip/1");
    let colors = device_table(&mut rt.state, Table::Colors, 178);
    assert!(colors[123..176].iter().all(|&c| c == 1) && colors[122] == 6);

    assert!(rt.find("color-white").is_some());
    replace_colour_field(&mut rt, "color-hex", "#10203040");
    press(&mut rt, rune::Key::Enter, Default::default());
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

#[test]
fn rgbw_fields_preview_then_commit_on_blur_or_enter() {
    let mut rt = runtime(connected());
    click(&mut rt, "picker-tab/Colors");
    click(&mut rt, "color/2");
    assert_eq!(rt.state.ui.colour_editor.hex.text, "#000000ff");
    assert_eq!(
        crate::app::colour::preview(rt.state.ui.colour_editor.channels()),
        [255; 3]
    );
    replace_colour_field(&mut rt, "color-value/3", "80");
    assert_eq!(rt.state.ui.colour_editor.hex.text, "#00000050");
    assert_eq!(
        device_table(&mut rt.state, Table::Palette, 12)[8..],
        [0, 0, 0, 255]
    );
    click(&mut rt, "color-hex");
    assert_eq!(
        device_table(&mut rt.state, Table::Palette, 12)[8..],
        [0, 0, 0, 80]
    );
    replace_colour_field(&mut rt, "color-hex", "9438D4");
    press(&mut rt, rune::Key::Enter, Default::default());
    assert_eq!(rt.state.ui.colour_editor.hex.text, "#9438d450");
    assert_eq!(
        device_table(&mut rt.state, Table::Palette, 12)[8..],
        [148, 56, 212, 80]
    );
    assert_eq!(rt.state.ready().unwrap().shown(2), [228, 136, 255]);
    replace_colour_field(&mut rt, "color-value/0", "256");
    press(&mut rt, rune::Key::Enter, Default::default());
    assert_eq!(rt.state.ui.colour_editor.levels[0].text, "148");
    replace_colour_field(&mut rt, "color-value/1", "0");
    press(&mut rt, rune::Key::Escape, Default::default());
    assert_eq!(rt.state.ui.colour_editor.hex.text, "#9438d450");
    assert_eq!(
        device_table(&mut rt.state, Table::Palette, 12)[8..],
        [148, 56, 212, 80]
    );
}

#[test]
fn rgb_keyboards_exclude_white_and_reject_rgbw_codes() {
    for board in [&keyboards::ZSA_VOYAGER, &keyboards::ZSA_MOONLANDER] {
        let mut s = State::new();
        s.connect_virtual(board);
        let mut rt = runtime(s);
        click(&mut rt, "picker-tab/Colors");
        assert!(rt.find("color-white").is_none() && rt.find("color-value/3").is_none());
        assert!(rt.find("paint/strip/0").is_none());
        let [left, _, width, _] = rt.presented("paint/keys").unwrap().0;
        let [last, _, size, _] = rt.presented("color/15").unwrap().0;
        assert!((left + width - last - size).abs() <= 1.);
        let before = device_table(&mut rt.state, Table::Palette, 4);
        replace_colour_field(&mut rt, "color-hex", "#112233ff");
        press(&mut rt, rune::Key::Enter, Default::default());
        assert_eq!(device_table(&mut rt.state, Table::Palette, 4), before);
        replace_colour_field(&mut rt, "color-value/1", "37");
        click(&mut rt, "color-hex");
        assert_eq!(device_table(&mut rt.state, Table::Palette, 4)[1], 37);
        replace_colour_field(&mut rt, "color-hex", "#112233");
        press(&mut rt, rune::Key::Enter, Default::default());
        assert_eq!(rt.state.ui.colour_editor.hex.text, "#112233");
        assert_eq!(
            device_table(&mut rt.state, Table::Palette, 4),
            [17, 34, 51, 0]
        );
    }
}

#[test]
fn hsl_changes_rgb_independently_of_white() {
    let mut rt = runtime(connected());
    click(&mut rt, "picker-tab/Colors");
    click(&mut rt, "color-hsl");
    assert!(rt.find("color-red").is_none() && rt.find("color-hue").is_some());
    assert!(!rt.state.ready().unwrap().dirty);
    for (field, value) in [(0, "240"), (1, "100"), (2, "50"), (3, "21")] {
        replace_colour_field(&mut rt, &format!("color-value/{field}"), value);
        press(&mut rt, rune::Key::Enter, Default::default());
    }
    assert_eq!(rt.state.ui.colour_editor.hex.text, "#0000ff15");
    assert_eq!(
        device_table(&mut rt.state, Table::Palette, 4),
        [0, 0, 255, 21]
    );
    replace_colour_field(&mut rt, "color-value/2", "101");
    press(&mut rt, rune::Key::Enter, Default::default());
    assert_eq!(rt.state.ui.colour_editor.values(), [240, 100, 50, 21]);
    click(&mut rt, "color/3");
    assert_eq!(rt.state.ui.colour_editor.values(), [66, 100, 50, 0]);
    let before = rt.state.record().unwrap();
    click(&mut rt, "color-rgb");
    assert_eq!(rt.state.ui.colour_editor.values(), [231, 255, 0, 0]);
    assert_eq!(rt.state.record().unwrap(), before);
}

#[test]
fn channel_sliders_paint_the_keyboard_and_device_during_the_drag() {
    let mut rt = runtime(connected());
    click(&mut rt, "picker-tab/Colors");
    click(&mut rt, "color/15");
    click(&mut rt, "key/0");
    let saved = rt.state.baseline.clone();
    let mut expected = [0; 4];
    for (i, key) in ["color-red", "color-green", "color-blue", "color-white"]
        .into_iter()
        .enumerate()
    {
        let [x, y, w, h] = rt.presented(key).unwrap().0;
        rt.pointer_down(x + w * 0.25, y + h / 2.);
        rt.pointer_move(x + w * 0.5, y + h / 2.);
        settle(&mut rt);
        assert_eq!(rt.state.ui.colour_editor.levels[i].text, "128");
        expected[i] = 128;
        assert_eq!(
            rt.state.ready().unwrap().led_color(0, 0),
            Some(crate::app::colour::preview(expected))
        );
        assert_eq!(
            device_table(&mut rt.state, Table::Palette, 64)[60..],
            expected
        );
        rt.pointer_up(x + w, y + h / 2.);
        settle(&mut rt);
        expected[i] = 255;
        assert_eq!(
            device_table(&mut rt.state, Table::Palette, 64)[60..],
            expected
        );
    }
    assert_eq!(rt.state.ui.colour_editor.hex.text, "#ffffffff");
    assert_eq!(rt.state.baseline, saved);
}

#[test]
fn escape_restores_live_colour_drags_in_both_views() {
    let mut rt = runtime(connected());
    click(&mut rt, "picker-tab/Colors");
    click(&mut rt, "color/1");
    click(&mut rt, "color-hsl");
    let original = device_table(&mut rt.state, Table::Palette, 8);
    let levels = rt.state.ui.colour_editor.values();
    for id in [
        "color-hue",
        "color-lightness",
        "color-white",
        "color-picker",
    ] {
        let [x, y, w, h] = rt.presented(id).unwrap().0;
        rt.pointer_down(x + w * 0.25, y + h / 2.);
        rt.pointer_move(x + w * 0.7, y + h / 2.);
        settle(&mut rt);
        let current = rt.state.ui.colour_editor.channels();
        assert_ne!(original[4..], current, "{id}");
        assert_eq!(device_table(&mut rt.state, Table::Palette, 8)[4..], current);
        assert_eq!(
            rt.state.ready().unwrap().shown(1),
            crate::app::colour::preview(current)
        );
        press(&mut rt, rune::Key::Escape, Default::default());
        rt.pointer_up(x + w * 0.7, y + h / 2.);
        settle(&mut rt);
        assert_eq!(
            device_table(&mut rt.state, Table::Palette, 8),
            original,
            "{id}"
        );
        assert_eq!(rt.state.ui.colour_editor.values(), levels);
        assert!(!rt.state.ready().unwrap().dirty);
    }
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

    assert_eq!(rt.state.flash, crate::app::Flash::Confirm);
    assert!(rt.find("firmware-hosted").is_none());
    assert!(rt.find("firmware-choose").is_none());
    click(&mut rt, "firmware-cancel");
    assert_eq!(rt.state.flash, crate::app::Flash::Idle);
    assert!(rt.state.firmware.is_none());
    assert!(rt.find("firmware-choose").is_some());
    change(&mut rt, |s| {
        s.take_firmware("defy.bin".into(), Ok(firmware_image(9000)))
    });
    click(&mut rt, "firmware-confirm");
    assert_eq!(rt.state.flash, crate::app::Flash::Done);
    assert_eq!(rt.state.page, Page::Firmware);
    assert!(rt.state.ready().is_some() && rt.find("flash-done").is_some());
    assert!(rt.find("firmware-choose").is_none());
    click(&mut rt, "flash-back");
    assert_eq!(rt.state.page, Page::Layout);
    change(&mut rt, |s| s.go(Page::Firmware));
    assert!(rt.find("firmware-choose").is_some());
}

fn scanner_image() -> Vec<u8> {
    use neuron_loader::crc32;
    let mut program = vec![0x22; 0xc000 - 300];
    program[0x100..0x104].copy_from_slice(&0x2004_0000u32.to_le_bytes());
    program[0x104..0x108].copy_from_slice(&0x1000_6201u32.to_le_bytes());
    let len = program.len() as u32;
    let mut words = [1, 28, 0, 0x6000, len, crc32(&program), 0x10000];
    let bytes = |words: [u32; 7]| words.map(u32::to_le_bytes).concat();
    words[2] = crc32(&bytes(words));
    let mut image = bytes(words);
    image.resize(4096, 0);
    image.extend(program);
    image.resize(image.len().next_multiple_of(256), 0);
    image
}

#[test]
fn a_neuron_update_offers_both_halves_and_a_halves_file_updates_them_alone() {
    use crate::app::Flash;
    let mut rt = runtime(connected());
    click(&mut rt, "nav/Firmware");
    change(&mut rt, |s| {
        s.take_firmware("defy.bin".into(), Ok(firmware_image(9000)));
        s.next_halves = Some(std::sync::Arc::new(scanner_image()));
    });
    assert!(!rt.state.updating_halves());
    click(&mut rt, "firmware-confirm");
    assert_eq!(rt.state.flash, Flash::Confirm);
    assert!(rt.state.updating_halves() && rt.state.next_halves.is_none());
    click(&mut rt, "firmware-confirm");
    assert_eq!(rt.state.flash, Flash::Done);

    click(&mut rt, "flash-back");
    change(&mut rt, |s| {
        s.go(Page::Firmware);
        s.take_firmware("halves.bin".into(), Ok(scanner_image()));
    });
    assert!(rt.state.updating_halves());
    click(&mut rt, "firmware-confirm");
    assert_eq!(rt.state.flash, Flash::Done);
}

#[test]
fn losing_a_defy_during_confirmation_releases_the_firmware_dialog() {
    use crate::app::Flash;
    let mut s = connected();
    s.go(Page::Firmware);
    s.flash = Flash::Confirm;
    s.disconnected("Unplugged");
    assert_eq!(s.flash, Flash::Idle);
    let mut s = connected();
    s.go(Page::Firmware);
    s.flash = Flash::Key;
    s.disconnected("Unplugged");
    assert!(matches!(s.flash, Flash::Failed(_)));
    assert!(!s.flash.busy());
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
fn shared_actions_match_the_hardware_and_media_aliases_have_one_tile() {
    for board in keyboards::ALL {
        let mut state = State::new();
        state.connect_virtual(board);
        let mut rt = sized(state, (1500., 1800.));
        click(&mut rt, "picker-tab/Media");
        assert!(rt.find("pick/code/23785").is_some());
        assert!(rt.find("pick/code/18665").is_none());
        assert_eq!(kc::decode(0x48e9), kc::decode(23785));
        for special in kc::LED.iter().chain(kc::AUDIO) {
            let available = if kc::AUDIO.contains(special) {
                board.features.audio
            } else {
                board.features.lighting
            };
            assert_eq!(
                rt.find(&format!("pick/code/{}", special.code)).is_some(),
                available
            );
        }
    }
}

#[test]
fn picker_actions_keep_readable_equal_columns_even_in_sparse_groups() {
    use crate::ui::components::picker::PickerTab;
    for width in [320., 412., 760., 1024., 1280., 1360., 2080.] {
        let mut rt = sized(connected(), (width, 768.));
        let mut column = None;
        for (tab, groups) in [
            (PickerTab::Media, &[kc::MEDIA, kc::LED, kc::SYSTEM][..]),
            (
                PickerTab::Mouse,
                &[kc::MOUSE_BUTTONS, kc::MOUSE_MOVE, kc::MOUSE_WHEEL][..],
            ),
            (PickerTab::Wireless, &[kc::BATTERY, kc::WIRELESS][..]),
        ] {
            change(&mut rt, |s| s.ui.picker = tab);
            let [left, top, panel, height] = rt.presented("picker-content").unwrap().0;
            for action in groups.iter().copied().flatten() {
                let key = format!("pick/code/{}", action.code);
                let [x, y, w, h] = rt.presented(&key).unwrap().0;
                let min = if width < 500. { 104. } else { 140. };
                assert!((min..=300.).contains(&w), "{width} {key} {w}");
                assert!((w - *column.get_or_insert(w)).abs() <= 1., "{width} {key}");
                assert!(x >= left && x + w <= left + panel, "{width} {key}");
                if width >= 1280. {
                    assert!(y >= top && y + h <= top + height, "{width} {key}");
                }
            }
        }
    }
}

#[test]
fn layer_actions_wrap_inside_the_picker_and_chord_editor() {
    for width in [320., 760., 900., 1024., 1360.] {
        let mut rt = sized(connected(), (width, 1600.));
        let check = |rt: &Runtime<State>, key: &str| {
            let [left, _, panel, _] = rt.presented("picker-content").unwrap().0;
            let [x, _, w, _] = rt.presented(key).unwrap().0;
            assert!(x >= left && x + w <= left + panel, "{width} {key}");
        };
        change(&mut rt, |s| {
            s.ui.picker = crate::ui::components::picker::PickerTab::Layers
        });
        for code in [kc::LAYER_SHIFT + 9, kc::LAYER_LOCK + 9, kc::CAPS_WORD] {
            check(&rt, &format!("pick/code/{code}"));
        }
        change(&mut rt, |s| {
            s.open_chords();
            s.add_chord();
        });
        check(&rt, "chord-layer/9");
    }
}

#[test]
fn flash_is_a_key_assignment_on_each_keyboard() {
    use hid_reports::names::BOOTLOADER;
    for board in keyboards::ALL {
        let mut state = State::new();
        state.connect_virtual(board);
        let mut rt = sized(state, (1500., 1100.));
        let pos = board.index(&board.keys[1]);
        click(&mut rt, &format!("key/{pos}"));
        click(&mut rt, "picker-tab/Media");
        click(&mut rt, &format!("pick/code/{BOOTLOADER}"));
        assert_eq!(rt.state.ready().unwrap().key(0, pos), BOOTLOADER);
        assert_eq!(kc::describe(BOOTLOADER).label, "Flash");
        assert_eq!(rt.state.flash, crate::app::Flash::Idle);
        rt.state.reload();
        assert_eq!(rt.state.ready().unwrap().key(0, pos), BOOTLOADER);
        if board.vendor == "zsa" && matches!(board.model, "voyager" | "moonlander") {
            assert_eq!(
                board.layers[2].keys[usize::from(board.columns) - 1],
                BOOTLOADER
            );
        }
    }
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
fn corne_mini_previews_the_keyboard_hoarders_zmk_layout() {
    let mut rt = runtime(State::new());
    click(&mut rt, "add-virtual");
    choose_virtual(&mut rt, &keyboards::FOOSTAN_CORNE_MINI);
    let kb = rt.state.ready().unwrap();
    let board = kb.layout.unwrap();
    assert_eq!((board.keys.len(), board.leds), (36, 0));
    assert_eq!(
        &kb.layer_names[..5],
        ["Base", "NavNum", "Symbols", "System", "Extra"]
    );
    for (layer, factory) in board.layers.iter().enumerate() {
        for (pos, &code) in factory.keys.iter().enumerate() {
            assert_eq!(kb.key(layer as u8, pos), code);
            assert!(!matches!(kc::decode(code), kc::Action::Unknown(_)));
        }
    }
    for (layer, pos, name) in [
        (0, 1, "Q"),
        (0, 10, "P"),
        (0, 14, "S/LShift"),
        (0, 21, "L/RShift"),
        (0, 22, "Semicolon/RGui"),
        (0, 39, "LGui"),
        (0, 40, "Momentary(2)"),
        (0, 41, "Space"),
        (0, 42, "Enter"),
        (0, 43, "Tab/Momentary(3)"),
        (0, 44, "Backspace"),
        (1, 1, "Esc"),
        (1, 19, "4/RCtrl"),
        (2, 1, "Shift+1"),
        (2, 34, "Shift+Backslash"),
        (3, 34, "Bootloader"),
        (4, 19, "LeftClick"),
    ] {
        assert_eq!(kb.key(layer, pos), hid_reports::names::code(name).unwrap());
    }
    assert_eq!(kb.key(3, 17), 0xf014);
    for pos in 0..48 {
        let visible = if pos < 36 {
            (1..=10).contains(&(pos % 12))
        } else {
            (39..=44).contains(&pos)
        };
        assert_eq!(
            rt.find(&format!("key/{pos}")).is_some(),
            visible,
            "key {pos}"
        );
    }
}

#[test]
fn corne_middle_thumbs_reach_system_in_either_order() {
    let mut state = State::new();
    state.connect_virtual(&keyboards::FOOSTAN_CORNE_MINI);
    for (key, layer) in [
        (40, 1),
        (43, 3),
        (43, 1),
        (40, 0),
        (43, 2),
        (40, 3),
        (40, 2),
        (43, 0),
    ] {
        state.simulate_key(key);
        assert_eq!(state.ui.layer, layer);
    }
}

#[test]
fn moonlander_preserves_oryx_keys_and_switches_layers() {
    let mut state = State::new();
    state.connect_virtual(&keyboards::ZSA_MOONLANDER);
    let board = &keyboards::ZSA_MOONLANDER;
    let kb = state.ready().unwrap();
    assert_eq!((board.keys.len(), board.leds), (72, 72));
    assert_eq!(&kb.layer_names[..3], ["Main", "Sym+Num", "Brd+Sys"]);
    for (layer, factory) in board.layers.iter().enumerate() {
        for key in board.keys {
            let id = key.led.unwrap();
            let pos = board.index(key);
            let entry = factory.colors[usize::from(id)];
            assert_eq!(kb.led_entry(layer as u8, id), Some(entry));
            let code = kb.key(layer as u8, pos);
            assert_eq!(code, factory.keys[pos]);
            assert!(
                !matches!(kc::decode(code), kc::Action::Unknown(_)),
                "layer {layer}, key {id}"
            );
        }
    }
    let position = |id| board.index(board.keys.iter().find(|k| k.led == Some(id)).unwrap());
    let colour = |layer, id| kb.led_color(layer, position(id));
    assert_eq!(colour(0, 8), Some([144, 19, 254]));
    assert_eq!(colour(0, 1), Some([0, 255, 0]));
    assert_eq!(colour(0, 14), Some([0, 0, 255]));
    assert_eq!(colour(0, 59), Some([255, 123, 0]));
    assert_eq!(colour(1, 6), None);
    assert_eq!(colour(1, 44), Some([255, 255, 0]));
    assert_eq!(colour(2, 42), Some([201, 0, 0]));
    assert_eq!(colour(2, 56), Some([0, 255, 255]));
    let key = |layer, id| kb.key(layer, position(id));
    assert_eq!(key(0, 32), kc::tap_hold_modifier(2, 101));
    assert_eq!(key(0, 68), kc::tap_hold_modifier(0, 41));
    assert_eq!(key(0, 66), kc::tap_hold_modifier(4, 48));
    assert_eq!(key(1, 55), 87);
    assert_eq!(key(2, 71), 0x4a24);
    for (enter, exit) in [(13, 13), (43, 43), (13, 43), (43, 13)] {
        for (id, layer) in [(enter, 1), (exit, 0)] {
            state.simulate_key(position(id));
            assert_eq!(state.ui.layer, layer, "press toggle {id}");
            state.simulate_key(position(id));
            assert_eq!(state.ui.layer, layer, "release toggle {id}");
        }
    }
    for (id, layer) in [(27, 1), (27, 0), (55, 2), (55, 0), (67, 1), (67, 0)] {
        state.simulate_key(position(id));
        assert_eq!(state.ui.layer, layer);
    }
}

#[test]
fn restoring_voyager_preserves_another_keys_custom_multi_action() {
    let mut s = State::new();
    s.connect_virtual(&keyboards::ZSA_VOYAGER);
    s.set_key(1, 1, kc::MULTI_ACTION);
    s.ui.selected = Some(0);
    s.select_slot(1);
    s.set_slot(5);
    s.restore_factory_layer();
    let kb = s.ready().unwrap();
    assert_eq!(kb.key(1, 1), kc::MULTI_ACTION);
    assert_eq!(kb.multi_actions[0], [0x2e, 5, 1, 1, 1]);
    assert_eq!(kb.key(0, 0), kc::MULTI_ACTION + 1);
    assert_eq!(kb.multi_actions[1], [0x2e, 0x29, 1, 1, 1]);
    s.restore_factory_layer();
    assert_eq!(s.ready().unwrap().multi_actions.len(), 2);
}

#[test]
fn a_virtual_voyager_loads_its_factory_layers() {
    let mut s = State::new();
    s.connect_virtual(&keyboards::ZSA_VOYAGER);
    let mut rt = runtime(s);
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.layout.unwrap().name, "ZSA Voyager");
    let moonlander = keyboards::ZSA_MOONLANDER;
    for (layer, position, entry) in [
        (0, 1, 9),
        (0, 13, 11),
        (0, 34, 12),
        (0, 52, 14),
        (1, 1, 11),
        (1, 15, 8),
        (1, 18, 9),
        (2, 0, 14),
        (2, 14, 6),
        (2, 18, 13),
    ] {
        let [r, g, b, _] = moonlander.palette[entry];
        assert_eq!(kb.led_color(layer, position), Some([r, g, b]));
    }
    assert_eq!(kb.led_color(2, 6), None);
    assert_eq!(kb.positions(), 60);
    assert_eq!(kb.keys[..60], *keyboards::ZSA_VOYAGER.layers[0].keys);
    assert_eq!(kb.key(0, 0), kc::MULTI_ACTION);
    assert_eq!(kb.multi_actions, [[0x2e, 0x29, 1, 1, 1]]);
    assert_eq!(
        kb.keys[120..126],
        [0x4302, 0xf005, 0x4300, 0xf006, 0xf003, 0xf004]
    );
    assert_eq!(kb.keys[159..162], [0xf000, 0xf001, 0xf002]);
    assert_eq!(kb.keys[60..120], *keyboards::ZSA_VOYAGER.layers[1].keys);
    assert_eq!(kb.keys[52], 51218 + 0x100 + 0x28);
    rt.state.go(Page::Layout);
    settle(&mut rt);
}

#[test]
fn virtual_zsa_backups_restore_keys_and_colours() {
    for (board, sizes) in [
        (&keyboards::ZSA_VOYAGER, (1200, 520)),
        (&keyboards::ZSA_MOONLANDER, (1600, 720)),
    ] {
        let mut s = State::new();
        s.connect_virtual(board);
        let kb = s.ready().unwrap();
        assert_eq!((kb.device.tables[0], kb.device.tables[5]), sizes);
        let last = kb.keys.len() - 1;
        let before = (kb.keys.clone(), kb.tables.clone());
        let record = s.record().unwrap();
        let same = |s: &State| {
            let kb = s.ready().unwrap();
            kb.keys == before.0 && kb.tables == before.1
        };
        for restore in [false, true] {
            for (key, code) in [(0, 5), (last, 6)] {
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
}

#[test]
fn manager_centres_the_list_and_switches_to_the_virtual_chooser() {
    for width in [320., 412., 1024., 1904.] {
        let mut state = State::new();
        state.scanned(vec![crate::device::Found {
            name: "Dygma Defy".into(),
            path: "/dev/hidraw9".into(),
            id: Some((
                keyboards::DYGMA_DEFY.usb_vendor,
                keyboards::DYGMA_DEFY.usb_product,
            )),
        }]);
        let mut rt = sized(state, (width, 700.));
        let [x, _, w, _] = rt.presented("connect-found/0").unwrap().0;
        assert!((x + w / 2. - width / 2.).abs() < 1. && w <= 960.);
        assert!(rt.find("virtual/dygma/defy").is_none());
        click(&mut rt, "add-virtual");
        assert!(rt.find("connect-found/0").is_none());
        for board in keyboards::ALL {
            assert!(rt.find(&format!("brand/{}", board.vendor)).is_some());
        }
        let last = keyboards::ALL.last().unwrap();
        choose_virtual(&mut rt, last);
        assert_eq!(rt.state.page, Page::Layout);
        assert_eq!(rt.state.ready().unwrap().layout, Some(last));
    }
}

#[test]
fn virtual_search_matches_brand_and_model_and_resets() {
    let mut rt = runtime(State::new());
    click(&mut rt, "add-virtual");
    click(&mut rt, "virtual-search");
    rt.paste("zSa");
    settle(&mut rt);
    assert!(rt.find("virtual/zsa/voyager").is_some());
    assert!(rt.find("virtual/zsa/moonlander").is_some());
    assert!(rt.find("virtual/dygma/defy").is_none());
    rt.paste(" moon");
    settle(&mut rt);
    assert!(rt.find("virtual/zsa/voyager").is_none());
    assert!(rt.find("virtual/zsa/moonlander").is_some());
    rt.paste("xyz");
    settle(&mut rt);
    assert!(rt.find("virtual-empty").is_some());
    click(&mut rt, "virtual-back");
    click(&mut rt, "add-virtual");
    assert!(rt.find("brand/foostan").is_some());
    click(&mut rt, "virtual-search");
    rt.paste("corne");
    settle(&mut rt);
    click(&mut rt, "virtual/foostan/corne-mini");
    assert_eq!(
        rt.state.ready().unwrap().layout,
        Some(&keyboards::FOOSTAN_CORNE_MINI)
    );
}

#[test]
fn hotplug_keeps_virtual_selection_and_open_sessions_intact() {
    let mut rt = runtime(State::new());
    let found = crate::device::Found {
        name: "Dygma Defy".into(),
        path: "/dev/hidraw9".into(),
        id: None,
    };
    click(&mut rt, "add-virtual");
    change(&mut rt, |s| s.discovery_changed(vec![found.clone()], true));
    assert!(rt.find("brand/dygma").is_some());
    click(&mut rt, "virtual-back");
    assert!(rt.find("connect-found/0").is_some());
    change(&mut rt, |s| s.discovery_changed(vec![], false));
    assert!(rt.find("connect-found/0").is_none());
    change(&mut rt, State::connect_demo);
    change(&mut rt, |s| s.discovery_changed(vec![found], true));
    assert!(matches!(rt.state.port, Port::Sim(_)));
    assert_eq!(rt.state.page, Page::Layout);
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
        s.connect_single();
    });
    assert!(!rt.state.port.is_open());
    assert!(rt.find("connect-found/0").is_some() && rt.find("connect-found/1").is_some());
    change(&mut rt, |s| s.scanned(Vec::new()));
    assert!(matches!(rt.state.link, Link::Idle));
    assert!(rt.find("keyboard-empty").is_some());
    assert!(rt.find("connect-found/0").is_none());
}

#[test]
fn a_notice_counts_down_unless_the_pointer_is_on_it() {
    let mut s = State::new();
    s.notify(Tone::Good, "Saved");
    assert_eq!(s.notice_tick(10.0), (true, Some(14.0)));
    assert_eq!(s.notice_tick(11.0), (true, Some(14.0)));
    assert_eq!(s.notice_clock.remaining, 0.75);
    s.notice_clock.hover = true;
    assert_eq!(s.notice_tick(12.0), (true, None), "the bar fills again");
    assert_eq!(s.notice_tick(30.0), (false, None), "held while hovered");
    s.notice_clock.hover = false;
    assert_eq!(s.notice_tick(31.0), (true, Some(35.0)));
    assert!(s.notice_tick(34.9).0);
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
    let before = (rt.find("expand").unwrap(), rt.find("layer-select").unwrap());
    click(&mut rt, "layer-select");
    assert!(rt.find("menu").is_some());
    assert_eq!(rt.find("expand").unwrap(), before.0);
    assert_eq!(rt.find("layer-select").unwrap(), before.1);
}

#[test]
fn the_notice_bar_runs_down_waits_under_the_pointer_and_the_card_then_goes() {
    let mut rt = runtime(connected());
    rt.update(|s, _| s.notify(Tone::Good, "Saved"));
    let centre = |rt: &Runtime<State>| rt.find("notice-bar").unwrap().0;
    rt.frame(0.1);
    let full = centre(&rt);
    rt.frame(2.0);
    let half = centre(&rt);
    assert!((full - half - 95.0).abs() < 1.0, "{full} {half}");
    rt.frame(1.9);
    assert!(centre(&rt) < half && rt.state.notice.is_some());

    let (x, y) = rt.find("notice").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.3);
    assert!(rt.state.notice_clock.hover);
    assert_eq!(centre(&rt), full);
    rt.frame(26.0);
    assert!(rt.state.notice.is_some(), "held while the pointer is on it");
    rt.pointer_move(5.0, 5.0);
    rt.frame(1.0);
    assert!(rt.state.notice.is_some(), "counts again from the start");
    rt.frame(5.0);
    assert!(rt.state.notice.is_none() && rt.find("notice").is_none());
}

#[test]
fn battery_events_update_the_defy_without_reading_again() {
    let mut rt = runtime(connected());
    let Port::Sim(sim) = &rt.state.port else {
        unreachable!()
    };
    let before = sim.served;
    let reading = protocol::Battery {
        connected: true,
        level: Some(53),
        status: Some(1),
    };
    change(&mut rt, |s| {
        s.device_event(protocol::Event::Battery([reading; 2]))
    });
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.battery_sides().unwrap()[1].level, Some(53));
    assert!(!kb.dirty);
    let Port::Sim(sim) = &rt.state.port else {
        unreachable!()
    };
    assert_eq!(sim.served, before);
    click(&mut rt, "picker-tab/Wireless");
    assert!(rt.find("pick/code/54108").is_some());
    assert!(rt.find("pick/code/54109").is_some());
    for code in 54111..=54114 {
        assert!(rt.find(&format!("pick/code/{code}")).is_none());
    }
    click(&mut rt, "nav/Preferences");
    click(&mut rt, "prefs-tab/Battery");
    assert!(rt.find("battery-refresh").is_none());
    assert!(rt.find("battery/0").is_some() && rt.find("battery/1").is_some());
    assert!(rt.find("side/Left half").is_some() && rt.find("side/Right half").is_some());
}

#[test]
fn voyager_never_requests_or_displays_batteries() {
    let mut s = State::new();
    s.connect_virtual(&keyboards::ZSA_VOYAGER);
    s.device_event(protocol::Event::Battery(
        [protocol::Battery {
            connected: true,
            level: Some(45),
            status: None,
        }; 2],
    ));
    assert!(s.ready().unwrap().sides.is_none());
    let mut rt = runtime(s);
    assert!(rt.find("link-status").is_some());
    assert!(rt.find("picker-tab/Wireless").is_none());
    click(&mut rt, "nav/Preferences");
    assert!(rt.find("prefs-tab/Battery").is_none());
    assert!(rt.find("battery-refresh").is_none());
    click(&mut rt, "prefs-tab/Lighting");
    assert!(
        rt.find("setting/lighting.wireless.key_brightness")
            .is_none()
    );
    assert!(
        rt.find("setting/lighting.wired.underglow_brightness")
            .is_none()
    );
    assert!(rt.find("setting/lighting.wired.key_brightness").is_some());
}

#[test]
fn a_required_battery_subscription_cannot_be_rejected_silently() {
    const MISMATCH: keyboards::Keyboard = keyboards::Keyboard {
        features: keyboards::Features {
            battery: false,
            ..keyboards::DYGMA_DEFY.features
        },
        ..keyboards::DYGMA_DEFY
    };
    let mut state = State::new();
    state.connect_virtual(&MISMATCH);
    assert!(matches!(state.link, Link::Failed(ref reason) if reason.contains("Unsupported")));
    assert!(state.ready().is_none());
    assert_eq!(state.pending, 0);
}

#[test]
fn a_radio_does_not_imply_a_battery() {
    const RADIO: keyboards::Keyboard = keyboards::Keyboard {
        features: keyboards::Features {
            battery: false,
            ..keyboards::DYGMA_DEFY.features
        },
        ..keyboards::DYGMA_DEFY
    };
    let mut state = connected();
    state.kb.as_mut().unwrap().layout = Some(&RADIO);
    let mut rt = runtime(state);
    assert!(rt.find("link-status").is_some());
    click(&mut rt, "picker-tab/Wireless");
    assert!(rt.find("pick/code/54108").is_none());
    assert!(rt.find("pick/code/54109").is_some());
    click(&mut rt, "nav/Preferences");
    click(&mut rt, "prefs-tab/Radio");
    assert!(rt.find("battery-refresh").is_none());
    assert!(rt.find("setting/power.battery_saving_mode").is_none());
    assert!(rt.find("setting/rf.transmit_power/2").is_some());
}

#[test]
fn single_battery_uses_one_unlabelled_percentage_and_one_card() {
    const SINGLE: keyboards::Keyboard = keyboards::Keyboard {
        features: keyboards::Features {
            split: false,
            ..keyboards::DYGMA_DEFY.features
        },
        ..keyboards::DYGMA_DEFY
    };
    let mut state = connected();
    state.kb.as_mut().unwrap().layout = Some(&SINGLE);
    let mut rt = sized(state, (1360.0, 2000.0));
    let readings = rt.state.ready().unwrap().battery_sides().unwrap();
    assert_eq!(readings.len(), 1);
    assert_eq!(readings[0].level, Some(86));
    let first = protocol::Battery {
        connected: true,
        level: Some(39),
        status: None,
    };
    change(&mut rt, |s| {
        s.device_event(protocol::Event::Battery([
            first,
            protocol::Battery {
                level: Some(99),
                ..first
            },
        ]))
    });
    assert_eq!(
        rt.state.ready().unwrap().battery_sides().unwrap()[0].level,
        Some(39)
    );
    assert!(rt.find("battery/0").is_some() && rt.find("battery/1").is_none());
    click(&mut rt, "nav/Preferences");
    click(&mut rt, "prefs-tab/Battery");
    let check_card = |rt: &Runtime<State>| {
        assert!(rt.find("side/Keyboard").is_some());
        assert!(rt.find("side/Left half").is_none() && rt.find("side/Right half").is_none());
        assert!(rt.find("battery-refresh").is_none());
    };
    check_card(&rt);
    click(&mut rt, "nav/Layout");
    open_manager(&mut rt);
    check_card(&rt);
}

#[test]
fn dismissing_a_notice_above_a_modal_keeps_the_dialog_open() {
    let mut rt = runtime(connected());
    click(&mut rt, "layer-select");
    click(&mut rt, "layer-clear/1");
    change(&mut rt, |s| s.notify(Tone::Bad, "Try again"));
    click(&mut rt, "notice-dismiss");
    assert!(rt.state.notice.is_none());
    assert!(rt.find("clear/none").is_some());
}

#[test]
fn the_layer_menu_keeps_unnamed_edits_and_the_active_layer_visible() {
    let mut s = connected();
    s.set_key(4, 17, 4);
    s.show_layer(6);
    s.choose_color(3);
    s.paint_led(0);
    s.select_layer(8);
    let mut rt = runtime(s);
    click(&mut rt, "layer-select");
    for layer in 0..10 {
        assert_eq!(
            rt.find(&format!("layer/{layer}")).is_some(),
            matches!(layer, 0..=2 | 4 | 6 | 8),
            "layer {layer}"
        );
    }
}

#[test]
fn short_layer_menus_have_even_insets_and_aligned_actions() {
    for size in [(320., 640.), (768., 1024.), (1360., 900.)] {
        let mut rt = sized(connected(), size);
        click(&mut rt, "layer-select");
        let [x, y, width, height] = rt.presented("menu").unwrap().0;
        let [left, top, _, _] = rt.presented("layer/0").unwrap().0;
        let [right, _, w, _] = rt.presented("layer-clear/0").unwrap().0;
        let [_, bottom, _, h] = rt.presented("show-unused-layers").unwrap().0;
        assert_eq!(left - x, x + width - right - w, "{size:?}");
        assert_eq!(top - y, y + height - bottom - h, "{size:?}");
        for layer in 1..3 {
            let clear = rt.presented(&format!("layer-clear/{layer}")).unwrap().0;
            assert_eq!(right, clear[0]);
        }
    }
}

#[test]
fn layer_menu_scrolls_to_the_last_row_in_small_windows() {
    for size in [(320., 540.), (880., 470.), (1360., 480.)] {
        let mut rt = sized(connected(), size);
        click(&mut rt, "layer-select");
        assert!(rt.find("layer/2").is_some() && rt.find("layer/3").is_none());
        click(&mut rt, "show-unused-layers");
        let [x, y, w, h] = rt.presented("menu").unwrap().0;
        assert!(x >= 0. && x + w <= size.0 && y + h <= size.1);
        rt.wheel(x + w / 2., y + h / 2., -600.);
        settle(&mut rt);
        let [left, top, width, height] = rt.presented("layer-clear/9").unwrap().0;
        assert!(left + width <= x + w && top + height <= y + h);
        click(&mut rt, "layer-rename/9");
        rt.paste("Last");
        settle(&mut rt);
        click(&mut rt, "layer-name-apply");
        assert_eq!(rt.state.ready().unwrap().layer_title(9), "Last");
        assert_eq!(rt.state.ui.layer, 0);
        assert_eq!(rt.presented("layer-clear/9").unwrap().0[1], top);
        click(&mut rt, "layer-rename/8");
        rt.paste("Previous");
        settle(&mut rt);
        press(&mut rt, rune::Key::Enter, Default::default());
        assert_eq!(rt.state.ready().unwrap().layer_title(8), "Previous");
        assert!(rt.find("menu").is_some());
        rt.pointer_down(3., 3.);
        rt.pointer_up(3., 3.);
        settle(&mut rt);
        assert!(rt.find("menu").is_none());
    }
}

#[test]
fn inline_rename_keeps_its_target_across_follow_events() {
    let mut rt = runtime(connected());
    let original = rt.state.ready().unwrap().layer_title(1);
    click(&mut rt, "layer-select");
    click(&mut rt, "layer-rename/2");
    assert!(rt.find("menu").is_some());
    assert_eq!(rt.state.ui.layer, 0);
    change(&mut rt, |s| s.device_event(protocol::Event::Layer(1)));
    assert!(rt.state.ui.layer_name.focused);
    rt.paste("Symbols");
    settle(&mut rt);
    press(&mut rt, rune::Key::Enter, Default::default());
    assert!(rt.find("menu").is_some());
    assert!(rt.find("layer-name").is_none());
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.layer_title(2), "Symbols");
    assert_eq!(kb.layer_title(1), original);
    assert_eq!(kb.active_layer, Some(1));
    assert_eq!(rt.state.ui.layer, 1);
    click(&mut rt, "layer-rename/2");
    rt.paste("discard");
    settle(&mut rt);
    assert_eq!(rt.state.ui.layer_name.text, "discard");
    press(&mut rt, rune::Key::Escape, Default::default());
    assert_eq!(rt.state.ready().unwrap().layer_title(2), "Symbols");
    assert!(rt.state.ui.renaming.is_none());
}

#[test]
fn layer_name_limits_paste_and_typing_by_utf8_bytes() {
    let mut rt = runtime(connected());
    click(&mut rt, "layer-select");
    click(&mut rt, "layer-rename/0");
    click(&mut rt, "layer-name");
    change(&mut rt, |s| {
        s.ui.layer_name.anchor = 0;
        s.ui.layer_name.focus = s.ui.layer_name.text.len();
    });
    rt.paste("12345678é🎉");
    settle(&mut rt);
    assert_eq!(rt.state.ui.layer_name.text, "12345678é");
    rt.ime(rune::Ime::Commit("é".into()));
    settle(&mut rt);
    assert_eq!(rt.state.ui.layer_name.text, "12345678éé");
    rt.paste("x");
    settle(&mut rt);
    assert_eq!(rt.state.ui.layer_name.text, "12345678éé");
    click(&mut rt, "layer-name-apply");
    assert_eq!(rt.state.ready().unwrap().layer_title(0), "12345678éé");
}

#[test]
fn inserting_into_a_layer_name_keeps_the_suffix() {
    let mut rt = runtime(connected());
    click(&mut rt, "layer-select");
    click(&mut rt, "layer-rename/0");
    click(&mut rt, "layer-name");
    change(&mut rt, |s| {
        s.ui.layer_name.text = "Base".into();
        s.ui.layer_name.anchor = 2;
        s.ui.layer_name.focus = 2;
    });
    rt.paste("🎉🎉🎉");
    settle(&mut rt);
    assert_eq!(rt.state.ui.layer_name.text, "Ba🎉🎉se");
    rt.ime(rune::Ime::Commit("x".into()));
    settle(&mut rt);
    assert_eq!(rt.state.ui.layer_name.text, "Ba🎉🎉se");
}

#[test]
fn dropdowns_dismiss_without_consuming_an_outside_click() {
    let mut rt = runtime(connected());
    click(&mut rt, "layer-select");
    click(&mut rt, "layer-copy/1");
    assert!(rt.find("menu").is_none());
    assert!(rt.find("copy-from/0").is_some());
    click(&mut rt, "dialog-cancel");
    click(&mut rt, "layer-select");
    rt.pointer_down(3.0, 3.0);
    rt.pointer_up(3.0, 3.0);
    settle(&mut rt);
    assert!(rt.find("menu").is_none());
    click(&mut rt, "key/17");
    click(&mut rt, "pick/more");
    click(&mut rt, "layer-select");
    assert!(rt.find("pick/more-list").is_none());
    assert!(rt.find("menu").is_some());
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    settle(&mut rt);
    assert!(rt.find("menu").is_none());
    click(&mut rt, "layer-select");
    rt.window_focus(true);
    rt.window_focus(false);
    settle(&mut rt);
    assert!(rt.find("menu").is_none());
}

#[test]
fn the_macro_dropdown_closes_when_focus_tabs_away() {
    let mut s = State::new();
    crate::demo_macros(&mut s);
    let mut rt = runtime(s);
    click(&mut rt, "macro-select");
    assert!(rt.find("menu").is_some());
    rt.key(rune::KeyEvent {
        key: rune::Key::Tab,
        mods: rune::Mods {
            shift: true,
            ..Default::default()
        },
    });
    settle(&mut rt);
    assert!(rt.find("menu").is_none());
}

#[test]
fn long_macro_menus_scroll_without_hiding_new_macro() {
    for size in [(320., 540.), (390., 720.), (1024., 460.), (1360., 900.)] {
        let mut s = without_factory_actions();
        s.open_macros();
        for _ in 0..24 {
            s.add_macro();
        }
        let mut rt = sized(s, size);
        click(&mut rt, "macro-select");
        let [x, y, w, h] = rt.presented("menu").unwrap().0;
        assert!(
            x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1,
            "{size:?} {x} {y} {w} {h}"
        );
        let before = rt.presented("macro-new").unwrap().0;
        rt.wheel(x + w / 2., y + h - 24., -2000.);
        settle(&mut rt);
        assert_eq!(before, rt.presented("macro-new").unwrap().0);
        click(&mut rt, "macro-clone/23");
        assert_eq!(rt.state.ui.macro_index, 24, "{size:?}");
    }
}

#[test]
fn colour_controls_fit_the_card_at_narrow_widths() {
    for width in [320., 390., 760., 848., 880., 1024., 1136., 1360.] {
        let mut s = connected();
        s.open_colors();
        s.ui.colour_editor.set_hsl(true);
        let rt = sized(s, (width, 1080.));
        let [left, _, w, _] = rt.presented("picker-content").unwrap().0;
        for id in [
            "color-preview",
            "color-hex",
            "color-value/3",
            "color-rgb",
            "color-hsl",
            "color/15",
            "paint/keys",
            "paint/strip/0",
            "paint/strip/1",
            "paint/strip/2",
        ] {
            let [x, _, field, _] = rt.presented(id).unwrap().0;
            assert!(x >= left && x + field <= left + w, "{width} {id}");
            if id == "color-hex" {
                assert!(field >= 94., "{width} {field}");
            }
        }
        let [x, y, width, _] = rt.presented("paint/strip/0").unwrap().0;
        let [x2, y2, width2, _] = rt.presented("paint/strip/1").unwrap().0;
        assert!(x + width < x2 && y == y2 && (width - width2).abs() <= 1.);
        let [last, _, size, _] = rt.presented("color/15").unwrap().0;
        assert!((last + size - x2 - width2).abs() <= 1.);
    }
}

#[test]
fn tall_windows_keep_the_editor_compact_and_the_keyboard_still() {
    for size in [(1909., 2039.), (2770., 2062.), (1360., 900.)] {
        let mut rt = sized(connected(), size);
        let board = rt.presented("keyboard").unwrap().0;
        let panel = rt.presented("picker").unwrap().0;
        assert_eq!(panel[3], crate::ui::components::picker::COMPACT);
        for tab in ["Colors", "Macros"] {
            click(&mut rt, &format!("picker-tab/{tab}"));
            assert_eq!(rt.presented("picker").unwrap().0, panel);
        }
        click(&mut rt, "macro-create");
        assert_eq!(rt.presented("keyboard").unwrap().0, board);
        let [_, bottom, _, _] = rt.presented("macro-panel").unwrap().0;
        assert!(rt.presented("macro-back").unwrap().0[1] >= bottom);
        click(&mut rt, "macro-back");
        assert_eq!(rt.presented("keyboard").unwrap().0, board);
    }
}

#[test]
fn macro_dropdown_actions_target_their_row_and_handle_an_empty_list() {
    let mut s = without_factory_actions();
    s.new_macro();
    s.add_steps(vec![macros::Step::Tap(5)]);
    s.add_macro();
    s.add_steps(vec![macros::Step::Tap(6)]);
    let mut rt = runtime(s);
    assert!(rt.find("macro-new").is_none() && rt.find("macro-clone/0").is_none());
    click(&mut rt, "macro-select");
    click(&mut rt, "macro-clone/0");
    assert_eq!(rt.state.ui.macro_index, 2);
    assert_eq!(rt.state.ready().unwrap().macros[2], [macros::Step::Tap(5)]);
    for (target, active) in [(0, 1), (1, 0), (0, 0)] {
        click(&mut rt, "macro-select");
        click(&mut rt, &format!("macro-delete/{target}"));
        assert_eq!(rt.state.ui.macro_index, active);
        assert!(!rt.state.ui.menu);
    }
    assert!(rt.state.ready().unwrap().macros.is_empty());
    assert!(rt.find("macro-back").is_some());
    click(&mut rt, "macro-select");
    click(&mut rt, "macro-new");
    assert_eq!(rt.state.ready().unwrap().macros.len(), 1);
}

#[test]
fn the_editor_sizes_itself_and_stays_centred_after_reload() {
    let mut rt = sized(connected(), (3840., 2160.));
    assert!(rt.find("panel-divider").is_none());
    let board = rt.presented("keyboard").unwrap().0;
    change(&mut rt, State::reload);
    assert_eq!(rt.presented("keyboard").unwrap().0, board);
    let [x, _, w, _] = rt.presented("actions").unwrap().0;
    assert!((x + w / 2. - 1920.).abs() < 1. && w <= 1200.);
}

#[test]
fn scrolling_the_editor_keeps_the_whole_keyboard_in_view() {
    for size in [(1888., 654.), (1903., 714.), (1024., 700.), (412., 760.)] {
        let mut rt = sized(connected(), size);
        let board = rt.presented("keyboard").unwrap().0;
        let [x, y, w, h] = rt.presented("picker").unwrap().0;
        if size.0 >= 1024. {
            assert!(y + h <= size.1 - 19., "{y} + {h}");
        }
        for delta in [120., -120.] {
            rt.wheel(x + w / 2., y + 30., delta);
            settle(&mut rt);
            assert_eq!(rt.presented("keyboard").unwrap().0, board);
        }
    }
}

#[test]
fn both_full_battery_readings_fit_beside_save_while_saving() {
    let reading = protocol::Battery {
        connected: true,
        level: Some(100),
        status: Some(1),
    };
    for (width, height) in [
        (320., 700.),
        (360., 780.),
        (390., 844.),
        (568., 320.),
        (676., 375.),
        (696., 920.),
        (720., 900.),
        (724., 375.),
        (768., 1024.),
        (844., 390.),
        (884., 412.),
        (984., 650.),
        (1024., 768.),
    ] {
        for theme in [
            crate::ui::theme::Theme::Dark,
            crate::ui::theme::Theme::Light,
        ] {
            let mut s = connected();
            s.manager.appearance = theme;
            s.device_event(protocol::Event::Battery([reading; 2]));
            s.saving = true;
            let rt = sized(s, (width, height));
            let ([x, y, w, h], _) = rt.presented("battery-status").unwrap();
            let ([dx, dy, dw, dh], _) = rt.presented("discard").unwrap();
            let ([sx, sy, sw, sh], _) = rt.presented("save").unwrap();
            assert_eq!((y, h), (dy, dh));
            assert_eq!((y, h), (sy, sh), "{width}");
            assert!(
                x >= 12. && x + w <= dx && dx + dw <= sx && sx + sw <= width - 12.,
                "{width}: {x} {w} {dx} {dw} {sx} {sw}"
            );
            let [left, top, ew, eh] = rt.presented("expand").unwrap().0;
            assert!(left + ew <= x || top + eh <= y, "{width} expand");
            let [lx, ly, lw, lh] = rt.presented("layer-select").unwrap().0;
            if width >= 696. {
                assert!((ly + lh / 2. - y - h / 2.).abs() < 1.);
                assert!(
                    left + ew <= lx && lw >= 100. && lx + lw <= x,
                    "{width} layers"
                );
            } else if width >= 360. && height > width {
                assert!(
                    left + ew <= lx && lw >= 74. && ly + lh <= y,
                    "{width} layers"
                );
            }
        }
    }
}

#[test]
fn layout_fits_all_keyboards_and_their_leds_to_the_window() {
    for board in keyboards::ALL {
        for (width, height) in [
            (320., 700.),
            (412., 1100.),
            (1024., 700.),
            (1344., 900.),
            (1360., 900.),
            (1920., 1080.),
            (2560., 1600.),
            (1920., 2400.),
        ] {
            let mut s = State::new();
            s.connect_virtual(board);
            s.go(Page::Layout);
            let layout = s.ready().unwrap().layout.unwrap();
            let [_, _, w, h] = crate::ui::components::keyboard::lit_bounds(layout);
            let rt = sized(s, (width, height));
            let ([x, y, bw, bh], _) = rt.presented("keyboard").unwrap();
            let margin = if width < 760. { 12. } else { 42. };
            let available = width - 2. * margin;
            let ([_, top, _, ph], _) = rt.presented("picker").unwrap();
            let ([selector, _, cw, _], _) = rt.presented("layer-select").unwrap();
            let ([expand, ey, ew, eh], _) = rt.presented("expand").unwrap();
            let ([firmware, fy, fw, fh], _) = rt.presented("nav/Firmware").unwrap();
            assert_eq!((ey, eh), (fy, fh));
            assert!(expand >= firmware + fw && expand + ew <= width - margin + 1.);
            assert!(rt.find("follow").is_none());
            let ([_, sy, _, sh], _) = rt.presented("save").unwrap();
            let ([_, dy, _, dh], _) = rt.presented("discard").unwrap();
            assert_eq!((sy, sh), (dy, dh), "{width} {}", board.name);
            let status = if board.features.battery {
                "battery-status"
            } else {
                "link-status"
            };
            let ([_, y_status, _, h_status], _) = rt.presented(status).unwrap();
            assert_eq!((sy, sh), (y_status, h_status), "{width} {}", board.name);
            let info = format!(
                "{} {width}x{height} at {x},{y} size {bw}x{bh}, picker at {top}",
                layout.name
            );
            assert!(x >= margin - 1. && x + bw <= width - margin + 1., "{info}");
            assert!((bw / w - bh / h).abs() < 0.25, "{info}");
            assert!(bh + y <= top && y + bh <= height, "{info}");
            assert!(selector + cw <= width - margin + 1., "{info}");
            if height >= 900. && width >= 1344. {
                assert!(top + ph <= height - 19., "{info}");
                assert!(
                    (bw - available).abs() < 2. || (top + ph - (height - 20.)).abs() < 2.,
                    "{info}"
                );
            } else if width < 760. {
                let height_limit = (height - 196.) * 0.4;
                assert!(
                    (bw - available).abs() < 2. || bh >= height_limit - 1.,
                    "{info}"
                );
            }
        }
    }
}

#[test]
fn light_keyboard_selector_and_manager_highlight_actions_on_hover() {
    fn fill(rt: &Runtime<State>, key: &str) -> Option<rune::Color> {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap()
            .effective_fill
    }
    fn hovered(rt: &mut Runtime<State>, key: &str) -> Option<rune::Color> {
        let before = fill(rt, key);
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_move(x, y);
        settle(rt);
        let after = fill(rt, key);
        assert_ne!(before, after, "{key}");
        rt.pointer_move(2., 2.);
        settle(rt);
        assert_eq!(fill(rt, key), before);
        after
    }
    let mut s = connected();
    s.manager.appearance = crate::ui::theme::Theme::Light;
    let other = format!("switch/{}", s.id);
    s.add_virtual(&keyboards::ZSA_VOYAGER);
    let active = format!("switch/{}", s.id);
    let mut rt = runtime(s);
    hovered(&mut rt, "keyboard-select");
    click(&mut rt, "keyboard-select");
    let selected = fill(&rt, &active);
    assert_ne!(hovered(&mut rt, &other), selected);
    hovered(&mut rt, &active);
    click(&mut rt, "manage-keyboards");
    let p = rt.state.manager.appearance.palette(true);
    assert_eq!(hovered(&mut rt, "disconnect"), Some(p.bad.alpha(0.09)));
    for key in ["add-virtual", "reload", "nav/Layout"] {
        assert_eq!(fill(&rt, key), Some(p.card));
        hovered(&mut rt, key);
    }
    assert_eq!(fill(&rt, "edit-device"), Some(p.primary));
    hovered(&mut rt, "edit-device");
    click(&mut rt, "edit-device");
    assert_eq!(rt.state.page, Page::Layout);
}

#[test]
fn only_newer_firmware_shows_an_update() {
    use crate::app::FirmwareStatus as Status;
    let mut s = connected();
    assert!(s.available_update().is_none());
    for (running, hosted, update) in [
        ("0.1.9", "0.1.10", true),
        ("0.1.10", "0.1.9", false),
        ("0.1.10", "0.1.10", false),
        ("1.1.9", "1.2.1", true),
        ("1.1.9", "2.0.1", true),
        ("0.1.10+local", "0.1.10", false),
        ("invalid", "0.1.10", false),
        ("0.1.9", "invalid", false),
    ] {
        s.kb.as_mut().unwrap().firmware_status = Status::compare(running, hosted);
        assert_eq!(s.available_update().is_some(), update);
    }
}

#[test]
fn update_badges_open_the_right_keyboard_and_preserve_other_edits() {
    let mut s = connected();
    let a = s.id;
    s.kb.as_mut().unwrap().firmware_status = crate::app::FirmwareStatus::compare("0.1.9", "0.1.10");
    s.add_virtual(&keyboards::ZSA_VOYAGER);
    let b = s.id;
    s.set_key(0, 17, 4);
    let mut rt = runtime(s);
    assert!(rt.find("firmware-badge").is_none());
    open_manager(&mut rt);
    assert!(rt.find("session-update").is_none());
    click(&mut rt, &format!("session-update/{a}"));
    assert_eq!(rt.state.id, a);
    assert_eq!(rt.state.page, Page::Firmware);
    assert!(rt.find("firmware-status").is_some());
    click(&mut rt, "nav/Layout");
    click(&mut rt, "firmware-badge");
    assert_eq!(rt.state.page, Page::Firmware);
    click(&mut rt, "nav/Layout");
    open_manager(&mut rt);
    click(&mut rt, "session-update");
    assert_eq!(rt.state.page, Page::Firmware);
    rt.state.edit_session(b);
    assert!(rt.state.ready().unwrap().dirty);
    assert_eq!(rt.state.ready().unwrap().key(0, 17), 4);
}

#[test]
fn logo_returns_home_without_losing_sessions_or_edits() {
    for size in [(390., 720.), (820., 690.), (1360., 900.)] {
        let mut s = connected();
        let id = s.id;
        s.set_key(0, 17, 4);
        let mut rt = sized(s, size);
        open_manager(&mut rt);
        assert!(rt.find("workspace-dialog").is_some());
        assert!(rt.find("keyboard").is_some());
        click(&mut rt, "nav/Layout");
        click(&mut rt, "nav/Home");
        assert!(rt.find("workspace-dialog").is_none());
        assert!(rt.find("keyboard").is_none());
        assert!(rt.find("appearance").is_some());
        assert!(rt.find("nav/Firmware").is_some());
        assert_eq!(rt.state.sessions().count(), 1);
        change(&mut rt, |s| {
            s.route(id, |s| s.device_event(protocol::Event::Layer(1)))
        });
        click_visible(&mut rt, &format!("edit-device/{id}"));
        assert_eq!(rt.state.id, id);
        assert_eq!(rt.state.ui.layer, 1);
        assert_eq!(rt.state.ready().unwrap().key(0, 17), 4);
        assert!(rt.state.ready().unwrap().dirty);
        assert!(rt.state.manager.others.is_empty());

        change(&mut rt, |s| s.add_virtual(&keyboards::ZSA_VOYAGER));
        let second = rt.state.id;
        click(&mut rt, "nav/Home");
        assert_eq!(rt.state.sessions().count(), 2);
        for session in [id, second] {
            assert!(rt.find(&format!("edit-device/{session}")).is_some());
        }
        click_visible(&mut rt, &format!("edit-device/{second}"));
        assert_eq!(rt.state.id, second);
        open_manager(&mut rt);
        assert!(rt.find("workspace-dialog").is_some());
        assert!(rt.find(&format!("edit-device/{id}")).is_some());
    }
}

#[test]
fn home_leaves_virtual_selection_and_firmware_setup() {
    let mut rt = runtime(State::new());
    for key in ["add-virtual", "nav/Firmware"] {
        click(&mut rt, key);
        click(&mut rt, "nav/Home");
        assert!(rt.find("appearance").is_some());
        assert!(rt.find("nav/Home").is_none());
        assert_eq!(rt.state.sessions().count(), 0);
    }
}

#[test]
fn switching_sessions_keeps_edits_and_routes_background_events() {
    let mut s = connected();
    let a = s.id;
    s.set_key(0, 17, 4);
    s.add_virtual(&keyboards::ZSA_VOYAGER);
    let b = s.id;
    s.route(a, |s| s.device_event(protocol::Event::Layer(1)));
    assert_ne!(s.ready().unwrap().active_layer, Some(1));
    let mut rt = runtime(s);
    click(&mut rt, "keyboard-select");
    click(&mut rt, &format!("switch/{a}"));
    assert_eq!(rt.state.id, a);
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.active_layer, Some(1));
    assert_eq!(kb.key(0, 17), 4);
    assert!(kb.dirty);
    open_manager(&mut rt);
    assert!(rt.find("add-virtual").is_some());
    assert!(rt.find(&format!("home-preview/{b}")).is_some());
    click(&mut rt, &format!("edit-device/{b}"));
    assert_eq!(rt.state.id, b);
    rt.state.remove_session(a);
    rt.state
        .route(a, |_| panic!("closed session received a reply"));
    assert_eq!(rt.state.sessions().count(), 1);
}

#[test]
#[ignore = "needs two attached keyboards"]
#[cfg(target_os = "linux")]
fn two_attached_keyboards_load_concurrently() {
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
        let (worker, name) = crate::device::native::open(&found.path, post).unwrap();
        session.device = Some(found);
        session.opened(Port::Native(worker), name);
        s.manager.others.push(session);
    }
    let count = s.manager.others.len();
    assert!(count >= 2);
    while s.manager.others.iter().any(|k| k.loading || k.pending > 0) {
        let (id, change) = queue.recv_timeout(Duration::from_secs(5)).unwrap();
        s.route(id, change);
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
fn picker_layout_rearranges_choices_without_editing_the_keyboard() {
    let mut rt = runtime(connected());
    click(&mut rt, "key/17");
    let q = rt.find("pick/20").unwrap();
    click(&mut rt, "picker-layout");
    click(&mut rt, "picker-layout/Dvorak");
    assert_eq!(rt.find("pick/52"), Some(q));
    assert!(!rt.state.ready().unwrap().dirty);
    click(&mut rt, "pick/52");
    assert_eq!(rt.state.ready().unwrap().key(0, 17), 52);
}

#[test]
fn dialogs_keep_their_controls_inside_the_window() {
    for size in [
        (320., 700.),
        (360., 740.),
        (568., 320.),
        (844., 390.),
        (768., 1024.),
        (760., 650.),
        (1360., 768.),
        (3840., 2160.),
    ] {
        let mut rt = sized(connected(), size);
        for (page, key) in [
            (Page::Devices, "add-virtual"),
            (Page::Firmware, "firmware-version"),
            (Page::Preferences, "prefs-tab/Keys"),
        ] {
            change(&mut rt, |s| s.go(page));
            let [x, y, w, h] = rt.presented("workspace-dialog").unwrap().0;
            assert!(x >= 0. && y >= 0. && x + w <= size.0 + 1. && y + h <= size.1 + 1.);
            for name in ["nav/Layout", key] {
                let [l, t, a, b] = rt
                    .presented(name)
                    .unwrap_or_else(|| panic!("missing {name}"))
                    .0;
                assert!(
                    l >= x && t >= y && l + a <= x + w + 1. && t + b <= y + h + 1.,
                    "{size:?} {name} {l} {t} {a} {b} in {x} {y} {w} {h}"
                );
            }
        }
    }
}

#[test]
fn copy_previews_keep_the_target_and_only_copy_the_source_keys() {
    let mut rt = runtime(connected());
    click(&mut rt, "layer-select");
    click(&mut rt, "layer-copy/1");
    assert!(rt.find("copy-preview/0").is_some());
    assert!(rt.find("copy-preview/2").is_some());
    assert!(rt.find("copy-from/1").is_none() && rt.find("copy-from/3").is_none());
    assert!(!rt.state.ready().unwrap().dirty);
    let colors = rt.state.ready().unwrap().tables[Table::Colors as usize].clone();
    change(&mut rt, |s| {
        s.set_key(2, 17, 23);
        s.device_event(protocol::Event::Layer(2));
    });
    click(&mut rt, "copy-preview/2");
    assert!(rt.state.ui.dialog.is_none());
    assert_eq!(rt.state.ui.layer, 2);
    let kb = rt.state.ready().unwrap();
    assert_eq!(kb.key(1, 17), 23);
    assert_eq!(kb.key(0, 17), keyboards::DYGMA_DEFY.layers[0].keys[17]);
    assert_eq!(
        device_table(&mut rt.state, Table::Colors, colors.len()),
        colors
    );
}

#[test]
fn copying_from_the_last_layer_keeps_cancel_in_view() {
    for size in [(1360., 650.), (820., 570.), (320., 480.)] {
        let mut state = connected();
        for layer in 3..10 {
            state.set_key(layer, 17, u16::from(layer) + 4);
        }
        let mut rt = sized(state, size);
        click(&mut rt, "layer-select");
        click(&mut rt, "layer-copy/0");
        assert_eq!(rt.find("copy-preview/1").is_some(), size.0 >= 760.);
        let [x, y, w, h] = rt.presented("dialog").unwrap().0;
        let cancel = rt.presented("dialog-cancel").unwrap().0;
        assert!(cancel[1] + cancel[3] <= y + h);
        rt.wheel(x + w / 2., y + h / 2., -3000.);
        settle(&mut rt);
        assert_eq!(rt.presented("dialog-cancel").unwrap().0, cancel);
        let [left, top, width, height] = rt.presented("copy-from/9").unwrap().0;
        assert!(
            left >= x && left + width <= x + w && top + height <= cancel[1],
            "{size:?} last source {left} {top} {width} {height} in {x} {y} {w} {h}, cancel {cancel:?}"
        );
        click(&mut rt, "copy-from/9");
        assert_eq!(rt.state.ready().unwrap().key(0, 17), 13);
    }
}

#[test]
fn clear_only_offers_factory_keys_for_defined_layers() {
    let mut rt = sized(connected(), (320., 568.));
    change(&mut rt, |s| {
        s.open_dialog(crate::app::Dialog::ClearLayer(9))
    });
    assert!(rt.find("clear/factory").is_none());
    for key in ["clear/none", "clear/transparent"] {
        let [x, _, width, height] = rt.presented(key).unwrap().0;
        assert!(x > 0. && x + width < 320. && width >= 250. && height >= 44.);
    }
    click(&mut rt, "dialog-cancel");
    assert!(!rt.state.ready().unwrap().dirty);
}

#[test]
fn layer_dialogs_fit_and_scroll_on_small_screens() {
    for (width, height) in [(320., 568.), (568., 320.), (844., 390.)] {
        let mut rt = sized(connected(), (width, height));
        for action in ["copy", "clear"] {
            click(&mut rt, "layer-select");
            click(&mut rt, &format!("layer-{action}/0"));
            let [x, y, w, h] = rt.presented("dialog").unwrap().0;
            assert!(x >= 0. && x + w <= width && y >= 0. && y + h <= height);
            rt.wheel(x + w / 2., y + h / 2., -1500.);
            settle(&mut rt);
            let [cx, cy, cw, ch] = rt.presented("dialog-cancel").unwrap().0;
            assert!(
                cx >= x && cy >= y && cx + cw <= x + w && cy + ch <= y + h,
                "{width} {action}: {cy} {ch} in {y} {h}"
            );
            click(&mut rt, "dialog-cancel");
            assert!(rt.state.ui.dialog.is_none());
        }
        assert!(!rt.state.ready().unwrap().dirty);
    }
}

#[test]
fn compact_keyboard_groups_offer_all_keys_without_sideways_scrolling() {
    use crate::app::panel::PickerLayout;
    let expected: Vec<_> = (4..=49)
        .chain(51..=99)
        .chain([101])
        .chain(104..=115)
        .chain(224..=231)
        .collect();
    for layout in PickerLayout::ALL {
        let mut s = connected();
        s.manager.picker_layout = layout;
        let mut rt = sized(s, (320., 980.));
        click(&mut rt, "key/17");
        let mut available = Vec::new();
        for group in ["Letters", "Symbols", "Function", "Navigation", "Numpad"] {
            click(&mut rt, &format!("key-group/{group}"));
            for &usage in &expected {
                if let Some(([x, _, w, _], _)) = rt.presented(&format!("pick/{usage}")) {
                    assert!(
                        x >= 12. && x + w <= 308. && w >= 23.,
                        "{group} {usage} {x} {w}"
                    );
                    available.push(usage);
                }
            }
        }
        available.sort_unstable();
        assert_eq!(available, expected, "{}", layout.name);
        click(&mut rt, "pick/88");
        assert_eq!(rt.state.ready().unwrap().key(0, 17), 88);
    }
}

#[test]
fn tablet_header_stays_in_one_row_when_switching_to_macros() {
    let mut rt = sized(connected(), (720., 900.));
    change(&mut rt, |s| {
        s.device_event(protocol::Event::Battery(
            [protocol::Battery {
                connected: true,
                level: None,
                status: None,
            }; 2],
        ));
        s.kb.as_mut().unwrap().layer_names[0] = "Long layer name".into();
    });
    let save = rt.presented("save").unwrap().0;
    let layer = rt.presented("layer-select").unwrap().0;
    assert!((save[1] - layer[1]).abs() < 1.);
    change(&mut rt, State::new_macro);
    assert_eq!(rt.presented("macro-select").unwrap().0, layer);
    assert_eq!(rt.presented("save").unwrap().0, save);
}

#[test]
fn landscape_phones_show_the_keyboard_beside_the_picker() {
    for size in [(568., 320.), (667., 375.), (844., 390.), (915., 412.)] {
        let mut rt = sized(connected(), size);
        let [x, y, w, h] = rt.presented("keyboard").unwrap().0;
        let [left, ..] = rt.presented("picker").unwrap().0;
        assert!(
            w >= 190. && x + w <= left && y + h <= size.1,
            "{size:?} {x} {y} {w} {h} {left}"
        );
        click(&mut rt, "picker-tab/Colors");
        assert!(rt.presented("colors").is_some());
        assert_eq!(rt.presented("keyboard").unwrap().0, [x, y, w, h]);
    }
}

#[test]
fn choose_a_picker_layout_before_selecting_any_key() {
    for size in [(320., 900.), (412., 900.), (1360., 768.)] {
        let mut rt = sized(connected(), size);
        let (x, y) = rt.find("picker-layout").unwrap();
        assert!(x < size.0 && y < size.1, "{size:?}: {x} {y}");
        click(&mut rt, "picker-layout");
        click(&mut rt, "picker-layout/Dvorak");
        assert_eq!(rt.state.manager.picker_layout.name, "Dvorak");
        assert!(rt.state.ui.selected.is_none());
        assert!(!rt.state.ready().unwrap().dirty);
    }
}

#[test]
fn virtual_picker_reaches_its_final_layout_on_the_first_frame() {
    let mut rt = runtime(connected());
    for (button, target) in [
        ("keyboard-select", "manage-keyboards"),
        ("manage-keyboards", "add-virtual"),
        ("add-virtual", "brand/zsa"),
        ("brand/zsa", "virtual/zsa/voyager"),
        ("virtual-back", "brand/zsa"),
        ("virtual-back", "add-virtual"),
        ("nav/Layout", "keyboard"),
    ] {
        let (x, y) = rt.find(button).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        let first = rt
            .presented(target)
            .unwrap_or_else(|| panic!("{target} missing after {button}"));
        settle(&mut rt);
        assert_eq!(first, rt.presented(target).unwrap(), "{button}");
    }
}

#[test]
fn macro_add_buttons_stay_with_their_inputs() {
    for size in [(320., 640.), (390., 720.), (768., 1024.), (1360., 900.)] {
        let mut s = without_factory_actions();
        s.new_macro();
        let mut rt = sized(s, size);
        for (tab, field) in [("Text", "macro-text"), ("Delay", "macro-delay")] {
            click(&mut rt, &format!("macro-action/{tab}"));
            let [x, y, w, h] = rt.presented(field).unwrap().0;
            let [bx, by, bw, bh] = rt.presented(&format!("{field}-add")).unwrap().0;
            if size.0 < 440. {
                assert_eq!((x, w), (bx, bw), "{size:?} {tab}");
                assert!((0.0..=12.0).contains(&(by - y - h)));
            } else {
                assert_eq!((y, h), (by, bh), "{size:?} {tab}");
                assert!((0.0..=12.0).contains(&(bx - x - w)));
            }
        }
    }
}

#[test]
fn macro_controls_fit_the_desktop_workspace() {
    for size in [(1024., 700.), (1280., 720.), (1440., 900.), (1920., 1080.)] {
        let mut s = without_factory_actions();
        s.new_macro();
        let mut rt = sized(s, size);
        let board = rt.presented("keyboard").unwrap().0;
        let ([x, y, w, h], _) = rt.presented("macro-panel").unwrap();
        assert!(board[1] + board[3] <= y && board[3] > 0.);
        for (tab, id) in [
            ("Record", "macro-record"),
            ("Text", "macro-text-add"),
            ("Delay", "macro-delay-add"),
            ("Special", "picker-tab/Media"),
            ("Keys", "pick/44"),
            ("Keys", "pick/88"),
        ] {
            click(&mut rt, &format!("macro-action/{tab}"));
            if tab == "Special" {
                click(&mut rt, "picker-tab/Media");
                let [left, _, panel, _] = rt.presented("picker-content").unwrap().0;
                for action in kc::MEDIA.iter().chain(kc::LED) {
                    let key = format!("pick/code/{}", action.code);
                    let [x, _, w, _] = rt.presented(&key).unwrap().0;
                    assert!(
                        w >= 140. && x >= left && x + w <= left + panel,
                        "{size:?} {key}"
                    );
                }
            }
            assert_eq!(rt.presented("keyboard").unwrap().0, board);
            let ([a, b, c, d], _) = rt.presented(id).unwrap_or_else(|| panic!("{size:?} {id}"));
            assert!(
                a >= x && b >= y && a + c <= x + w + 1. && b + d <= y + h + 1.,
                "{size:?} {id} {a} {b} {c} {d} in {x} {y} {w} {h}"
            );
        }
        click(&mut rt, "pick/44");
        assert_eq!(
            rt.state.ready().unwrap().macros[0],
            [macros::Step::Tap(44)],
            "{size:?}"
        );
    }
}

#[test]
fn macro_keys_leave_the_bottom_row_visible_on_a_phone() {
    let mut s = without_factory_actions();
    s.new_macro();
    let mut rt = sized(s, (412., 760.));
    click(&mut rt, "macro-action/Keys");
    let ([_, y, _, h], _) = rt.presented("pick/224").unwrap();
    assert!(y + h <= 740.);
    click(&mut rt, "pick/224");
    assert_eq!(
        rt.state.ready().unwrap().macros[0],
        [macros::Step::Tap(224)]
    );
}

#[test]
fn theme_picker_defaults_to_system_and_respects_manual_overrides() {
    use crate::ui::theme::Theme;
    let mut rt = runtime(connected());
    let original = rt.state.record().unwrap();
    click(&mut rt, "nav/Preferences");
    assert_eq!(rt.state.manager.appearance, Theme::System);
    rt.set_system_dark(false);
    settle(&mut rt);
    assert_eq!(
        rt.clear_color(),
        rune::Color::srgb(0xf4f4fb).premul_srgb(1.)
    );
    assert_eq!(Theme::ALL, [Theme::System, Theme::Dark, Theme::Light]);
    for choice in Theme::ALL {
        click(&mut rt, "appearance");
        click(&mut rt, &format!("appearance/{choice:?}"));
        assert_eq!(rt.state.manager.appearance, choice);
        assert!(rt.find("theme-list").is_none());
        for dark in [false, true] {
            rt.set_system_dark(dark);
            settle(&mut rt);
            let page = match choice {
                Theme::System if dark => 0x1c1d2c,
                Theme::Dark => 0x1c1d2c,
                _ => 0xf4f4fb,
            };
            assert_eq!(rt.clear_color(), rune::Color::srgb(page).premul_srgb(1.));
        }
    }
    assert_eq!(rt.state.record().unwrap(), original);
    assert!(!rt.state.ready().unwrap().dirty);
}

#[test]
fn theme_picker_works_before_connecting() {
    use crate::ui::theme::Theme;
    let mut rt = runtime(State::new());
    click(&mut rt, "appearance");
    click(&mut rt, "appearance/Light");
    assert_eq!(rt.state.manager.appearance, Theme::Light);
    click(&mut rt, "appearance");
    click(&mut rt, "appearance/Dark");
    assert_eq!(rt.state.manager.appearance, Theme::Dark);
    assert!(rt.find("theme-list").is_none());
}

#[test]
fn theme_menu_escapes_the_sidebar_and_stays_on_screen() {
    for size in [
        (1888., 654.),
        (1024., 700.),
        (1024., 460.),
        (412., 760.),
        (320., 640.),
    ] {
        let mut rt = sized(connected(), size);
        click(&mut rt, "nav/Preferences");
        let ([left, _, width, _], _) = rt.presented("appearance").unwrap();
        let ([tab, _, tab_width, _], _) = rt.presented("prefs-tab/Backups").unwrap();
        assert!((left + width - tab - tab_width).abs() < 1.);
        let ([start, ..], _) = rt.presented("prefs-tab/Keys").unwrap();
        assert!((start..=start + 60.).contains(&left));
        click(&mut rt, "appearance");
        let ([x, y, w, h], _) = rt.presented("theme-list").unwrap();
        assert_eq!((x, w), (left, width));
        assert!(x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1);
        click(&mut rt, "appearance/System");
        assert_eq!(rt.state.manager.appearance, crate::ui::theme::Theme::System);
        click(&mut rt, "appearance");
        click(&mut rt, "appearance/Light");
        assert_eq!(rt.state.manager.appearance, crate::ui::theme::Theme::Light);
    }
}

#[test]
fn discard_keeps_the_colour_picker_layer_and_live_keys_in_place() {
    let mut rt = runtime(connected());
    change(&mut rt, |s| {
        s.select_layer(1);
        s.simulate_key(17);
        s.open_colors();
        s.choose_color(6);
    });
    let saved = rt.state.record().unwrap();
    let white = rt.state.ui.colour_editor.channels()[3];
    change(&mut rt, |s| {
        s.ui.colour_editor.channel(3, 123);
        s.commit_color();
        s.paint_key(2);
        s.set_mode(1);
        s.set_default_layer(2);
    });
    click(&mut rt, "discard");
    let kb = rt.state.ready().unwrap();
    assert_eq!(rt.state.record().unwrap(), saved);
    assert!(rt.state.coloring() && kb.is_held(17));
    assert_eq!(rt.state.ui.layer, 1);
    assert_eq!(
        (rt.state.ui.color, rt.state.ui.colour_editor.channels()[3]),
        (6, white)
    );
    assert!(!kb.dirty);
    change(&mut rt, State::reload);
    assert_eq!(rt.state.record().unwrap(), saved);
}

#[test]
fn backup_buttons_request_files_and_preserve_the_hidden_radio_value() {
    use rune::FileDialogKind;
    let mut rt = runtime(connected());
    rt.state.set_setting(Field::ChannelHop, 4242);
    let record = rt.state.record().unwrap();
    click(&mut rt, "nav/Preferences");
    assert!(rt.find("setting/rf.channel_hop").is_none());
    click(&mut rt, "prefs-tab/Backups");
    let dir =
        std::env::temp_dir().join(format!("keyhoarder-{}-{}", std::process::id(), rt.state.id));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("dygma-defy.toml");
    click(&mut rt, "backup-save");
    let (kind, dialog) = rt.file_dialog().unwrap();
    assert_eq!(kind, FileDialogKind::Save);
    let name = dialog.file_name.as_deref().unwrap();
    let stamp = name
        .strip_prefix("dygma-defy-")
        .unwrap()
        .strip_suffix(".toml")
        .unwrap();
    chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d-%H-%M-%S").unwrap();
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    settle(&mut rt);
    let text = std::fs::read_to_string(&path).unwrap();
    let file: toml::Table = toml::from_str(&text).unwrap();
    assert_eq!(
        file["settings"]["rf"]["channel_hop"].as_integer(),
        Some(4242)
    );
    assert!(!file.contains_key("keyscan"));
    assert_eq!(file["layers"].as_array().unwrap().len(), 10);
    rt.state.set_setting(Field::ChannelHop, 0);
    click(&mut rt, "backup-restore");
    assert_eq!(rt.file_dialog().unwrap().0, FileDialogKind::Open);
    rt.resolve_file_dialog(None).unwrap();
    settle(&mut rt);
    assert_ne!(rt.state.record().unwrap(), record);
    click(&mut rt, "backup-restore");
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    settle(&mut rt);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
    assert_eq!(rt.state.record().unwrap(), record);
}

#[test]
fn lighting_groups_are_responsive_and_every_effect_selects_its_firmware_mode() {
    for size in [(412., 760.), (1280., 800.)] {
        let mut rt = sized(connected(), size);
        click(&mut rt, "nav/Preferences");
        click(&mut rt, "prefs-tab/Lighting");
        let (x, y) = rt.find("section/Wired").unwrap();
        let (other_x, other_y) = rt.find("section/Wireless").unwrap();
        if size.0 < 760. {
            assert!(other_y > y && x == other_x);
        } else {
            assert!(other_x > x && y == other_y);
        }
        for mode in 0..keyboard_lighting::EFFECTS.len() {
            click(&mut rt, &format!("led-mode/{mode}"));
            assert_eq!(usize::from(rt.state.ready().unwrap().mode), mode);
        }
    }
}

#[test]
fn lighting_speed_slider_updates_and_reloads() {
    let mut rt = sized(connected(), (1888., 654.));
    click(&mut rt, "nav/Preferences");
    click(&mut rt, "prefs-tab/Lighting");
    let [_, y, _, h] = rt.presented("page-body").unwrap().0;
    let [_, top, _, height] = rt.presented("section/Wireless").unwrap().0;
    assert!(top + height <= y + h + 1.);
    let field = Field::AnimationSpeed;
    for (position, expected) in [(0.999, 200), (0.001, 25)] {
        let [x, y, w, h] = rt
            .presented(&format!("setting/{}", field.name()))
            .unwrap()
            .0;
        let (px, py) = (x + w * position, y + h / 2.);
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        settle(&mut rt);
        rt.state.reload();
        assert_eq!(field.get(&rt.state.ready().unwrap().settings), expected);
    }
}

#[test]
fn colour_and_key_controls_fit_short_desktop_windows() {
    for size in [(1888., 654.), (1024., 700.), (1280., 720.)] {
        let mut rt = sized(connected(), size);
        let [x, y, w, h] = rt.presented("picker-content").unwrap().0;
        let [right, _, width, _] = rt.presented("pick/88").unwrap().0;
        assert!(right + width <= x + w, "{size:?}");
        assert!(y + h <= size.1, "{size:?}");
        click(&mut rt, "picker-tab/Colors");
        change(&mut rt, |s| s.ui.colour_editor.channel(3, 255));
        let [left, top, width, height] = rt.presented("color-white").unwrap().0;
        assert!(
            left >= x && left + width + 8. <= x + w && top + height + 8. <= y + h,
            "{size:?}"
        );
    }
}

#[test]
fn overflowing_manager_keeps_the_scrollbar_outside_cards() {
    for size in [(412., 760.), (1024., 620.)] {
        let mut s = connected();
        s.add_virtual(&keyboards::ZSA_VOYAGER);
        s.add_virtual(&keyboards::ZSA_MOONLANDER);
        s.go(Page::Devices);
        let mut rt = sized(s, size);
        let [x, y, w, h] = rt.presented("page-body").unwrap().0;
        for session in rt.state.sessions() {
            let key = if session.id == rt.state.id {
                "session".into()
            } else {
                format!("session/{}", session.id)
            };
            let [left, _, width, _] = rt.presented(&key).unwrap().0;
            assert!(
                left + width <= x + w + 1.,
                "{size:?}: {left} + {width} > {x} + {w}"
            );
        }
        rt.wheel(x + w / 2., y + h / 2., -2600.);
        settle(&mut rt);
        let [_, bottom, _, height] = rt.presented("reload").unwrap().0;
        assert!(bottom >= y && bottom + height <= y + h + 1., "{size:?}");
        let [_, top, _, height] = rt.presented("keyboard-manager").unwrap().0;
        assert!(top + height <= y + h + 1., "{size:?}");
    }
}

#[test]
fn caps_word_availability_is_independent_of_its_default() {
    const WITHOUT: keyboards::Keyboard = {
        let mut board = keyboards::DYGMA_DEFY;
        board.features.caps_word = false;
        board
    };
    for board in [&keyboards::DYGMA_DEFY, &WITHOUT] {
        let mut state = State::new();
        state.connect_virtual(board);
        let mut rt = sized(state, (1360., 1800.));
        let supported = board.features.caps_word;
        assert!(!rt.state.ready().unwrap().settings.caps_word.enabled);
        click(&mut rt, "picker-tab/Layers");
        assert_eq!(
            rt.find(&format!("pick/code/{}", kc::CAPS_WORD)).is_some(),
            supported
        );
        click(&mut rt, "nav/Preferences");
        assert_eq!(rt.find("section/CapsWord").is_some(), supported);
        assert_eq!(rt.find("setting/caps_word.enabled").is_some(), supported);
        if supported {
            click(&mut rt, "setting/caps_word.enabled");
            assert!(rt.state.ready().unwrap().settings.caps_word.enabled);
        }
    }
}

#[test]
fn static_lighting_has_no_animated_modes_or_speed_slider() {
    const BOARD: keyboards::Keyboard = {
        let mut board = keyboards::DYGMA_DEFY;
        board.features.animations = false;
        board
    };
    let mut state = State::new();
    state.connect_virtual(&BOARD);
    let mut rt = runtime(state);
    click(&mut rt, "nav/Preferences");
    click(&mut rt, "prefs-tab/Lighting");
    for mode in 0..=8 {
        assert_eq!(
            rt.find(&format!("led-mode/{mode}")).is_some(),
            !matches!(mode, 1..=3)
        );
    }
    assert!(
        rt.find(&format!("setting/{}", Field::AnimationSpeed.name()))
            .is_none()
    );
    click(&mut rt, "led-mode/4");
    assert_eq!(rt.state.ready().unwrap().mode, 4);
    rt.state.set_mode(1);
    assert_eq!(rt.state.ready().unwrap().mode, 4);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires an approved Bluetooth trial and a matching backup"]
fn bluetooth_record_trial() {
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
            let root = std::path::Path::new("/sys/class/hidraw")
                .join(f.path.file_name().unwrap())
                .join("device");
            fs::read(root.join("report_descriptor"))
                .unwrap()
                .ends_with(config_protocol::BLE_DESCRIPTOR)
                && fs::read_to_string(root.join("uevent"))
                    .unwrap()
                    .contains("HID_ID=0005:")
        })
        .collect();
    assert_eq!(paths.len(), 1);
    let (tx, rx) = channel();
    let (worker, name) = crate::device::native::open(
        &paths[0].path,
        Box::new(move |change| {
            let _ = tx.send(change);
        }),
    )
    .unwrap();
    let mut s = State::new();
    let start = std::time::Instant::now();
    s.opened(Port::Native(worker), name);
    let drain = |s: &mut State| {
        while s.loading || s.pending > 0 || s.saving {
            rx.recv_timeout(Duration::from_secs(12)).unwrap()(s);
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
