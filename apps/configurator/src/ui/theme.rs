//! KeyHoarder colours and typography.

use rune::{Color, ColorScheme, TextStyle};

pub const TITLE: TextStyle = TextStyle::new(20.0, 600.0);
pub const HEADING: TextStyle = TextStyle::new(15.0, 600.0);
pub const BODY: TextStyle = TextStyle::new(13.0, 500.0);
pub const STRONG: TextStyle = TextStyle::new(14.0, 600.0);
pub const SMALL: TextStyle = TextStyle::new(12.0, 600.0);
pub const TOOL: TextStyle = TextStyle::new(13.0, 600.0);
pub const TINY: TextStyle = TextStyle::new(10.0, 600.0);
pub const BIG: TextStyle = TextStyle::new(24.0, 600.0);

pub const RADIUS: f32 = 6.0;
pub const CARD_RADIUS: f32 = 6.0;

pub struct Palette {
    pub on_dark: Color,
    pub shadow: Color,
    pub selection: Color,
    pub led_hover: Color,
    pub dark: bool,
    pub primary: Color,
    pub page: Color,
    pub sidebar: Color,
    pub card: Color,
    pub panel: Color,
    pub raised: Color,
    pub line: Color,
    pub text: Color,
    pub soft: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub detail: Color,
    pub selected: Color,
    pub accent_soft: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
    pub chip: Color,
    pub chip_hover: Color,
    pub key: Color,
    pub key_base: Color,
    pub key_line: Color,
    pub key_outline: Color,
    pub scrim: Color,
    pub gray: Color,
    pub well: Color,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    System,
    #[default]
    Night,
    Storm,
    Moon,
    Day,
    Latte,
    Frappe,
    Macchiato,
    Mocha,
    GitHubDark,
    GitHubLight,
}

struct Swatches {
    surfaces: [u32; 4],
    text: [u32; 2],
    accents: [u32; 3],
    status: [u32; 3],
}

