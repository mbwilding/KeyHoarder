//! Cards, section headings, dialogs and messages.

use super::controls::Scroll;
use crate::app::{State, Tone};
use crate::ui::theme::{self, Palette};
use rune::{El, col, el, row, text};

pub fn keyboard_entry(
    p: &Palette,
    key: &str,
    board: Option<&keyboards::Keyboard>,
    name: &str,
    subtitle: &str,
    button: &str,
    run: impl Fn(&mut State) + 'static,
) -> El {
    let narrow = crate::ui::narrow();
    let mut item = p
        .frame(row(), p.line)
        .key(key)
        .role("button")
        .label(format!("{button} {name}"))
        .focusable(true)
        .w_full()
        .items_center()
        .gap(if narrow { 10. } else { 24. })
        .padding(if narrow { 14. } else { 20. })
        .radius(12.)
        .fill(p.card)
        .hover_fill(p.surface_hover())
        .on_press(run);
    if crate::ui::room() >= 520.
        && let Some(layout) = board
    {
        item = item.child(
            el().size(
                if narrow { 118. } else { 180. },
                if narrow { 62. } else { 88. },
            )
            .center()
            .radius(8.)
            .fill(p.well)
            .child(super::keyboard::thumbnail(
                p,
                layout,
                if narrow { [106., 52.] } else { [148., 72.] },
                None,
            )),
        );
    }
    item.child(
        col()
            .grow(1.)
            .shrink()
            .gap(6.)
            .child(
                text(name)
                    .font(if narrow { theme::HEADING } else { theme::TITLE })
                    .color(p.text)
                    .wrap(),
            )
            .child(text(subtitle).font(theme::BODY).color(p.muted).wrap()),
    )
    .child(if p.dark {
        el().px(14.)
            .h(36.)
            .center()
            .radius(theme::RADIUS)
            .fill(p.accent.alpha(0.2))
            .child(text(button).font(theme::STRONG).color(p.accent_soft))
    } else {
        row()
            .items_center()
            .gap(6.)
            .child(text(button).font(theme::TOOL).color(p.accent_soft))
            .child(
                el().size(16., 16.).shape(
                    rune::Shape::new()
                        .stroke_svg("M6 3l5 5-5 5", 1.6, rune::LineCap::Round, p.accent_soft)
                        .view_box(16., 16.),
                ),
            )
    })
}

pub fn alert(p: &Palette, title: &str, detail: &str) -> El {
    let accent = p.bad;
    row()
        .w_full()
        .gap(12.)
        .padding(14.)
        .radius(theme::CARD_RADIUS)
        .fill(p.card.mix(accent, if p.dark { 0.04 } else { 0.08 }))
        .border(1., p.card.mix(accent, 0.65))
        .child(
            el().size(22., 22.)
                .center()
                .radius(11.)
                .border(2., accent)
                .child(text("!").font(theme::HEADING).color(accent)),
        )
        .child(
            col()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .gap(5.)
                .child(
                    text(title)
                        .font(theme::HEADING)
                        .color(if p.dark {
                            accent.mix(p.text, 0.18)
                        } else {
                            accent
                        })
                        .wrap(),
                )
                .child(text(detail).font(theme::BODY).color(p.text).wrap().w_full()),
        )
}

pub fn card(p: &Palette, title: &str, body: El) -> El {
    let mut c = p
        .frame(col(), p.line)
        .w_full()
        .padding(14.)
        .gap(12.0)
        .radius(theme::CARD_RADIUS)
        .fill(p.card);
    if !title.is_empty() {
        let mut head = row().gap(10.0).items_center();
        if let Some(path) = icon(title) {
            head = head.child(
                el().size(22.0, 22.0).shape(
                    rune::Shape::new()
                        .stroke_svg(path, 1.5, rune::LineCap::Round, p.detail)
                        .view_box(24.0, 24.0),
                ),
            );
        }
        c = c.child(head.child(text(title).font(theme::HEADING).color(p.soft)));
    }
    c.child(body)
}

/// The line icon drawn beside a known card title.
fn icon(title: &str) -> Option<&'static str> {
    Some(match title {
        "Layers" => "M12 4 3 9l9 5 9-5zM3 13l9 5 9-5M3 17l9 5 9-5",
        "Tap and hold" => "M3 6h18v12H3zM12 6v12M6 10h3M15 10h3",
        "Auto shift" => "M12 3 4 12h4v8h8v-8h4z",
        "Chords" => "M3 4h9v9H3zM12 11h9v9h-9z",
        "Caps word" => "M5 19 9 7l4 12M6.5 15h5M16 19v-6M13.5 15.5 16 13l2.5 2.5",
        "Mouse keys" => "M7 9a5 5 0 0 1 10 0v6a5 5 0 0 1-10 0zM12 4v5",
        "Lighting effect" => {
            "M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M19 5l-2 2M7 17l-2 2"
        }
        "Battery" | "Battery level" => "M3 8h15v8H3zM18 10.5h3v3h-3M6 11v2M9 11v2",
        "Wired" => "M9 3v5M15 3v5M6 8h12v3a6 6 0 0 1-12 0zM12 17v4",
        "Restore a backup" => "M12 15V5M8 9l4-4 4 4M4 15v4h16v-4",
        "Radio" | "Wireless" => {
            "M4 10a12 12 0 0 1 16 0M7 13.5a7.5 7.5 0 0 1 10 0M10 17a3 3 0 0 1 4 0M12 20v.1"
        }
        "Other settings" => "M4 6h9M17 6h3M4 12h3M11 12h9M4 18h11M19 18h1M15 4v4M9 10v4M17 16v4",
        "Save a backup" => "M12 4v10M8 10l4 4 4-4M4 15v4h16v-4",
        _ => return None,
    })
}

