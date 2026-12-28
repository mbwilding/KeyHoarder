//! KeyHoarder colours and typography.

use rune::{Color, ColorScheme, TextStyle};

mod bazecor;
mod style;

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
    pub cpu: bool,
    pub gradient: Gradient,
    pub tool: Color,
    pub tool_hover: Color,
    pub tick: Color,
    pub on_selected: Color,
    pub disabled_primary: Color,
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
    pub battery_full: Color,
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

#[derive(Clone, Copy)]
pub struct Gradient {
    pub start: Color,
    pub end: Color,
    pub glow: Color,
    pub ink: Color,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}

impl Theme {
    pub const ALL: [Self; 3] = [Self::System, Self::Dark, Self::Light];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => tr!("picker.system"),
            Self::Dark => tr!("theme.dark"),
            Self::Light => tr!("theme.light"),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }

    pub fn from_name(name: &str) -> Self {
        match name.trim() {
            "Dark"
            | "Bazecor"
            | "Tokyo Night"
            | "Tokyo Storm"
            | "Tokyo Moon"
            | "Catppuccin Frappé"
            | "Catppuccin Macchiato"
            | "Catppuccin Mocha"
            | "GitHub Dark" => Self::Dark,
            "Light" | "Tokyo Day" | "Catppuccin Latte" | "GitHub Light" => Self::Light,
            _ => Self::System,
        }
    }

    pub fn scheme(self) -> ColorScheme {
        match self {
            Self::System => ColorScheme::System,
            Self::Dark => ColorScheme::Dark,
            Self::Light => ColorScheme::Light,
        }
    }

    pub fn palette(self, system_dark: bool) -> Palette {
        if self.scheme().is_dark(system_dark) {
            bazecor::dark()
        } else {
            bazecor::light()
        }
    }

    pub fn for_window<S: 'static>(self, cx: &rune::Cx<S>) -> Palette {
        let mut palette = self.palette(cx.system_dark());
        palette.cpu = cx.render_tier() == Some(rune::RenderTier::SoftwareCpu);
        palette
    }
}

#[cfg(target_arch = "wasm32")]
impl Palette {
    pub fn update_browser(&self) {
        use std::cell::Cell;
        thread_local! {
            static LAST: Cell<Option<Color>> = const { Cell::new(None) };
        }
        if LAST.replace(Some(self.page)) == Some(self.page) {
            return;
        }
        let Some(doc) = web_sys::window().and_then(|window| window.document()) else {
            return;
        };
        if let Some(root) = doc.document_element() {
            let _ = root.set_attribute("data-theme", if self.dark { "dark" } else { "light" });
        }
        if let Some(meta) = doc.get_element_by_id("theme-colour") {
            let [r, g, b, _] = self.page.premul_srgb(1.).map(|c| (c * 255.).round() as u8);
            let _ = meta.set_attribute("content", &format!("#{r:02x}{g:02x}{b:02x}"));
        }
    }
}

#[test]
fn readable_labels_in_every_theme() {
    fn luminance(c: Color) -> f32 {
        0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
    }
    fn contrast(ink: Color, fill: Color) -> f32 {
        let (a, b) = (luminance(ink), luminance(fill));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    for choice in [Theme::Dark, Theme::Light] {
        let p = choice.palette(false);
        for (ink, fill) in [
            (p.text, p.chip),
            (p.soft, p.page),
            (p.muted, p.card),
            (p.muted, p.gradient.glow),
            (p.on_selected, p.selected),
            (p.on_selected, p.option_hover(true)),
            (p.accent_soft, p.card),
            (p.on_dark, p.primary),
            (p.good, p.card),
            (p.warn, p.card),
            (p.bad, p.card),
        ] {
            let ratio = contrast(ink, fill);
            assert!(ratio >= 4.5, "{choice:?} contrast {ratio}");
        }
        if !p.dark {
            assert!(contrast(p.muted, p.option_hover(false)) >= 4.5);
            assert!(contrast(p.on_dark, p.accent_soft) >= 4.5);
            for fill in [p.card, p.panel, p.well] {
                assert!(contrast(p.text, fill) >= 4.5);
            }
        }
        let g = p.gradient;
        assert_ne!(g.start, g.end);
        let minimum = match choice {
            Theme::Dark => contrast(Color::srgb(0xf0f2f4), Color::srgb(0xfe007c)),
            _ => 4.5,
        };
        for step in 0..=20 {
            let ratio = contrast(g.ink, g.start.mix(g.end, step as f32 / 20.));
            assert!(ratio >= minimum, "{choice:?} button contrast {ratio}");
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

#[test]
fn saved_themes_keep_their_brightness() {
    for theme in Theme::ALL {
        assert_eq!(Theme::from_name(theme.name()), theme);
    }
    for name in ["", "unknown"] {
        assert_eq!(Theme::from_name(name), Theme::System);
    }
    for name in ["Bazecor", "Tokyo Night", "Catppuccin Mocha", "GitHub Dark"] {
        assert_eq!(Theme::from_name(name), Theme::Dark);
    }
    for name in ["Tokyo Day", "Catppuccin Latte", "GitHub Light\n"] {
        assert_eq!(Theme::from_name(name), Theme::Light);
    }
}

#[test]
fn bazecor_keeps_the_original_glow_gradients_and_key_selection() {
    let p = Theme::Dark.palette(false);
    let pink = Color::srgb(0xfe007c);
    let violet = Color::srgb(0x6b14f9);
    assert_eq!(p.card, Color::srgb(0x25273b));
    assert_eq!(p.gradient.start, pink);
    assert_eq!(p.gradient.end, violet);
    assert_eq!(p.gradient.ink, Color::srgb(0xf0f2f4));
    assert_eq!(p.gradient.glow, Color::srgb(0x28234a));
    assert_eq!(p.selection, Color::WHITE);
    assert_eq!(p.chip, Color::srgb(0x57617e).alpha(0.25));
    let action = p.action_card(true, true);
    assert_eq!(action.vis.border(), pink);
    assert_eq!(action.border_bottom_color(), Some(violet));
    assert_eq!(action.vis.border_width(), 2.);
}
