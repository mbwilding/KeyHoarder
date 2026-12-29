//! Platform names and symbols for keyboard modifiers.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Os {
    Linux,
    Mac,
    Windows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SuperKey {
    pub short: &'static str,
    pub name: &'static str,
}

impl Os {
    /// Reads a browser user agent. Phones and tablets count as their desktop relatives.
    pub fn from_user_agent(agent: &str) -> Self {
        let agent = agent.to_ascii_lowercase();
        if agent.contains("windows") {
            Self::Windows
        } else if ["mac os", "macintosh", "iphone", "ipad"]
            .iter()
            .any(|name| agent.contains(name))
        {
            Self::Mac
        } else {
            Self::Linux
        }
    }

    pub fn super_key(self) -> SuperKey {
        match self {
            Self::Linux => SuperKey {
                short: "Super",
                name: "Super",
            },
            Self::Windows => SuperKey {
                short: "Win",
                name: "Windows",
            },
            Self::Mac => SuperKey {
                short: "Cmd",
                name: "Command",
            },
        }
    }
}

/// A modifier key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Modifier {
    Control,
    Shift,
    Alt,
    Os,
}

impl Modifier {
    /// Reads a key legend such as `L Ctrl` or `Right Alt` into the side it names and the modifier.
    pub fn from_label(label: &str) -> Option<(&'static str, Self)> {
        let label = label.to_ascii_uppercase();
        let (side, name) = match label.split_once(' ') {
            Some(("L" | "LEFT", name)) => ("L", name),
            Some(("R" | "RIGHT", name)) => ("R", name),
            Some(_) => return None,
            None => ("", label.as_str()),
        };
        let key = current().super_key();
        Some(match name {
            "CTRL" | "CONTROL" => (side, Self::Control),
            "SHIFT" => (side, Self::Shift),
            "ALT" => (side, Self::Alt),
            _ if name.eq_ignore_ascii_case(key.short) || name.eq_ignore_ascii_case(key.name) => {
                (side, Self::Os)
            }
            _ => return None,
        })
    }
}

pub(crate) const OPTION_PATH: &str = "M3 7h6l6 10h6M14 7h7";

impl Os {
    pub fn icon(self, modifier: Modifier) -> Option<Glyph> {
        match (modifier, self) {
            (Modifier::Alt, Self::Mac) => Some(Glyph {
                path: OPTION_PATH,
                size: [24.0, 24.0],
            }),
            _ => None,
        }
    }
}

/// SVG path data with its view box.
#[derive(Clone, Copy)]
pub struct Glyph {
    pub path: &'static str,
    pub size: [f32; 2],
}

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn desktop_os(agent: &str) -> Option<Os> {
    let ua = agent.to_ascii_lowercase();
    if ["android", "iphone", "ipad", "mobile", "cros"]
        .iter()
        .any(|s| ua.contains(s))
    {
        return None;
    }
    match Os::from_user_agent(&ua) {
        Os::Linux if !ua.contains("linux") => None,
        os => Some(os),
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn browser_agent() -> &'static str {
    static AGENT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        web_sys::window()
            .and_then(|w| w.navigator().user_agent().ok())
            .unwrap_or_default()
            .to_ascii_lowercase()
    })
}

pub(crate) fn linux_desktop() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        static LINUX: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *LINUX.get_or_init(|| desktop_os(browser_agent()) == Some(Os::Linux))
    }
    #[cfg(not(target_arch = "wasm32"))]
    cfg!(target_os = "linux")
}

/// The system this build runs on. In a browser it comes from the user agent.
pub fn current() -> Os {
    #[cfg(target_arch = "wasm32")]
    {
        static OS: std::sync::OnceLock<Os> = std::sync::OnceLock::new();
        *OS.get_or_init(|| Os::from_user_agent(browser_agent()))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if cfg!(target_os = "windows") {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }
}