pub fn heading(p: &Palette, title: &str) -> El {
    text(title).font(theme::SMALL).color(p.muted)
}

pub fn note(p: &Palette, line: impl Into<String>) -> El {
    text(line.into())
        .font(theme::BODY)
        .color(p.muted)
        .wrap()
        .w_full()
}

/// An information box with an "i" badge, as at the top of an editor page.
pub fn callout(p: &Palette, line: impl Into<String>) -> El {
    row()
        .w_full()
        .items_center()
        .child(
            el().size(32.0, 32.0)
                .radius(16.0)
                .fill(p.page)
                .border(1.0, p.line)
                .center()
                .child(text("i").font(theme::HEADING).color(p.text)),
        )
        .child(
            el().grow(1.0)
                .shrink()
                .ml(-16.0)
                .pl(28.0)
                .pr(16.0)
                .py(10.0)
                .radius(4.0)
                .border(1.0, p.line)
                .child(
                    text(line.into())
                        .font(theme::BODY)
                        .color(p.text)
                        .wrap()
                        .w_full(),
                ),
        )
}

/// A message filling the space where content would be.
pub fn empty(p: &Palette, title: &str, line: &str) -> El {
    col()
        .key("empty")
        .grow(1.0)
        .w_full()
        .center()
        .gap(8.0)
        .padding(40.0)
        .child(text(title).font(theme::HEADING).color(p.soft))
        .child(
            text(line)
                .font(theme::BODY)
                .color(p.muted)
                .wrap()
                .w_full()
                .align(rune::Align::Center),
        )
}

pub fn tone_color(p: &Palette, tone: Tone) -> rune::Color {
    match tone {
        Tone::Info => p.accent_soft,
        Tone::Good => p.good,
        Tone::Bad => p.bad,
    }
}

/// A centred dialog over a scrim. Clicking outside dismisses it.
pub fn dialog(p: &Palette, height: f32, title: &str, body: El, dismiss: fn(&mut State)) -> El {
    let compact = crate::ui::room() < 440. || height < 540.;
    el().key("dialog-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(p.scrim)
        .center()
        .on_press(dismiss)
        .child(
            col()
                .key("dialog")
                .w(crate::ui::room().min(440.))
                .max_h(height)
                .padding(if compact { 14. } else { 24. })
                .gap(16.0)
                .radius(theme::CARD_RADIUS)
                .fill(p.card)
                .border(1.0, p.line)
                .modal(true, dismiss)
                .on_press(|_: &mut State| {})
                .child(text(title).font(theme::HEADING).color(p.text).wrap())
                .child(if compact {
                    body.shrink().min_h(0.).vertical(p)
                } else {
                    body
                }),
        )
}

pub fn slider_row(
    p: &Palette,
    label: &str,
    hint: &str,
    value: &str,
    ends: (&str, &str),
    control: El,
) -> El {
    let mut name = row().shrink().gap(8.0).items_center().child(
        text(label)
            .font(theme::STRONG)
            .color(p.soft)
            .wrap()
            .shrink(),
    );
    if !hint.is_empty() {
        name = name.child(
            el().size(18.0, 18.0)
                .radius(9.0)
                .border(1.0, p.muted)
                .center()
                .help(hint)
                .child(text("i").font(theme::TINY).color(p.muted)),
        );
    }
    // Fixed widths, so every track in a card starts and ends at the same place.
    let end = |t: &str, right: bool| {
        let label = text(t.to_owned()).font(theme::SMALL).color(p.muted);
        let slot = row()
            .w(if crate::ui::narrow() { 48. } else { 62. })
            .child(label);
        if right { slot.justify_end() } else { slot }
    };
    col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .child(name)
                .child(text(value).font(theme::TOOL).color(p.soft)),
        )
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(end(ends.0, false))
                .child(control)
                .child(end(ends.1, true)),
        )
}

pub fn setting_row(p: &Palette, label: &str, hint: &str, value: &str, control: El) -> El {
    let label_box = if crate::ui::narrow() {
        col().w_full()
    } else {
        col().w(216.)
    };
    let mut texts = label_box
        .gap(3.0)
        .child(text(label).font(theme::STRONG).color(p.text));
    if !hint.is_empty() {
        texts = texts.child(text(hint).font(theme::SMALL).color(p.muted).wrap().w_full());
    }
    // On a narrow screen the control sits under its label.
    let mut line = if crate::ui::narrow() {
        col().w_full().gap(10.0)
    } else {
        row().w_full().gap(16.0).items_center()
    }
    .child(texts)
    .child(control);
    if !value.is_empty() {
        line = line.child(
            el().w(72.0)
                .child(text(value).font(theme::STRONG).color(p.accent_soft)),
        );
    }
    line
}
