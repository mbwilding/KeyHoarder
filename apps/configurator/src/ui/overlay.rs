use super::{
    components::{
        Icon, controls,
        keyboard::{self, Face},
        select, surface,
    },
    pages::layout::{key_face, layer_chips},
    theme::{self, Palette, Theme},
};
use crate::app::{
    Keyboard, State,
    overlay::{Alignment, Mode, Options},
};
use rune::{AppHandle, Cx, El, OverlayHandle, ScreenEdge, col, el, row, text};

const PADDING: f32 = 14.;
const HEADER: f32 = 36.;

pub(crate) struct Window {
    pub app: AppHandle<State>,
    pub frame: Option<Frame>,
}

pub(crate) struct Frame {
    layout: &'static keyboards::Keyboard,
    layer: u8,
    title: String,
    options: Options,
    theme: Theme,
    faces: Vec<Face>,
}

impl Frame {
    pub(crate) fn new(kb: &Keyboard, layer: u8, options: Options, theme: Theme) -> Self {
        Self {
            layout: kb.layout.expect("overlay requires a physical layout"),
            layer,
            title: kb.layer_title(layer),
            options,
            theme,
            faces: (0..kb.positions())
                .map(|i| key_face(kb, layer, i, None))
                .collect(),
        }
    }

    pub(crate) fn held(&mut self, held: [u8; config_protocol::KEY_BYTES]) {
        for (i, face) in self.faces.iter_mut().enumerate() {
            face.marked = config_protocol::key_bit(self.layout.rows, self.layout.columns, i)
                .is_some_and(|(byte, mask)| held[byte] & mask != 0);
        }
    }

    pub(crate) fn place(&self, host: &OverlayHandle<Window>) {
        let width = f32::from(self.options.width);
        let height = (width - 2. * PADDING) * self.layout.height / self.layout.width;
        host.resize((width, (height + HEADER + 2. * PADDING).ceil()));
        host.place(
            if self.options.top {
                ScreenEdge::Top
            } else {
                ScreenEdge::Bottom
            },
            40.,
        );
        host.set_align(
            match self.options.align {
                Alignment::Left => rune::Align::Start,
                Alignment::Centre => rune::Align::Center,
                Alignment::Right => rune::Align::End,
            },
            20.,
        );
    }
}

pub(crate) fn view(window: &Window, cx: &mut Cx<Window>) -> El {
    let Some(frame) = &window.frame else {
        return el();
    };
    let p = frame.theme.for_window(cx);
    let width = (cx.window_width() - 2. * PADDING).max(1.);
    let height = (cx.window_height() - HEADER - 2. * PADDING).max(1.);
    let board = keyboard::thumbnail_with(&p, frame.layout, [width, height], |i| {
        frame.faces[i].clone()
    });
    let header = row()
        .w_full()
        .h(26.)
        .gap(9.)
        .items_center()
        .child(select::number_badge(
            &p,
            &format!("#{}", frame.layer + 1),
            true,
        ))
        .child(
            text(frame.title.clone())
                .font(theme::HEADING)
                .color(p.text)
                .shrink(),
        )
        .child(el().grow(1.))
        .child(Icon::Keyboard.draw(p.muted, 16.))
        .child(
            text(frame.layout.display_name)
                .font(theme::SMALL)
                .color(p.soft),
        );
    col()
        .key("overlay")
        .w_full()
        .h_full()
        .radius(16.)
        .padding(PADDING)
        .gap(HEADER - 26.)
        .fill(p.panel)
        .border(1., p.line)
        .opacity(f32::from(frame.options.opacity) / 100.)
        .child(header)
        .child(board.self_center())
}

fn adjustment(
    p: &Palette,
    label: &str,
    value: u16,
    (min, max): (u16, u16),
    unit: &str,
    set: fn(&mut Options, u16),
) -> El {
    let span = f32::from(max - min);
    let slider = controls::slider(
        p,
        format!("overlay/{label}"),
        label,
        f32::from(value - min) / span,
        move |s, fraction| s.change_overlay(|o| set(o, min + (fraction * span).round() as u16)),
        move |s, by| {
            s.change_overlay(|o| {
                let step = i32::from((max - min) / 50);
                set(
                    o,
                    (i32::from(value) + by * step).clamp(min.into(), max.into()) as u16,
                )
            })
        },
    );
    surface::setting_row(p, label, "", &format!("{value}{unit}"), slider)
}

