//! Cards, section headings, dialogs and messages.

use crate::app::{State, Tone};
use crate::ui::theme::{self, Palette};
use rune::{El, col, el, row, text};

pub fn card(p: &Palette, title: &str, body: El) -> El {
    let mut c = col()
        .padding(20.0)
        .gap(14.0)
        .radius(theme::CARD_RADIUS)
        .fill(p.card);
    if !title.is_empty() {
        c = c.child(text(title).font(theme::HEADING).color(p.text));
    }
    c.child(body)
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
        .child(text(line).font(theme::BODY).color(p.muted))
}

pub fn tone_color(p: &Palette, tone: Tone) -> rune::Color {
    match tone {
        Tone::Info => p.accent_soft,
        Tone::Good => p.good,
        Tone::Bad => p.bad,
    }
}

/// A centred dialog over a scrim. Clicking outside dismisses it.
pub fn dialog(p: &Palette, title: &str, body: El, dismiss: fn(&mut State)) -> El {
    el().key("dialog-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(p.scrim)
        .center()
        .on_press(dismiss)
        .child(
            col()
                .key("dialog")
                .w(440.0)
                .padding(24.0)
                .gap(16.0)
                .radius(theme::CARD_RADIUS)
                .fill(p.card)
                .border(1.0, p.line)
                .modal(true, dismiss)
                .on_press(|_: &mut State| {})
                .child(text(title).font(theme::HEADING).color(p.text))
                .child(body),
        )
}

/// A row with a label and hint on the left and a control on the right.
pub fn setting_row(p: &Palette, label: &str, hint: &str, value: &str, control: El) -> El {
    let mut texts = col()
        .gap(3.0)
        .w(260.0)
        .child(text(label).font(theme::STRONG).color(p.text));
    if !hint.is_empty() {
        texts = texts.child(text(hint).font(theme::SMALL).color(p.muted).wrap().w_full());
    }
    let mut line = row()
        .w_full()
        .gap(16.0)
        .items_center()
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
