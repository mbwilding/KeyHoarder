//! Palette measured from the Bazecor dark theme. Only the values are reused.

use rune::Color;

fn rgb(r: u8, g: u8, b: u8) -> Color {
    rune::hex(&format!("#{r:02x}{g:02x}{b:02x}")).unwrap()
}

pub struct Palette {
    pub page: Color,
    pub sidebar: Color,
    pub card: Color,
    pub raised: Color,
    pub line: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub pink: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
}

pub fn dark() -> Palette {
    Palette {
        page: rgb(23, 20, 37),
        sidebar: rgb(11, 2, 25),
        card: rgb(37, 39, 59),
        raised: rgb(48, 51, 73),
        line: rgb(63, 66, 90),
        text: rgb(240, 242, 244),
        muted: rgb(151, 160, 180),
        accent: rgb(108, 92, 231),
        accent_soft: rgb(162, 155, 254),
        pink: rgb(254, 0, 124),
        good: rgb(0, 206, 201),
        warn: rgb(254, 202, 87),
        bad: rgb(255, 107, 107),
    }
}
