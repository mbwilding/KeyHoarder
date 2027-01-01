use super::{
    components::{
        Icon,
        controls::{self, Scroll},
        surface,
    },
    theme::{self, Palette},
};
use crate::app::{AppPanel, State, linux};
use rune::{El, col, row, text};

pub(super) fn setup(p: &Palette, key: &'static str) -> Option<El> {
    if !crate::platform::linux_desktop() {
        return None;
    }
    let label = tr!("linux.setup");
    let ink = if p.dark { p.accent_soft } else { p.accent };
    Some(
        row()
            .key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .self_start()
            .items_center()
            .gap(6.)
            .h(32.)
            .radius(theme::RADIUS)
            .hover_fill(p.tool_hover)
            .child(Icon::Wired.draw(ink, 17.))
            .child(text(label).font(theme::STRONG).color(ink))
            .on_press(|s: &mut State| s.open_panel(AppPanel::Linux)),
    )
}

pub(super) fn view(p: &Palette) -> El {
    let download = controls::button(p, "udev-download", tr!("linux.download"), true, true)
        .on_press(linux::download);
    let copy = controls::button(p, "udev-copy", tr!("linux.copy"), true, false)
        .self_start()
        .on_press(linux::copy_commands);
    let commands = col()
        .key("udev-commands")
        .w_full()
        .padding(12.)
        .gap(8.)
        .fill(p.well)
        .radius(theme::RADIUS)
        .child(
            text(linux::COMMANDS)
                .font(theme::BODY.family(rune::Family::Mono))
                .selectable(true)
                .color(p.text)
                .wrap()
                .w_full(),
        )
        .child(copy);
    let guide = text(tr!("linux.guide"))
        .key("udev-guide")
        .font(theme::STRONG)
        .color(p.accent_soft)
        .self_start()
        .focusable(true)
        .wrap()
        .href("https://github.com/wildingstudios/KeyHoarder/blob/main/docs/linux.md");
    let steps = col()
        .gap(14.)
        .w_full()
        .child(surface::note(p, tr!("linux.access")))
        .child(
            row()
                .items_center()
                .flex_wrap()
                .gap(10.)
                .child(download)
                .child(text(linux::FILE).font(theme::SMALL).color(p.soft)),
        )
        .child(surface::note(p, tr!("linux.install")))
        .child(commands)
        .child(surface::note(p, tr!("linux.retry")))
        .child(guide);
    col()
        .key("udev-body")
        .min_h(0.)
        .shrink()
        .w_full()
        .child(steps)
        .vertical(p)
}
