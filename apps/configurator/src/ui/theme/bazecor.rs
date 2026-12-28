use super::{Gradient, Palette};
use rune::Color;

pub(super) fn dark() -> Palette {
    let rgb = Color::srgb;
    let text = rgb(0xf0f2f4);
    let sidebar = rgb(0x0b0219);
    let gray = rgb(0x57617e);
    let edge = rgb(0x7b869e);
    let primary = rgb(0x6c5ce7);
    let soft = rgb(0xc4c9d5);
    Palette {
        cpu: false,
        dark: true,
        gradient: Gradient {
            start: rgb(0xfe007c),
            end: rgb(0x6b14f9),
            glow: rgb(0x28234a),
            ink: text,
        },
        page: rgb(0x1c1d2c),
        sidebar,
        card: rgb(0x25273b),
        panel: rgb(0x2b2c43),
        raised: rgb(0x303349),
        well: rgb(0x121324).alpha(0.6),
        line: rgb(0x3f425a),
        gray,
        text,
        soft,
        muted: rgb(0x97a0b4),
        faint: rgb(0x6b7794),
        primary,
        accent: primary,
        accent_soft: rgb(0xa29bfe),
        detail: soft,
        selected: primary,
        on_selected: Color::WHITE,
        disabled_primary: edge,
        tool: gray.alpha(0.35),
        tool_hover: gray.alpha(0.25),
        chip: gray.alpha(0.25),
        chip_hover: gray.alpha(0.6),
        tick: text,
        on_dark: Color::WHITE,
        shadow: Color::BLACK,
        led_hover: Color::WHITE.alpha(0.25),
        key: rgb(0x3e485c),
        key_base: rgb(0x282f3e),
        key_line: edge.alpha(0.9),
        key_outline: rgb(0x12141c).alpha(0.94),
        selection: Color::WHITE,
        good: rgb(0x00cec9),
        battery_full: rgb(0x46d987),
        warn: rgb(0xfeca57),
        bad: rgb(0xff6b6b),
        scrim: sidebar.alpha(0.7),
    }
}

pub(super) fn light() -> Palette {
    let rgb = Color::srgb;
    let primary = rgb(0x634cde);
    let violet = rgb(0x5035b8);
    let chip = rgb(0xe9e8f5);
    let hover = rgb(0xdad6f5);
    Palette {
        cpu: false,
        dark: false,
        gradient: Gradient {
            start: rgb(0xd90069),
            end: rgb(0x6b14f9),
            glow: rgb(0xe4ddff),
            ink: Color::WHITE,
        },
        page: rgb(0xf4f4fb),
        sidebar: Color::WHITE,
        card: Color::WHITE,
        panel: rgb(0xf2f1fa),
        raised: Color::WHITE,
        well: rgb(0xebe9fa),
        line: rgb(0xd3d2e5),
        gray: rgb(0xe6e5f1),
        text: rgb(0x222139),
        soft: rgb(0x40425e),
        muted: rgb(0x595c78),
        faint: rgb(0x60637c),
        primary,
        accent: primary,
        accent_soft: violet,
        detail: primary,
        selected: rgb(0xddd6ff),
        on_selected: violet,
        disabled_primary: rgb(0x686a81),
        tool: chip,
        tool_hover: hover,
        chip,
        chip_hover: hover,
        tick: Color::WHITE,
        on_dark: Color::WHITE,
        shadow: Color::BLACK,
        led_hover: Color::WHITE.alpha(0.25),
        key: rgb(0x68718d),
        key_base: rgb(0x414860),
        key_line: rgb(0x515a78),
        key_outline: rgb(0x19172b).alpha(0.94),
        selection: primary,
        good: rgb(0x007672),
        battery_full: rgb(0x167541),
        warn: rgb(0x8c5800),
        bad: rgb(0xbd2152),
        scrim: rgb(0x1c153b).alpha(0.42),
    }
}
