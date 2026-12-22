#![forbid(unsafe_code)]

//! KeyHoarder. `model` decodes settings, `device` moves bytes, `app` holds the state and
//! the edits, and `ui` draws it.

pub mod app;
pub mod device;
pub mod model;
pub mod platform;
pub mod ui;

pub use app::{Page, State};

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
pub use ui::view;

/// A simulated keyboard with a few edits, for snapshots and tests.
pub fn demo(s: &mut State) {
    s.connect_demo();
    s.ui.selected = Some(17);
}

fn demo_expanded(s: &mut State) {
    demo_live(s);
    s.toggle_expanded();
}

fn demo_live(s: &mut State) {
    demo(s);
    s.ui.selected = None;
    for key in [35, 17, 68] {
        s.simulate_key(key);
    }
}

fn demo_colors(s: &mut State) {
    demo(s);
    s.show_layer(1);
}

/// Everything the app does on a frame apart from drawing.
pub(crate) fn poll(s: &mut State, t: f64, tx: &mut rune::Tx) -> bool {
    let (changed, again) = s.notice_tick(t);
    if let Some(at) = again {
        tx.wake_at(at.min(t + 1.0 / 30.0));
    }
    changed
}

fn demo_notice(s: &mut State) {
    demo_colors(s);
    s.ui.selected = Some(35);
    s.notify(crate::app::Tone::Good, "Saved to the keyboard.");
}

fn demo_paint(s: &mut State) {
    demo_colors(s);
    s.open_colors();
    for strip in s
        .ready()
        .unwrap()
        .layout
        .unwrap()
        .strips
        .iter()
        .filter(|s| !s.outline.is_empty())
    {
        for i in 0..strip.count {
            s.choose_color(1 + (i % 10) as u8);
            s.paint_led(strip.first + i);
        }
    }
    s.choose_color(6);
}

fn demo_layers(s: &mut State) {
    demo(s);
    s.ui.picker = ui::components::picker::PickerTab::Layers;
}

fn demo_media(s: &mut State) {
    demo(s);
    s.ui.picker = ui::components::picker::PickerTab::Media;
}

fn demo_mouse(s: &mut State) {
    demo(s);
    s.ui.slot = 1;
    s.pick(20481);
    s.ui.picker = ui::components::picker::PickerTab::Mouse;
}

fn demo_wireless(s: &mut State) {
    demo(s);
    s.ui.picker = ui::components::picker::PickerTab::Wireless;
}

fn demo_rename(s: &mut State) {
    demo(s);
    s.open_dialog(app::Dialog::RenameLayer);
}

fn demo_macros(s: &mut State) {
    demo(s);
    s.open_macros();
    s.add_macro();
    s.ui.macro_text = rune::TextEdit::new("Hello!");
    s.add_text();
}

fn demo_multi_actions(s: &mut State) {
    demo(s);
    s.ui.slot = 1;
    s.pick(225);
    s.ui.slot = 3;
    s.pick(41);
}

fn demo_chords(s: &mut State) {
    demo(s);
    s.open_chords();
    s.add_chord();
    s.toggle_chord_key(17);
    s.toggle_chord_key(18);
    s.set_chord_action(41);
}

fn demo_settings(s: &mut State) {
    demo(s);
    s.go(Page::Preferences);
}

fn demo_power(s: &mut State) {
    demo_settings(s);
    s.ui.prefs = app::PrefsTab::Battery;
    s.set_setting(keyboard_settings::Field::SleepEnabled, 1);
}

fn demo_firmware(s: &mut State) {
    demo(s);
    s.go(Page::Firmware);
}

fn demo_keyboards(s: &mut State) {
    demo(s);
    s.manager.found.clear();
    s.select_layer(1);
    s.simulate_key(18);
    s.go(Page::Devices);
}

fn demo_sessions(s: &mut State) {
    demo_keyboards(s);
    let defy = s.id;
    if let Some(board) = keyboards::ALL
        .iter()
        .find(|b| b.vendor != keyboards::BOARD.vendor)
    {
        s.add_virtual(board);
        s.edit_session(defy);
    }
    s.go(Page::Devices);
}

include!(concat!(env!("OUT_DIR"), "/scenes.rs"));