fn position(p: &Palette, options: Options) -> El {
    let mut edges = row().gap(6.).flex_wrap();
    for (top, label) in [(true, "Top"), (false, "Bottom")] {
        edges = edges.child(controls::chip(
            p,
            format!("overlay/{label}"),
            label,
            top == options.top,
            true,
            move |s| s.change_overlay(|o| o.top = top),
        ));
    }
    let mut alignments = row().gap(6.).flex_wrap();
    for (align, label) in [
        (Alignment::Left, "Left"),
        (Alignment::Centre, "Centre"),
        (Alignment::Right, "Right"),
    ] {
        alignments = alignments.child(controls::chip(
            p,
            format!("overlay/{label}"),
            label,
            align == options.align,
            true,
            move |s| s.change_overlay(|o| o.align = align),
        ));
    }
    surface::setting_row(
        p,
        "Position",
        "",
        "",
        row()
            .gap(18.)
            .flex_wrap()
            .shrink()
            .child(edges)
            .child(alignments),
    )
}

pub(crate) fn settings(s: &State, p: &Palette, kb: &Keyboard) -> El {
    let options = s.overlay.options;
    let mut modes = row().gap(6.).flex_wrap().shrink();
    for (mode, label) in [
        (Mode::Off, "Off"),
        (Mode::Always, "Always"),
        (Mode::Layers, "Other layers"),
        (Mode::Shortcut, "On key"),
    ] {
        modes = modes.child(controls::chip(
            p,
            format!("overlay/{mode:?}"),
            label,
            options.mode == mode,
            true,
            move |s| s.change_overlay(|o| o.mode = mode),
        ));
    }
    let hint = match options.mode {
        Mode::Off => {
            "Show live layers and held keys over other apps. Clicks pass through to the app underneath."
        }
        Mode::Always => {
            "Keep the current layer visible over other apps while this keyboard is connected."
        }
        Mode::Layers => {
            "Show the overlay when you leave the default layer. Returning to it hides the overlay."
        }
        Mode::Shortcut => {
            "Assign Overlay in the Layout Editor under Media & LED → System. Tap to toggle or hold for a quick look. Requires updated keyboard firmware."
        }
    };
    let mut content = col().gap(16.).child(
        surface::card(
            p,
            "Overlay",
            col()
                .gap(10.)
                .child(surface::setting_row(p, "Show overlay", "", "", modes))
                .child(surface::note(p, hint))
                .child(
                    row()
                        .items_center()
                        .gap(12.)
                        .child(
                            col()
                                .grow(1.)
                                .shrink()
                                .child(surface::note(p, "Overlay hides while you use KeyHoarder.")),
                        )
                        .child(
                            controls::button(p, "overlay/preview", "Preview for 3s", true, false)
                                .on_press(State::preview_overlay),
                        ),
                ),
        )
        .key("overlay/mode"),
    );
    if options.mode == Mode::Off {
        return content;
    }
    content = content.child(
        surface::card(
            p,
            "Appearance",
            col()
                .gap(18.)
                .child(position(p, options))
                .child(adjustment(
                    p,
                    "Width",
                    options.width,
                    Options::WIDTH,
                    " pt",
                    |o, v| o.width = v,
                ))
                .child(adjustment(
                    p,
                    "Opacity",
                    options.opacity,
                    Options::OPACITY,
                    "%",
                    |o, v| o.opacity = v,
                )),
        )
        .key("overlay/appearance"),
    );
    if s.simulated() {
        let preview = col().gap(12.).child(surface::note(p, "Choose a layer, then preview it above or switch to another app. Virtual keyboard settings last for this session."))
            .child(layer_chips(p, kb, kb.active_layer.unwrap_or_default(), "overlay/layer", State::select_layer));
        content = content.child(surface::card(p, "Try it", preview).key("overlay/virtual"));
    }
    content.child(
        surface::card(
            p,
            "Background",
            surface::setting_row(
                p,
                "Keep KeyHoarder running",
                "Minimise the app or open it again from the tray.",
                "",
                controls::outline(p, "overlay/tray", "Hide to tray", true, State::hide_to_tray),
            ),
        )
        .key("overlay/background"),
    )
}
