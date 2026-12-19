#![forbid(unsafe_code)]

pub mod device;
mod theme;
mod view;
#[cfg(target_arch = "wasm32")]
mod web;

use device::LensEvent;
pub use view::view;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Devices,
    Layout,
    Macros,
    Superkeys,
    Combos,
    Wireless,
    Firmware,
    Preferences,
}

impl Page {
    pub const ALL: [Page; 8] = [
        Page::Devices,
        Page::Layout,
        Page::Macros,
        Page::Superkeys,
        Page::Combos,
        Page::Wireless,
        Page::Firmware,
        Page::Preferences,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Page::Devices => "Keyboards",
            Page::Layout => "Layout editor",
            Page::Macros => "Macros",
            Page::Superkeys => "Superkeys",
            Page::Combos => "Combos",
            Page::Wireless => "Wireless",
            Page::Firmware => "Firmware update",
            Page::Preferences => "Preferences",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Link {
    /// This build or browser cannot reach the device.
    #[default]
    Unsupported,
    Idle,
    Waiting,
    Connected(String),
    Failed(String),
}

pub struct State {
    pub page: Page,
    pub keyboard: Link,
    pub loader: Link,
    pub layer: Option<u8>,
    pub events: Vec<String>,
    /// The configuration interface description, when the firmware has one.
    pub device: Option<config_client::Device>,
    pub edit_layer: u8,
    pub keys: Vec<u16>,
    pub selected: Option<usize>,
    pub code: rune::TextEdit,
    pub name: rune::TextEdit,
    pub status: String,
    #[cfg(target_arch = "wasm32")]
    handle: Option<rune::AppHandle<State>>,
}

const EVENTS: usize = 40;

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    pub fn new() -> Self {
        #[cfg(target_arch = "wasm32")]
        let (keyboard, loader) = (web::hid_link(), web::serial_link());
        #[cfg(not(target_arch = "wasm32"))]
        let (keyboard, loader) = (Link::Unsupported, Link::Unsupported);
        Self {
            page: Page::default(),
            keyboard,
            loader,
            layer: None,
            events: Vec::new(),
            device: None,
            edit_layer: 0,
            keys: Vec::new(),
            selected: None,
            code: rune::TextEdit::new(""),
            name: rune::TextEdit::new(""),
            status: String::new(),
            #[cfg(target_arch = "wasm32")]
            handle: None,
        }
    }

    pub fn note(&mut self, line: String) {
        if self.events.len() == EVENTS {
            self.events.remove(0);
        }
        self.events.push(line);
    }

    pub fn config_event(&mut self, event: config_protocol::Event) {
        match event {
            config_protocol::Event::Layer(layer) => self.lens(LensEvent::Layer(layer)),
            config_protocol::Event::Lens { kind, value } => {
                self.lens(LensEvent::Other { kind, value })
            }
            config_protocol::Event::Save(state) => self.status = format!("Save {state:?}"),
        }
    }

    pub fn lens(&mut self, event: LensEvent) {
        if let LensEvent::Layer(layer) = event {
            self.layer = Some(layer);
        }
        self.note(event.describe());
    }

    pub fn connect_keyboard(&mut self) {
        #[cfg(target_arch = "wasm32")]
        if let Some(handle) = self.handle.clone() {
            self.keyboard = Link::Waiting;
            web::connect_keyboard(handle);
        }
    }

    /// Positions per layer, from the description.
    pub fn layer_keys(&self) -> usize {
        self.device
            .as_ref()
            .map_or(0, |d| usize::from(d.rows) * usize::from(d.columns))
    }

    pub fn show_layer(&mut self, layer: u8) {
        self.edit_layer = layer;
        self.selected = None;
        #[cfg(target_arch = "wasm32")]
        if let Some(handle) = self.handle.clone() {
            web::load_layer(handle, layer, self.layer_keys());
        }
    }

    pub fn select(&mut self, index: usize) {
        self.selected = Some(index);
        let code = self.keys.get(index).copied().unwrap_or(0);
        self.code = rune::TextEdit::new(code.to_string());
    }

    pub fn apply_code(&mut self) {
        let (Some(index), Ok(code)) = (self.selected, self.code.text.trim().parse::<u16>()) else {
            self.status = "Enter a key code from 0 to 65535".into();
            return;
        };
        let position = usize::from(self.edit_layer) * self.layer_keys() + index;
        #[cfg(target_arch = "wasm32")]
        if let Some(handle) = self.handle.clone() {
            web::write_key(handle, position, code, self.edit_layer, self.layer_keys());
        }
        let _ = position;
        if let Some(slot) = self.keys.get_mut(index) {
            *slot = code;
        }
    }

    pub fn apply_name(&mut self) {
        let name = self.name.text.trim().to_owned();
        let limit = self
            .device
            .as_ref()
            .map_or(0, |d| usize::from(d.layer_name_bytes));
        if name.len() > limit {
            self.status = format!("Layer names fit {limit} bytes.");
            return;
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(handle) = self.handle.clone() {
            web::write_layer_name(handle, self.edit_layer, name);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = name;
    }

    pub fn save(&mut self) {
        self.status = "Saving".into();
        #[cfg(target_arch = "wasm32")]
        if let Some(handle) = self.handle.clone() {
            web::save(handle);
        }
    }

    pub fn identify_loader(&mut self) {
        #[cfg(target_arch = "wasm32")]
        if let Some(handle) = self.handle.clone() {
            self.loader = Link::Waiting;
            web::identify_loader(handle);
        }
    }
}

/// A connected keyboard after a few layer changes, for snapshots and tests.
pub fn demo(s: &mut State) {
    s.keyboard = Link::Connected("DEFY 35ef:0012".into());
    s.loader = Link::Idle;
    s.note("Opened DEFY 35ef:0012".into());
    for layer in [1, 2, 0] {
        s.lens(LensEvent::Layer(layer));
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    let spec = rune::AppSpec::<State> {
        scenes: &[("connected", demo), ("layout", |s| s.page = Page::Layout)],
        ..rune::AppSpec::new("Configurator", (1100.0, 720.0), State::new, view::view)
    };
    let app = rune::App::new(spec);
    #[cfg(target_arch = "wasm32")]
    let app = {
        let handle = app.handle();
        let watch = handle.clone();
        app.on_ready(move |_| {
            web::watch_disconnects(watch.clone());
        })
        .init(move || State {
            handle: Some(handle.clone()),
            ..State::new()
        })
    };
    app.run();
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn runtime(state: State) -> Runtime<State> {
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut rt = Runtime::new(state, view::view, (1100.0, 720.0), env);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn navigation_switches_pages() {
        let mut rt = runtime(State::new());
        let (x, y) = rt.find("nav/Macros").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.page, Page::Macros);
    }

    #[test]
    fn layer_events_update_the_active_layer_and_log() {
        let mut state = State::new();
        demo(&mut state);
        assert_eq!(state.layer, Some(0));
        assert_eq!(state.events.last().unwrap(), "Layer 1 active");
        let rt = runtime(state);
        assert!(rt.find("connect-keyboard").is_some());
    }

    #[test]
    fn the_event_log_is_bounded() {
        let mut state = State::new();
        for i in 0..100 {
            state.note(format!("{i}"));
        }
        assert_eq!(state.events.len(), EVENTS);
        assert_eq!(state.events[0], "60");
    }
}
