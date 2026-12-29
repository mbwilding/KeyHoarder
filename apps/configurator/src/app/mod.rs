//! Application state. Views read it; handlers call its methods, which talk to the keyboard
//! through the [`Port`] and update the state when replies arrive.

mod backup;
pub(crate) mod colour;
mod edit;
pub(crate) mod flash;
pub(crate) mod install;
mod keyboard;
pub(crate) mod manager;
#[cfg(test)]
mod migration;
mod notice;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod overlay;
pub(crate) mod panel;
mod session;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod startup;
pub(crate) mod updates;

pub use flash::{Firmware, FirmwareStatus, Flash};
pub use keyboard::Keyboard;

use crate::device::Port;
use crate::ui::components::{keyboard::KeyDrag, picker::PickerTab};
use crate::ui::pages::macros::StepDrag;
use rune::TextEdit;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Devices,
    Layout,
    Preferences,
    Firmware,
}

impl Page {
    pub const ALL: [Page; 4] = [
        Page::Devices,
        Page::Layout,
        Page::Firmware,
        Page::Preferences,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Page::Devices => tr!("app.home"),
            Page::Layout => tr!("app.layout_editor"),
            Page::Preferences => tr!("app.settings"),
            Page::Firmware => tr!("app.firmware_update"),
        }
    }

    /// Whether the page edits a connected keyboard.
    pub fn needs_keyboard(self) -> bool {
        !matches!(self, Page::Devices | Page::Firmware)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Idle,
    Connecting,
    Connected(String),
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Good,
    Bad,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrefsTab {
    #[default]
    Keys,
    Mouse,
    Lighting,
    Battery,
    Backups,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialog {
    ClearLayer(u8),
    CopyLayer(u8),
    RestoreDefaults,
}

/// What the Macro Editor's Configure pane adds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MacroAction {
    Record,
    #[default]
    Text,
    Keys,
    Special,
    Delay,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ChordDraft {
    pub base: u16,
    pub mods: u16,
    pub listening: bool,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DesktopPanel {
    App,
    Overlay,
}

/// Selections and text fields of the editors.
pub struct Ui {
    pub expanded: bool,
    pub choosing_virtual: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) desktop_panel: Option<DesktopPanel>,
    pub details: Option<usize>,
    pub model_brand: Option<&'static str>,
    pub model_search: TextEdit,
    pub layer: u8,
    pub pressed_layer: Option<u8>,
    pub key_drag: Option<KeyDrag>,
    pub selected: Option<usize>,
    pub picker: PickerTab,
    pub key_group: crate::ui::components::picker::KeyGroup,
    pub dialog: Option<Dialog>,
    pub renaming: Option<u8>,
    pub layer_name: TextEdit,
    pub custom_code: TextEdit,
    /// Whether the picker shows its raw key code field.
    pub custom_open: bool,
    pub fn_menu: bool,
    pub layout_menu: bool,
    pub theme_menu: bool,
    pub language_menu: bool,
    /// The palette entry the color tools paint with.
    pub color: u8,
    pub(crate) colour_editor: colour::Editor,
    pub macro_index: usize,
    pub macro_step: Option<usize>,
    pub macro_drag: Option<StepDrag>,
    pub macro_action: MacroAction,
    pub macro_recording: bool,
    /// Whether the macro editor is open below the keyboard.
    pub macro_open: bool,
    pub macro_text: TextEdit,
    pub macro_delay: TextEdit,
    /// Which action of the selected key the picker edits.
    pub slot: usize,
    pub chord: usize,
    pub chord_result: Option<ChordDraft>,
    pub prefs: PrefsTab,
    /// Whether the header selector's list is open.
    pub menu: bool,
    pub show_unused_layers: bool,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            expanded: false,
            choosing_virtual: false,
            #[cfg(not(target_arch = "wasm32"))]
            desktop_panel: None,
            details: None,
            model_brand: None,
            model_search: TextEdit::new(""),
            layer: 0,
            pressed_layer: None,
            key_drag: None,
            selected: None,
            picker: PickerTab::default(),
            key_group: Default::default(),
            dialog: None,
            renaming: None,
            layer_name: TextEdit::new(""),
            custom_code: TextEdit::new(""),
            custom_open: false,
            fn_menu: false,
            layout_menu: false,
            theme_menu: false,
            language_menu: false,
            color: 0,
            colour_editor: colour::Editor::default(),
            macro_index: 0,
            macro_step: None,
            macro_drag: None,
            macro_action: MacroAction::default(),
            macro_recording: false,
            macro_open: false,
            macro_text: TextEdit::new(""),
            macro_delay: TextEdit::new("100"),
            slot: 0,
            chord: 0,
            chord_result: None,
            prefs: PrefsTab::default(),
            menu: false,
            show_unused_layers: false,
        }
    }
}

