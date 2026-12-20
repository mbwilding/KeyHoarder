//! Colors and type sizes. The values follow the Bazecor dark theme; nothing else is reused.

use rune::{Color, TextStyle};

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
    pub logo_ink: Color,
    pub page: Color,
    pub glow: Color,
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
    pub accent_soft: Color,
    pub pink: Color,
    pub violet: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
    pub chip: Color,
    pub chip_hover: Color,
    pub key: Color,
    pub key_base: Color,
    pub key_hover: Color,
    pub key_line: Color,
    pub key_outline: Color,
    pub scrim: Color,
    pub nav: Color,
    pub gray: Color,
    pub well: Color,
}

const fn rgb(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    (r, g, b)
}

fn c((r, g, b): (u8, u8, u8)) -> Color {
    Color::srgb_u8(r, g, b)
}

pub fn current() -> Palette {
    let gray500 = c(rgb(87, 97, 126));
    Palette {
        on_dark: Color::WHITE,
        shadow: Color::BLACK,
        selection: Color::WHITE,
        led_hover: Color::WHITE.alpha(0.25),
        logo_ink: Color::WHITE,
        page: c(rgb(28, 29, 44)),
        glow: c(rgb(40, 35, 74)),
        sidebar: c(rgb(11, 2, 25)),
        card: c(rgb(37, 39, 59)),
        panel: c(rgb(43, 44, 67)),
        raised: c(rgb(48, 51, 73)),
        line: c(rgb(63, 66, 90)),
        text: c(rgb(240, 242, 244)),
        soft: c(rgb(196, 201, 213)),
        muted: c(rgb(151, 160, 180)),
        faint: c(rgb(107, 119, 148)),
        accent: c(rgb(108, 92, 231)),
        accent_soft: c(rgb(162, 155, 254)),
        pink: c(rgb(254, 0, 124)),
        violet: c(rgb(107, 20, 249)),
        good: c(rgb(0, 206, 201)),
        warn: c(rgb(254, 202, 87)),
        bad: c(rgb(255, 107, 107)),
        chip: gray500.alpha(0.25),
        chip_hover: gray500.alpha(0.6),
        key: c(rgb(62, 72, 92)),
        key_base: c(rgb(40, 47, 62)),
        key_hover: c(rgb(70, 80, 102)),
        key_line: c(rgb(123, 134, 158)).alpha(0.9),
        key_outline: c(rgb(18, 20, 28)).alpha(0.94),
        scrim: c(rgb(11, 2, 25)).alpha(0.7),
        nav: c(rgb(123, 134, 158)),
        gray: gray500,
        well: c(rgb(18, 19, 36)).alpha(0.6),
    }
}
