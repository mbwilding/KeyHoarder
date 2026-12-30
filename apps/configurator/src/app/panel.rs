use super::{State, Tone};
use crate::i18n::{self, LANGUAGE};
use crate::ui::theme::Theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickerLayout {
    pub name: &'static str,
    pub rows: [&'static str; 4],
}

impl PickerLayout {
    pub const ALL: [Self; 4] = [
        Self {
            name: "QWERTY",
            rows: ["1234567890-=", "qwertyuiop[]", "asdfghjkl;'", "zxcvbnm,./"],
        },
        Self {
            name: "Dvorak",
            rows: ["1234567890[]", "',.pyfgcrl/=", "aoeuidhtns-", ";qjkxbmwvz"],
        },
        Self {
            name: "Colemak",
            rows: ["1234567890-=", "qwfpgjluy;[]", "arstdhneio'", "zxcvbkm,./"],
        },
        Self {
            name: "Workman",
            rows: ["1234567890-=", "qdrwbjfup;[]", "ashtgyneoi'", "zxmcvkl,./"],
        },
    ];

    fn from_name(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|l| l.name == name.trim())
            .unwrap_or_default()
    }
}

impl Default for PickerLayout {
    fn default() -> Self {
        Self::ALL[0]
    }
}

#[cfg(target_os = "android")]
pub(super) fn path(name: &str) -> Option<std::path::PathBuf> {
    Some(rune::android::files_dir()?.join(name))
}

#[cfg(desktop)]
pub(super) fn path(name: &str) -> Option<std::path::PathBuf> {
    use std::{env::var_os, path::PathBuf};
    var_os("XDG_CONFIG_HOME")
        .or_else(|| var_os("APPDATA"))
        .map(PathBuf::from)
        .or_else(|| var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .map(|root| root.join("keyboard-configurator").join(name))
}

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

#[cfg(not(target_arch = "wasm32"))]
const LAYOUT: &str = "picker-layout";
#[cfg(target_arch = "wasm32")]
const LAYOUT: &str = "configurator.pickerLayout";

pub(super) fn load(name: &str) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    return std::fs::read_to_string(path(name)?).ok();
    #[cfg(target_arch = "wasm32")]
    return storage()?.get_item(name).ok()?;
}

pub fn load_layout() -> PickerLayout {
    PickerLayout::from_name(&load(LAYOUT).unwrap_or_default())
}

pub(super) fn store(name: &str, value: &str) -> Option<()> {
    #[cfg(target_arch = "wasm32")]
    return storage()?.set_item(name, value).ok();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let file = path(name)?;
        std::fs::create_dir_all(file.parent()?).ok()?;
        std::fs::write(file, value).ok()
    }
}

const APPEARANCE: &str = "keyhoarder.appearance";
const LANGUAGE_PREF: &str = "keyhoarder.language";

pub fn load_language() -> Option<usize> {
    LANGUAGE.find_locale(load(LANGUAGE_PREF)?.trim())
}

pub fn load_appearance() -> Theme {
    let name = load(APPEARANCE).unwrap_or_default();
    let theme = Theme::from_name(&name);
    #[cfg(target_arch = "wasm32")]
    if theme != Theme::System && name != theme.name() {
        let _ = store(APPEARANCE, theme.name());
    }
    theme
}

impl State {
    pub fn set_language(&mut self, choice: Option<usize>) {
        self.ui.language_menu = false;
        self.manager.language = choice;
        i18n::apply(choice);
        #[cfg(desktop)]
        self.sync_overlay();
        let id = choice.map_or("", |_| LANGUAGE.info().id());
        if self.handle.is_some() && store(LANGUAGE_PREF, id).is_none() {
            self.notify(Tone::Info, tr!("language.session_only"));
        }
    }

    pub fn set_appearance(&mut self, choice: Theme, tx: &mut rune::Tx) {
        self.ui.theme_menu = false;
        self.manager.appearance = choice;
        tx.set_color_scheme(choice.scheme());
        if self.handle.is_some() && store(APPEARANCE, choice.name()).is_none() {
            self.notify(
                Tone::Info,
                tr!("panel.appearance_will_only_be_remembered_for_this"),
            );
        }
    }

    pub fn set_picker_layout(&mut self, layout: PickerLayout) {
        self.ui.layout_menu = false;
        self.manager.picker_layout = layout;
        if self.handle.is_some() && store(LAYOUT, layout.name).is_none() {
            self.notify(
                Tone::Info,
                tr!("panel.picker_layout_will_only_be_remembered_for"),
            );
        }
    }
}

#[test]
fn picker_layout_restores_by_name_and_defaults_to_qwerty() {
    for layout in PickerLayout::ALL {
        assert_eq!(PickerLayout::from_name(layout.name), layout);
    }
    for bad in ["", "obsolete"] {
        assert_eq!(PickerLayout::from_name(bad).name, "QWERTY");
    }
}