pub struct State {
    pub page: Page,
    pub link: Link,
    pub port: Port,
    pub kb: Option<Keyboard>,
    /// Requests sent and not yet answered.
    pub pending: usize,
    pub(crate) legacy_links: session::LegacyLinks,
    pub loading: bool,
    pub read_progress: (usize, usize),
    pub saving: bool,
    /// The settings as last read clean or saved, which Discard changes writes back.
    pub baseline: Option<Vec<u8>>,
    pub discarding: bool,
    pub ui: Ui,
    pub notice: Option<(Tone, String)>,
    /// The notice is for work still going, so it has no timer.
    pub notice_busy: bool,
    pub notice_clock: notice::Clock,

    pub handle: Option<rune::AppHandle<State>>,
    pub firmware: Option<Firmware>,
    pub flash: Flash,
    pub(crate) install: install::Install,
    /// The settings record taken before an update, compared after it.
    pub flash_before: Option<Vec<u8>>,
    pub flash_target: Option<firmware_installer::Target>,
    /// Firmware for both halves, offered once the Neuron is updated.
    pub next_halves: Option<Firmware>,
    pub half_steps: [Option<firmware_installer::dygma::halves::Step>; 2],
    pub manager: manager::Manager,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) overlay: overlay::Session,
    pub id: usize,
    pub device: Option<crate::device::Found>,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    pub fn new() -> Self {
        Self {
            page: Page::default(),
            link: Link::Idle,
            port: Port::Closed,
            kb: None,
            pending: 0,
            legacy_links: session::LegacyLinks::Off,
            loading: false,
            read_progress: (0, 0),
            saving: false,
            baseline: None,
            discarding: false,
            ui: Ui::default(),
            notice: None,
            notice_busy: false,
            notice_clock: notice::Clock::default(),

            handle: None,
            firmware: None,
            flash: Flash::Idle,
            install: install::Install::default(),
            flash_before: None,
            flash_target: None,
            next_halves: None,
            half_steps: [None; 2],
            manager: manager::Manager::default(),
            #[cfg(not(target_arch = "wasm32"))]
            overlay: Default::default(),
            id: manager::next_id(),
            device: None,
        }
    }

    pub fn close_selector(&mut self) {
        self.ui.menu = false;
        self.ui.show_unused_layers = false;
        self.ui.renaming = None;
    }

    pub fn close_menus(&mut self) {
        self.manager.menu = false;
        self.close_selector();
        self.ui.fn_menu = false;
        self.ui.layout_menu = false;
        self.ui.theme_menu = false;
        self.ui.language_menu = false;
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn open_panel(&mut self, panel: DesktopPanel) {
        self.close_menus();
        self.stop_capture();
        self.ui.macro_recording = false;
        self.ui.desktop_panel = Some(panel);
        match panel {
            DesktopPanel::App => self.load_startup(false),
            DesktopPanel::Overlay => self.overlay_displays(rune::displays()),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn close_panel(&mut self) {
        self.ui.desktop_panel = None;
        self.close_menus();
        self.cancel_overlay_preview();
    }

    pub fn go(&mut self, page: Page) {
        if page == Page::Devices && self.ready().is_some() {
            return self.go_home();
        }
        self.navigate(page);
    }

    fn navigate(&mut self, page: Page) {
        self.stop_capture();
        if self.page == Page::Firmware && page != Page::Firmware && self.install.target.is_some() {
            self.cancel_install();
        }
        if self.page == Page::Firmware && page != Page::Firmware {
            self.cancel_flash();
        }
        self.page = page;
        self.ui.choosing_virtual = false;
        #[cfg(not(target_arch = "wasm32"))]
        if self.ui.desktop_panel.is_some() {
            self.close_panel();
        }
        self.ui.model_brand = None;
        self.ui.model_search = TextEdit::new("");
        self.ui.dialog = None;
        self.close_menus();
        self.close_macros();
    }

    /// The keyboard once every setting has been read.
    pub fn ready(&self) -> Option<&Keyboard> {
        self.kb.as_ref().filter(|_| !self.loading)
    }
}