type Scene = (&'static str, fn(&mut State));
const SCENES: &[Scene] = scenes!(
    ("layout", demo),
    ("live", demo_live),
    ("expanded", demo_expanded),
    ("colors", demo_colors),
    ("notice", demo_notice),
    ("paint", demo_paint),
    ("layers", demo_layers),
    ("media", demo_media),
    ("mouse", demo_mouse),
    ("wireless", demo_wireless),
    ("rename", demo_rename),
    ("macros", demo_macros),
    ("macro-keys", |s| {
        demo_macros(s);
        s.ui.macro_action = app::MacroAction::Keys;
    }),
    ("multi_actions", demo_multi_actions),
    ("chords", demo_chords),
    ("chord-result", |s| {
        demo_chords(s);
        s.pick_chord_result();
        s.pick(crate::model::keycode::GUI | 18);
    }),
    ("settings", demo_settings),
    ("themes", |s| {
        demo_settings(s);
        s.ui.theme_menu = true;
    }),
    ("settings-mouse", |s| {
        demo_settings(s);
        s.ui.prefs = app::PrefsTab::Mouse;
    }),
    ("settings-lighting", |s| {
        demo_settings(s);
        s.ui.prefs = app::PrefsTab::Lighting;
    }),
    ("settings-radio", |s| {
        demo_settings(s);
        s.ui.prefs = app::PrefsTab::Radio;
    }),
    ("settings-backups", |s| {
        demo_settings(s);
        s.ui.prefs = app::PrefsTab::Backups;
    }),
    ("power", demo_power),
    ("firmware", demo_firmware),
    ("keyboards", demo_keyboards),
    ("sessions", demo_sessions),
    ("manager", |_| {}),
    ("virtual", |s| s.ui.choosing_virtual = true),
);

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    let spec = rune::AppSpec::<State> {
        scenes: SCENES,
        fonts: &[
            include_bytes!("../assets/fonts/LibreFranklin-Medium.ttf"),
            include_bytes!("../assets/fonts/LibreFranklin-SemiBold.ttf"),
            include_bytes!("../assets/fonts/LibreFranklin-Bold.ttf"),
        ],
        families: ("Libre Franklin", "ui-monospace"),
        poll: Some(poll),
        on_key: Some(|s, event, _| s.record_key(event)),
        ..rune::AppSpec::new("KeyHoarder", (1360.0, 900.0), State::new, ui::view)
    };
    let appearance = app::panel::load_appearance();
    let app = rune::App::new(spec).color_scheme(appearance.scheme());
    let handle = app.handle();
    #[cfg(target_arch = "wasm32")]
    let app = {
        let watch = handle.clone();
        app.on_ready(move |_| {
            if let Some(loading) = web_sys::window()
                .and_then(|window| window.document())
                .and_then(|doc| doc.get_element_by_id("loading"))
            {
                loading.remove();
            }
            device::web::watch(watch.clone());
            device::web::scan(watch.clone(), true);
        })
    };
    #[cfg(target_os = "linux")]
    let app = {
        let startup = handle.clone();
        app.on_ready(move |_| {
            if let Err(err) = device::native::watch(startup.clone()) {
                startup.update(move |s, _| {
                    s.notify(
                        app::Tone::Bad,
                        format!("Automatic detection unavailable. Use Rescan. {err}"),
                    )
                });
            }
            startup.update(|state, _| {
                if state.page == Page::Devices
                    && !state.ui.choosing_virtual
                    && !state.port.is_open()
                {
                    state.manager.found.clear();
                    state.connect();
                }
            });
        })
    };
    app.init(move || {
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut state = State {
            manager: app::manager::Manager {
                picker_layout: app::panel::load_layout(),
                appearance,
                ..Default::default()
            },
            handle: Some(handle.clone()),
            ..State::new()
        };
        #[cfg(all(web_firmware, target_arch = "wasm32"))]
        state.resume_install();
        #[cfg(target_os = "linux")]
        state.scan_keyboards();
        // Preloads an image for the Firmware Update page, for runs driven without dialogs.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = std::env::var_os("CONFIGURATOR_FIRMWARE") {
            let name = std::path::Path::new(&path)
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            state.take_firmware(name, std::fs::read(&path));
        }
        state
    })
    .run();
}
