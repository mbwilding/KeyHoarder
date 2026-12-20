use super::{State, Tone};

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

fn decode(value: &str) -> Option<f32> {
    value
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|h| h.is_finite() && *h > 0.)
}

#[cfg(not(target_arch = "wasm32"))]
fn path(name: &str) -> Option<std::path::PathBuf> {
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
const HEIGHT: &str = "panel-height";
#[cfg(target_arch = "wasm32")]
const HEIGHT: &str = "configurator.panelHeight";

#[cfg(not(target_arch = "wasm32"))]
const LAYOUT: &str = "picker-layout";
#[cfg(target_arch = "wasm32")]
const LAYOUT: &str = "configurator.pickerLayout";

fn load(name: &str) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    return std::fs::read_to_string(path(name)?).ok();
    #[cfg(target_arch = "wasm32")]
    return storage()?.get_item(name).ok()?;
}

pub fn load_height() -> Option<f32> {
    decode(&load(HEIGHT)?)
}

pub fn load_layout() -> PickerLayout {
    PickerLayout::from_name(&load(LAYOUT).unwrap_or_default())
}

fn store(name: &str, value: &str) -> Option<()> {
    #[cfg(target_arch = "wasm32")]
    return storage()?.set_item(name, value).ok();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let file = path(name)?;
        std::fs::create_dir_all(file.parent()?).ok()?;
        std::fs::write(file, value).ok()
    }
}

impl State {
    pub fn set_picker_layout(&mut self, layout: PickerLayout) {
        self.ui.layout_menu = false;
        self.manager.picker_layout = layout;
        if self.handle.is_some() && store(LAYOUT, layout.name).is_none() {
            self.notify(
                Tone::Info,
                "Picker layout will only be remembered for this session.",
            );
        }
    }

    pub fn resize_panel(&mut self, height: Option<f32>, commit: bool) {
        self.manager.panel_height = height;
        if commit
            && self.handle.is_some()
            && store(HEIGHT, &height.map_or_else(String::new, |h| h.to_string())).is_none()
        {
            self.notify(
                Tone::Info,
                "Panel size will only be remembered for this session.",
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

#[test]
fn invalid_preferences_use_automatic_sizing() {
    assert_eq!(decode("258.5"), Some(258.5));
    for bad in ["NaN", "inf", "-1", "", "0", "bad"] {
        assert_eq!(decode(bad), None);
    }
}
