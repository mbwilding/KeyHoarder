//! The operating system the app runs on, which decides how the OS key is drawn.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Os {
    Linux,
    Mac,
    Windows,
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

    /// The mark drawn on the OS key.
    pub fn super_icon(self) -> Glyph {
        match self {
            Self::Windows => Glyph {
                path: include_str!("../assets/icons/windows.path"),
                size: [1024.0, 1024.0],
                filled: true,
            },
            Self::Mac => Glyph {
                path: "M9 9h6v6H9zM9 9V6.5A2.5 2.5 0 1 0 6.5 9zM15 9V6.5A2.5 2.5 0 1 1 17.5 9zM9 15v2.5A2.5 2.5 0 1 1 6.5 15zM15 15v2.5A2.5 2.5 0 1 0 17.5 15z",
                size: [24.0, 24.0],
                filled: false,
            },
            Self::Linux => Glyph {
                path: include_str!("../assets/icons/linux.path"),
                size: [448.0, 512.0],
                filled: true,
            },
        }
    }
}

/// A modifier key, drawn as a symbol.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Modifier {
    Control,
    Shift,
    Alt,
    Os,
}

impl Modifier {
    /// Reads a key legend such as `L CTRL` or `ALTGR` into the side it names and the modifier.
    pub fn from_label(label: &str) -> Option<(&'static str, Self)> {
        let label = label.to_ascii_uppercase();
        let (side, name) = match label.split_once(' ') {
            Some(("L" | "LEFT", name)) => ("L", name),
            Some(("R" | "RIGHT", name)) => ("R", name),
            Some(_) => return None,
            None => ("", label.as_str()),
        };
        Some(match name {
            "CTRL" | "CONTROL" => (side, Self::Control),
            "SHIFT" => (side, Self::Shift),
            "ALT" => (side, Self::Alt),
            "ALTGR" => ("R", Self::Alt),
            "OS" => (side, Self::Os),
            _ => return None,
        })
    }
}

impl Os {
    /// The symbol this system's keyboards use for a modifier.
    pub fn icon(self, modifier: Modifier) -> Glyph {
        let stroked = |path| Glyph {
            path,
            size: [24.0, 24.0],
            filled: false,
        };
        match (modifier, self) {
            (Modifier::Os, _) => self.super_icon(),
            (Modifier::Shift, _) => stroked("M12 4l8 9h-4.5v6h-7v-6H4z"),
            (Modifier::Control, _) => stroked("M6 12l6-6 6 6"),
            (Modifier::Alt, Self::Mac) => stroked("M3 7h6l6 10h6M14 7h7"),
            (Modifier::Alt, _) => stroked("M3 17h5l6-10h6M17 4l3 3-3 3M14 17h6"),
        }
    }
}

/// SVG path data with its view box, either filled or stroked.
#[derive(Clone, Copy)]
pub struct Glyph {
    pub path: &'static str,
    pub size: [f32; 2],
    pub filled: bool,
}

/// The system this build runs on. In a browser it comes from the user agent.
pub fn current() -> Os {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.navigator().user_agent().ok())
            .map_or(Os::Linux, |agent| Os::from_user_agent(&agent))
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
