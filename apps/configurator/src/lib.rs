#![forbid(unsafe_code)]

//! KeyHoarder. `model` decodes settings, `device` moves bytes, `app` holds the state and
//! the edits, and `ui` draws it.

#[macro_use]
mod i18n;
pub mod app;
pub mod brand;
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
    s.manager.found.clear();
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
    #[cfg(not(target_arch = "wasm32"))]
    s.poll_overlay(t, tx);
    s.poll_updates(t, tx);
    let (changed, again) = s.notice_tick(t);
    if let Some(at) = again {
        tx.wake_at(at.min(t + 1.0 / 30.0));
    }
    ui::pages::screens::tick(s, t, tx) || changed
}

fn demo_notice(s: &mut State) {
    demo_colors(s);
    s.ui.selected = Some(35);
    s.notify(crate::app::Tone::Good, tr!("edit.saved_to_the_keyboard"));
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
    s.begin_rename(2);
}

fn demo_macros(s: &mut State) {
    demo(s);
    s.new_macro();
    s.ui.macro_text = rune::TextEdit::new("()");
    s.add_text();
    s.pick(80);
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
    if let Some(kb) = s.kb.as_mut()
        && let Some(sides) = &mut kb.sides
    {
        let [major, minor, patch] = keyboards::VERSION_PARTS;
        kb.firmware_status = app::FirmwareStatus::Current;
        if let Some(artifact) = kb
            .layout
            .and_then(|b| b.firmware.first())
            .and_then(|f| f.artifacts().nth(1))
        {
            kb.releases
                .0
                .insert(artifact, semver::Version::new(major, minor, patch + 1));
        }
        sides[0].version = Some(keyboards::component_version([major, minor, patch + 1]));
        sides[1].version = Some(keyboards::component_version([major, minor, patch]));
    }
    s.go(Page::Firmware);
}

fn demo_sessions(s: &mut State) {
    demo(s);
    s.select_layer(1);
    s.simulate_key(18);
    s.add_virtual(keyboards::demo());
    s.toggle_keyboards();
}

include!(concat!(env!("OUT_DIR"), "/scenes.rs"));

