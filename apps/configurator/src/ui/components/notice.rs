//! The notification card every message uses, bottom right over the page. A bar along its foot
//! runs down while it is up, and it stays while the pointer is on it. Work still going shows
//! a steady bar instead.

use crate::app::State;
use crate::ui::components::surface::tone_color;
use crate::ui::theme::{self, Palette};
use rune::{El, Transition, col, el, row, text};

const WIDTH: f32 = 380.0;
const BAR: f32 = 3.0;

fn bar(s: &State, p: &Palette, color: rune::Color, width: f32) -> El {
    let track = row().w_full().h(BAR).fill(p.line.alpha(0.6));
    let fill = el()
        .key("notice-bar")
        .h(BAR)
        .fill(color)
        .frame_motion(rune::Anim::INSTANT);
    track.child(if s.notice_busy {
        fill.w(width).opacity(0.45)
    } else {
        fill.w(width * s.notice_clock.remaining)
    })
}

/// The card, or nothing while there is no message.
pub fn view(s: &State, p: &Palette, room: f32) -> El {
    let Some((tone, line)) = &s.notice else {
        return el();
    };
    let color = tone_color(p, *tone);
    let width = WIDTH.min(room);
    let inset = if room < WIDTH + 16. { 12. } else { 20. };
    let mut body = row()
        .gap(12.0)
        .px(14.0)
        .py(12.0)
        .items_center()
        .child(el().size(8.0, 8.0).radius(4.0).fill(color))
        .child(
            text(line.clone())
                .font(theme::BODY)
                .color(p.text)
                .wrap()
                .grow(1.0)
                .shrink(),
        );
    if !s.notice_busy {
        body = body.child(
            row()
                .key("notice-dismiss")
                .role("button")
                .label(tr!("notice.dismiss"))
                .focusable(true)
                .px(8.0)
                .py(if crate::ui::narrow() { 10. } else { 4. })
                .radius(4.0)
                .hover_fill(p.chip_hover)
                .on_press(State::dismiss_notice)
                .child(
                    text(tr!("notice.dismiss"))
                        .font(theme::SMALL)
                        .color(p.muted),
                ),
        );
    }
    el().key("notice")
        .raise()
        .modal_exempt(true)
        .pin(None, None, Some(inset), Some(inset))
        .transition(Transition::offset(0.0, 10.0).combined(Transition::opacity()))
        .child(
            col()
                .w(width)
                .radius(theme::RADIUS + 2.0)
                .clip_rounded(theme::RADIUS + 2.0)
                .fill(p.raised)
                .border(1.0, color.alpha(0.55))
                .shadow(8.0, 24.0, p.shadow.alpha(0.45))
                .role("status")
                .on_hover_change(|s: &mut State, on, _| s.notice_clock.hover = on)
                .child(body)
                .child(bar(s, p, color, width)),
        )
}
