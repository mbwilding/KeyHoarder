//! Application state. Views read it; handlers call its methods, which talk to the keyboard
//! through the [`Port`] and update the state when replies arrive.

mod backup;
mod edit;
mod flash;
mod keyboard;
mod notice;
mod session;

pub use flash::{Firmware, Flash};
pub use keyboard::{Keyboard, Scalar};

use crate::device::Port;
use crate::ui::components::picker::PickerTab;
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
            Page::Devices => "Keyboard Manager",
            Page::Layout => "Layout Editor",
            Page::Preferences => "Settings",
            Page::Firmware => "Firmware Update",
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
    Lighting,
    Wireless,
    Advanced,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialog {
    ClearLayer,
    CopyLayer,
    RenameLayer,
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

/// Which part of a combo the next click edits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ComboFocus {
    #[default]
    Keys,
    Action,
}

/// Selections and text fields of the editors.
pub struct Ui {
    pub layer: u8,
    pub selected: Option<usize>,
    pub picker: PickerTab,
    pub dialog: Option<Dialog>,
    pub layer_name: TextEdit,
    pub custom_code: TextEdit,
    /// Whether the picker shows its raw key code field.
    pub custom_open: bool,
    pub fn_menu: bool,
    /// Whether the Layout Editor paints LED colors instead of mapping keys.
    /// The palette entry the color tools paint with.
    pub color: u8,
    pub color_hex: TextEdit,
    pub hsv: rune_kit::Hsv,
    pub white: u8,
    pub macro_index: usize,
    pub macro_step: Option<usize>,
    pub macro_action: MacroAction,
    pub macro_recording: bool,
    /// Whether the macro editor takes the panel under the keyboard.
    pub macro_open: bool,
    pub macro_text: TextEdit,
    pub macro_delay: TextEdit,
    /// Which action of the selected key the picker edits.
    pub slot: usize,
    /// Whether the shown layer follows the layer the keyboard is on.
    pub follow: bool,
    pub combo: usize,
    pub combo_focus: ComboFocus,
    pub prefs: PrefsTab,
    /// Whether the header selector's list is open.
    pub menu: bool,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            layer: 0,
            selected: None,
            picker: PickerTab::default(),
            dialog: None,
            layer_name: TextEdit::new(""),
            custom_code: TextEdit::new(""),
            custom_open: false,
            fn_menu: false,
            color: 0,
            color_hex: TextEdit::new(""),
            hsv: rune_kit::Hsv::new(0.0, 0.0, 0.0),
            white: 0,
            macro_index: 0,
            macro_step: None,
            macro_action: MacroAction::default(),
            macro_recording: false,
            macro_open: false,
            macro_text: TextEdit::new(""),
            macro_delay: TextEdit::new("100"),
            slot: 0,
            follow: false,
            combo: 0,
            combo_focus: ComboFocus::default(),
            prefs: PrefsTab::default(),
            menu: false,
        }
    }
}

const EVENTS: usize = 40;

pub struct State {
    pub page: Page,
    pub link: Link,
    pub port: Port,
    pub kb: Option<Keyboard>,
    /// Requests sent and not yet answered.
    pub pending: usize,
    pub loading: bool,
    pub saving: bool,
    /// The settings as last read clean or saved, which Discard changes writes back.
    pub baseline: Option<Vec<u8>>,
    pub discarding: bool,
    pub ui: Ui,
    pub notice: Option<(Tone, String)>,
    /// The notice is for work still going, so it has no timer.
    pub notice_busy: bool,
    pub notice_clock: notice::Clock,
    pub events: Vec<String>,
    pub handle: Option<rune::AppHandle<State>>,
    pub firmware: Option<Firmware>,
    pub flash: Flash,
    /// The settings record taken before an update, compared after it.
    pub flash_before: Option<Vec<u8>>,
    /// Keyboards to choose from when a scan finds more than one.
    #[cfg(not(target_arch = "wasm32"))]
    pub found: Vec<crate::device::native::Found>,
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
            loading: false,
            saving: false,
            baseline: None,
            discarding: false,
            ui: Ui::default(),
            notice: None,
            notice_busy: false,
            notice_clock: notice::Clock::default(),
            events: Vec::new(),
            handle: None,
            firmware: None,
            flash: Flash::Idle,
            flash_before: None,
            #[cfg(not(target_arch = "wasm32"))]
            found: Vec::new(),
        }
    }

    pub fn note(&mut self, line: impl Into<String>) {
        if self.events.len() == EVENTS {
            self.events.remove(0);
        }
        self.events.push(line.into());
    }

    pub fn go(&mut self, page: Page) {
        // The keyboard view shows held keys, so the keyboard reports them while it is open.
        let watched = self.page == Page::Layout;
        self.page = page;
        self.ui.dialog = None;
        self.ui.menu = false;
        self.close_macros();
        if watched != (page == Page::Layout) {
            self.watch_keys(page == Page::Layout);
        }
    }

    /// The keyboard once every setting has been read.
    pub fn ready(&self) -> Option<&Keyboard> {
        self.kb.as_ref().filter(|_| !self.loading)
    }
}