impl Theme {
    pub const ALL: [Self; 11] = [
        Self::System,
        Self::Night,
        Self::Storm,
        Self::Moon,
        Self::Day,
        Self::Latte,
        Self::Frappe,
        Self::Macchiato,
        Self::Mocha,
        Self::GitHubDark,
        Self::GitHubLight,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Night => "Tokyo Night",
            Self::Storm => "Tokyo Storm",
            Self::Moon => "Tokyo Moon",
            Self::Day => "Tokyo Day",
            Self::Latte => "Catppuccin Latte",
            Self::Frappe => "Catppuccin Frappé",
            Self::Macchiato => "Catppuccin Macchiato",
            Self::Mocha => "Catppuccin Mocha",
            Self::GitHubDark => "GitHub Dark",
            Self::GitHubLight => "GitHub Light",
        }
    }

    pub fn scheme(self) -> ColorScheme {
        match self {
            Self::System => ColorScheme::System,
            Self::Day | Self::Latte | Self::GitHubLight => ColorScheme::Light,
            _ => ColorScheme::Dark,
        }
    }

    fn swatches(self) -> Swatches {
        match self {
            Self::Night | Self::System => Swatches {
                surfaces: [0x16161e, 0x1a1b26, 0x292e42, 0x3b4261],
                text: [0xc0caf5, 0x9aa5ce],
                accents: [0x7aa2f7, 0xbb9af7, 0x3d59a1],
                status: [0x9ece6a, 0xe0af68, 0xf7768e],
            },
            Self::Storm => Swatches {
                surfaces: [0x1f2335, 0x24283b, 0x323950, 0x495273],
                text: [0xc0caf5, 0xa9b1d6],
                accents: [0x7aa2f7, 0x7dcfff, 0x3d59a1],
                status: [0x9ece6a, 0xe0af68, 0xf7768e],
            },
            Self::Moon => Swatches {
                surfaces: [0x1e2030, 0x222436, 0x2f334d, 0x494e72],
                text: [0xc8d3f5, 0xa1acd4],
                accents: [0x82aaff, 0xc099ff, 0x3e68d7],
                status: [0xc3e88d, 0xffc777, 0xff757f],
            },
            Self::Day => Swatches {
                surfaces: [0xe1e2e7, 0xf3f4fa, 0xe4e8f3, 0xbcc4d6],
                text: [0x283457, 0x515e7d],
                accents: [0x3760bf, 0x7943bd, 0x315fbd],
                status: [0x49672d, 0x815b25, 0xc32452],
            },
            Self::Latte => Swatches {
                surfaces: [0xe6e9ef, 0xeff1f5, 0xdce0e8, 0xbcc0cc],
                text: [0x4c4f69, 0x5c5f77],
                accents: [0x1e66f5, 0x8839ef, 0x1c58d0],
                status: [0x35752b, 0x895817, 0xc31740],
            },
            Self::Frappe => Swatches {
                surfaces: [0x292c3c, 0x303446, 0x414559, 0x575b70],
                text: [0xc6d0f5, 0xb5bfe2],
                accents: [0x8caaee, 0xca9ee6, 0x425fb1],
                status: [0xa6d189, 0xe5c890, 0xe78284],
            },
            Self::Macchiato => Swatches {
                surfaces: [0x1e2030, 0x24273a, 0x363a4f, 0x494d64],
                text: [0xcad3f5, 0xa5adcb],
                accents: [0x8aadf4, 0xc6a0f6, 0x425eb7],
                status: [0xa6da95, 0xeed49f, 0xed8796],
            },
            Self::Mocha => Swatches {
                surfaces: [0x181825, 0x1e1e2e, 0x313244, 0x45475a],
                text: [0xcdd6f4, 0xa6adc8],
                accents: [0x89b4fa, 0xcba6f7, 0x405eb8],
                status: [0xa6e3a1, 0xf9e2af, 0xf38ba8],
            },
            Self::GitHubDark => Swatches {
                surfaces: [0x0d1117, 0x151b23, 0x262e38, 0x3d444d],
                text: [0xf0f6fc, 0x9faab7],
                accents: [0x58a6ff, 0x79c0ff, 0x0969da],
                status: [0x3fb950, 0xe3b341, 0xff7b72],
            },
            Self::GitHubLight => Swatches {
                surfaces: [0xf6f8fa, 0xffffff, 0xeff2f5, 0xd1d9e0],
                text: [0x1f2328, 0x59636e],
                accents: [0x0969da, 0x0550ae, 0x0969da],
                status: [0x1a7f37, 0x9a6700, 0xcf222e],
            },
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn update_browser(self, system_dark: bool) {
        use std::cell::Cell;
        thread_local! {
            static LAST: Cell<Option<Theme>> = const { Cell::new(None) };
        }
        let theme = self.resolved(system_dark);
        if LAST.replace(Some(theme)) != Some(theme)
            && let Some(meta) = web_sys::window()
                .and_then(|window| window.document())
                .and_then(|doc| doc.get_element_by_id("theme-colour"))
        {
            let colour = theme.swatches().surfaces[0];
            let _ = meta.set_attribute("content", &format!("#{colour:06x}"));
        }
    }

    fn resolved(self, system_dark: bool) -> Self {
        match self {
            Self::System if system_dark => Self::Night,
            Self::System => Self::Day,
            other => other,
        }
    }

    pub fn palette(self, system_dark: bool) -> Palette {
        let dark = self.scheme().is_dark(system_dark);
        let swatches = self.resolved(system_dark).swatches();
        let colour = |rgb: u32| Color::srgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
        let [page, card, chip, line] = swatches.surfaces.map(colour);
        let [text, muted] = swatches.text.map(colour);
        let [accent, detail, primary] = swatches.accents.map(colour);
        let [good, warn, bad] = swatches.status.map(colour);
        let key = if dark { chip.mix(line, 0.55) } else { muted };
        Palette {
            dark,
            page,
            card,
            chip,
            line,
            text,
            muted,
            accent,
            detail,
            primary,
            good,
            warn,
            bad,
            on_dark: Color::WHITE,
            shadow: Color::BLACK,
            selection: accent,
            led_hover: Color::WHITE.alpha(0.25),
            sidebar: if dark {
                page.mix(Color::BLACK, 0.35)
            } else {
                card
            },
            panel: card.mix(chip, 0.42),
            raised: if dark { card.mix(chip, 0.65) } else { card },
            soft: text.mix(muted, 0.36),
            faint: muted.mix(card, if dark { 0.24 } else { 0.02 }),
            accent_soft: accent.mix(text, if dark { 0.46 } else { 0.52 }),
            selected: card.mix(accent, if dark { 0.10 } else { 0.17 }),
            chip_hover: chip.mix(line, 0.63),
            key,
            key_base: if dark {
                chip
            } else {
                muted.mix(Color::BLACK, 0.42)
            },
            key_line: key.mix(muted, 0.2),
            key_outline: colour(0x0d1117).alpha(0.94),
            scrim: page
                .mix(Color::BLACK, 0.93)
                .alpha(if dark { 0.75 } else { 0.42 }),
            gray: line,
            well: page,
        }
    }
}

#[test]
fn readable_labels_in_every_theme() {
    fn luminance(c: Color) -> f32 {
        0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
    }
    for choice in Theme::ALL {
        let p = choice.palette(true);
        for (ink, fill) in [
            (p.text, p.chip),
            (p.soft, p.page),
            (p.muted, p.card),
            (p.accent_soft, p.selected),
            (p.on_dark, p.primary),
            (p.good, p.card),
            (p.warn, p.card),
            (p.bad, p.card),
        ] {
            let (a, b) = (luminance(ink), luminance(fill));
            let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(contrast >= 4.5, "{choice:?} contrast {contrast}");
        }
    }
}

impl Palette {
    pub fn kit(&self) -> rune_kit::Kit {
        let mut kit = rune_kit::Kit::neutral(self.dark);
        kit.c.page = self.page;
        kit.c.bg_base = self.card;
        kit.c.bg_deep = self.well;
        kit.c.layer_01 = self.well;
        kit.c.layer_02 = self.panel;
        kit.c.bg_accent = self.primary;
        kit.c.text_base = self.text;
        kit.c.text_muted = self.muted;
        kit.c.text_faint = self.faint;
        kit.c.border_weak = self.line;
        kit.c.border_base = self.line;
        kit.c.border_strong = self.accent;
        kit.c.border_focus = self.accent;
        kit
    }
}