type Scene = (&'static str, fn(&mut State));
const SCENES: &[Scene] = scenes!(
    ("layout", demo),
    ("reading", |s| {
        demo(s);
        s.loading = true;
        s.read_progress = (62, 100);
    }),
    ("keyboard-menu", |s| {
        demo(s);
        s.manager.menu = true;
    }),
    ("layout-menu", |s| {
        demo(s);
        s.ui.layout_menu = true;
    }),
    ("function-keys", |s| {
        demo(s);
        s.ui.fn_menu = true;
    }),
    ("custom-key", |s| {
        demo(s);
        s.ui.custom_open = true;
    }),
    ("live", demo_live),
    ("expanded", demo_expanded),
    ("colors", demo_colors),
    ("notice", demo_notice),
    ("paint", demo_paint),
    ("paint-hsl", |s| {
        demo_paint(s);
        s.ui.colour_editor.set_hsl(true);
    }),
    ("layers", demo_layers),
    ("media", demo_media),
    ("mouse", demo_mouse),
    ("wireless", demo_wireless),
    ("layer-menu", |s| {
        demo(s);
        s.ui.menu = true;
    }),
    ("all-layers", |s| {
        demo(s);
        s.ui.menu = true;
        s.ui.show_unused_layers = true;
    }),
    ("rename", demo_rename),
    ("copy-layer", |s| {
        demo(s);
        s.open_dialog(app::Dialog::CopyLayer(1));
    }),
    ("clear-layer", |s| {
        demo(s);
        s.open_dialog(app::Dialog::ClearLayer(1));
    }),
    ("macro-picker", |s| {
        demo(s);
        s.ui.picker = ui::components::picker::PickerTab::Macros;
    }),
    ("macros", demo_macros),
    ("macro-menu", |s| {
        demo_macros(s);
        s.ui.menu = true;
    }),
    ("macro-record", |s| {
        demo_macros(s);
        s.ui.macro_action = app::MacroAction::Record;
    }),
    ("macro-keys", |s| {
        demo_macros(s);
        s.ui.macro_action = app::MacroAction::Keys;
    }),
    ("macro-special", |s| {
        demo_macros(s);
        s.ui.macro_action = app::MacroAction::Special;
    }),
    ("macro-delay", |s| {
        demo_macros(s);
        s.ui.macro_action = app::MacroAction::Delay;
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
    ("screens", |s| {
        let Some(board) = keyboards::ALL.iter().find(|b| b.screen_mode().is_some()) else {
            return;
        };
        s.connect_virtual(board);
        s.go(Page::Screens);
        s.ui.screen.selected = Some(4);
    }),
    ("settings-backups", |s| {
        demo_settings(s);
        s.ui.prefs = app::PrefsTab::Backups;
    }),
    ("settings-defaults", |s| {
        demo_settings(s);
        s.ui.prefs = app::PrefsTab::Backups;
        s.open_dialog(app::Dialog::RestoreDefaults);
    }),
    ("power", demo_power),
    ("firmware", demo_firmware),
    ("firmware-key", |s| {
        demo_firmware(s);
        s.flash = app::Flash::Key;
    }),
    ("firmware-progress", |s| {
        demo_firmware(s);
        s.flash = app::Flash::Running {
            stage: firmware_installer::update::Stage::Write,
            done: 72,
            total: 100,
        };
    }),
    ("firmware-halves", |s| {
        demo_firmware(s);
        if let Some(component) = s.ready().and_then(|kb| kb.components().into_iter().nth(1)) {
            s.flash = app::Flash::Component {
                part: component.component.part,
                step: firmware_installer::update::Step::Writing {
                    done: 72,
                    total: 100,
                },
            };
        }
    }),
    ("firmware-done", |s| {
        demo_firmware(s);
        s.flash = app::Flash::Done;
    }),
    ("install", |s| s.go(Page::Firmware)),
    ("install-source", |s| {
        s.go(Page::Firmware);
        if let Some(target) = firmware_installer::targets().next() {
            s.select_install(target, false);
        }
    }),
    ("sessions", demo_sessions),
    ("welcome", |s| s.manager.found.clear()),
    #[cfg(not(target_arch = "wasm32"))]
    ("overlay", demo_live),
    #[cfg(not(target_arch = "wasm32"))]
    ("overlay-views", |s| {
        demo_live(s);
        s.manager.desktop.options.keys.limit = 3;
    }),
    #[cfg(not(target_arch = "wasm32"))]
    ("app-settings", |s| {
        demo(s);
        s.ui.panel = Some(app::AppPanel::App);
        s.manager.startup.status = Some(rune::LoginItemStatus::Enabled);
    }),
    #[cfg(not(target_arch = "wasm32"))]
    ("overlay-settings", |s| {
        demo(s);
        s.overlay_displays(
            [("DP-1", (1920, 1080)), ("DP-2", (1080, 1920))]
                .into_iter()
                .enumerate()
                .map(|(i, (name, size))| rune::Display {
                    id: None,
                    name: Some(name.into()),
                    position: (if i == 0 { 0 } else { 1920 }, 0),
                    primary: i == 0,
                    scale: 1.,
                    size,
                })
                .collect(),
        );
        s.ui.panel = Some(app::AppPanel::Overlay);
        s.manager.desktop.options.mode = app::overlay::Mode::Layers;
        s.manager.desktop.options.enabled = true;
        s.manager.desktop.options.speed.mode = app::overlay::SpeedMode::Typing;
        s.manager.desktop.options.keys.mode = app::overlay::KeyMode::Shortcuts;
        s.manager.desktop.options.layer.background = app::overlay::Background::Custom([26, 32, 56]);
    }),
    ("virtual", |s| s.ui.choosing_virtual = true),
    ("virtual-dygma", |s| {
        s.ui.choosing_virtual = true;
        s.ui.model_brand = keyboards::find("dygma", "defy").map(|board| board.vendor);
    }),
);

fn capture_tab(s: &mut State, event: &rune::KeyEvent, _: &mut rune::Tx) -> bool {
    let mods = &event.mods;
    event.key == rune::Key::Tab
        && (s.record_key(event) || !(mods.ctrl || mods.alt || mods.cmd || mods.logo))
}

pub fn app_spec() -> rune::AppSpec<State> {
    rune::AppSpec {
        scenes: SCENES,
        fonts: &[
            include_bytes!("../assets/fonts/LibreFranklin-Medium.ttf"),
            include_bytes!("../assets/fonts/LibreFranklin-SemiBold.ttf"),
            include_bytes!("../assets/fonts/LibreFranklin-Bold.ttf"),
        ],
        families: ("Libre Franklin", "ui-monospace"),
        poll: Some(poll),
        on_key: Some(|s, event, _| s.record_key(event)),
        ..rune::AppSpec::new(brand::NAME, (1360.0, 900.0), State::new, ui::view)
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    let language = app::panel::load_language();
    i18n::apply(language);
    #[cfg(not(target_arch = "wasm32"))]
    let args = {
        use clap::Parser;
        let args = app::startup::Args::parse();
        if !args.should_run() {
            return;
        }
        args
    };
    let appearance = app::panel::load_appearance();
    let app = rune::App::new(app_spec())
        .on_key_capture(capture_tab)
        .color_scheme(appearance.scheme());
    #[cfg(not(target_arch = "wasm32"))]
    let app = app.titlebar(ui::window::TITLEBAR);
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
    #[cfg(not(target_arch = "wasm32"))]
    let (app, desktop, hidden, manual) = {
        let hidden = args.hidden() && !rune::is_headless();
        let (app, desktop, hidden) = app::overlay::attach(app.args(args.rune), hidden);
        let mut startup = (!hidden).then(|| handle.clone());
        let app = app.on_ready(move |_| {
            if let Some(handle) = startup.take() {
                handle.update(|state, _| start_devices(state));
            }
        });
        let app = app.on_open_args(|s, launch, _| {
            if !launch
                .args
                .iter()
                .any(|a| a == "--login" || a == "--start-in-tray")
                && let Some(handle) = &s.handle
            {
                handle.open();
            }
        });
        (app, desktop, hidden, !args.login && !args.allow_multiple)
    };
    app.init(move || {
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut state = State {
            manager: app::manager::Manager {
                picker_layout: app::panel::load_layout(),
                updates: app::updates::Updates::load(),
                appearance,
                language,
                #[cfg(not(target_arch = "wasm32"))]
                desktop,
                ..Default::default()
            },
            handle: Some(handle.clone()),
            ..State::new()
        };
        #[cfg(target_arch = "wasm32")]
        state.resume_install();
        #[cfg(not(target_arch = "wasm32"))]
        {
            state.overlay_displays(rune::displays());
            state.load_startup(manual);
            if hidden {
                start_devices(&mut state);
            } else {
                state.scan_keyboards();
            }
        }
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

#[cfg(not(target_arch = "wasm32"))]
fn start_devices(state: &mut State) {
    if let Some(handle) = state.handle.clone()
        && let Err(err) = device::native::watch(handle)
    {
        state.notify(
            app::Tone::Bad,
            tr!("lib.automatic_detection_failed", err = err),
        );
    }
    if state.page == Page::Layout && !state.ui.choosing_virtual && !state.port.is_open() {
        state.manager.found.clear();
        state.connect();
    }
}
