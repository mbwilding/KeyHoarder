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
    overlay::{Alignment, Background, Fade, Mode, Options},
};
use rune::{AppHandle, Color, Cx, El, col, el, row, text};
use rune_kit::{ColorPicker, Hsv};

const PADDING: f32 = 14.;
const HEADER: f32 = 36.;

pub(crate) struct Window {
    pub app: AppHandle<State>,
    pub frame: Option<Frame>,
    pub fade: Option<Fade>,
    pub alpha: rune::Live<f32>,
}

pub(crate) struct Frame {
    layout: &'static keyboards::Keyboard,
    layer: u8,
    title: String,
    options: Options,
    theme: Theme,
    faces: Vec<Face>,
}

pub(crate) fn display_target(
    primary: bool,
    output: Option<&str>,
    displays: &[rune::Display],
) -> rune::DisplayTarget {
    use rune::DisplayTarget;
    let wayland = displays
        .iter()
        .any(|d| matches!(d.native_id(), Some(rune::NativeDisplayId::Wayland(_))));
    if !primary
        && let Some(name) = output
        && let Some(id) = displays
            .iter()
            .find(|d| d.name.as_deref() == Some(name))
            .and_then(|d| d.id.clone())
    {
        return DisplayTarget::Id(id);
    }
    if !primary {
        // On Wayland Rune's Primary leaves the output to the compositor. UnderPointer tracks only our windows.
        return if wayland {
            DisplayTarget::Primary
        } else {
            DisplayTarget::UnderPointer
        };
    }
    displays
        .iter()
        .find(|d| d.primary)
        .or_else(|| {
            displays
                .iter()
                .max_by_key(|d| u64::from(d.size.0) * u64::from(d.size.1))
        })
        .and_then(|d| d.id.clone())
        .map_or(DisplayTarget::Primary, DisplayTarget::Id)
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
}

pub(crate) fn view(window: &Window, cx: &mut Cx<Window>) -> El {
    let Some(frame) = &window.frame else {
        return el();
    };
    let screen = (cx.window_width(), cx.window_height());
    let (x, y, w, h) = bounds(frame.layout, frame.options, screen);
    el().w_full()
        .h_full()
        .child(render(frame, (w, h), cx).live_opacity(&window.alpha).pin(
            Some(x),
            Some(y),
            None,
            None,
        ))
}

fn bounds(
    layout: &keyboards::Keyboard,
    options: Options,
    (width, height): (f32, f32),
) -> (f32, f32, f32, f32) {
    let w = width * (f32::from(options.width_percent) / 100.);
    let h = size(layout, w, options.background)
        .1
        .min((height - 80.).max(1.));
    let spare = width - w;
    let inset = 20_f32.min(spare / 2.);
    let x = match options.align {
        Alignment::Left => inset,
        Alignment::Centre => spare / 2.,
        Alignment::Right => spare - inset,
    };
    let y = if options.top { 40. } else { height - h - 40. };
    (x, y, w, h)
}

fn insets(background: Background) -> (f32, f32) {
    match background {
        Background::None => (0., 0.),
        Background::Theme | Background::Custom(_) => (2. * PADDING, HEADER + 2. * PADDING),
    }
}

fn size(layout: &keyboards::Keyboard, width: f32, background: Background) -> (f32, f32) {
    let (horizontal, vertical) = insets(background);
    let height = (width - horizontal).max(1.) * layout.height / layout.width;
    (width, (height + vertical).ceil())
}

pub fn overlay_snapshot(spec: &mut rune::AppSpec<State>, layout: &keyboards::Keyboard) {
    spec.size = size(layout, 1100., Background::default());
    spec.view = preview;
}

fn preview(s: &State, cx: &mut Cx<State>) -> El {
    let kb = s.ready().expect("connected keyboard");
    let mut frame = Frame::new(
        kb,
        kb.active_layer.unwrap_or_default(),
        s.manager.desktop.options,
        s.manager.appearance,
    );
    frame.held(kb.held);
    render(&frame, (cx.window_width(), cx.window_height()), cx)
}

fn render<S: 'static>(frame: &Frame, (w, h): (f32, f32), cx: &mut Cx<S>) -> El {
    let p = frame.theme.for_window(cx);
    let (horizontal, vertical) = insets(frame.options.background);
    let width = (w - horizontal).max(1.);
    let height = (h - vertical).max(1.);
    let board = keyboard::thumbnail_with(&p, frame.layout, [width, height], |i| {
        frame.faces[i].clone()
    })
    .self_center();
    let overlay = col()
        .key("overlay")
        .size(w, h)
        .layer_opacity(f32::from(frame.options.opacity) / 100.);
    let background = match frame.options.background {
        Background::None => return overlay.child(board),
        Background::Theme => None,
        Background::Custom([r, g, b]) => Some(Color::srgb_u8(r, g, b)),
    };
    let ink = background.map(|c| {
        if c.luminance() > 0.18 {
            Color::BLACK
        } else {
            Color::WHITE
        }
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
                .color(ink.unwrap_or(p.text))
                .shrink(),
        )
        .child(el().grow(1.))
        .child(Icon::Keyboard.draw(ink.unwrap_or(p.muted), 16.))
        .child(
            text(frame.layout.display_name)
                .font(theme::SMALL)
                .color(ink.unwrap_or(p.soft)),
        );
    overlay
        .radius(16.)
        .padding(PADDING)
        .gap(HEADER - 26.)
        .fill(background.unwrap_or(p.panel))
        .border(1., p.line)
        .child(header)
        .child(board)
}

fn adjustment(
    p: &Palette,
    (id, label, hint): (&str, &str, &str),
    value: u16,
    (min, max): (u16, u16),
    display: String,
    set: fn(&mut Options, u16),
) -> El {
    let span = f32::from(max - min);
    let slider = controls::slider(
        p,
        format!("overlay/{id}"),
        label,
        f32::from(value - min) / span,
        move |s, fraction, _| s.change_overlay(|o| set(o, min + (fraction * span).round() as u16)),
        move |s, by, _| {
            s.change_overlay(|o| {
                set(
                    o,
                    (i32::from(value) + by).clamp(min.into(), max.into()) as u16,
                )
            })
        },
    );
    surface::setting_row(p, label, hint, &display, slider)
}

fn timing(
    p: &Palette,
    label: (&str, &str, &str),
    ms: u16,
    max: u16,
    set: fn(&mut Options, u16),
) -> El {
    let display = if ms == 0 {
        tr!("overlay.instant").to_owned()
    } else {
        tr!("units.milliseconds", ms = ms)
    };
    adjustment(p, label, ms, (0, max), display, set)
}

fn position(p: &Palette, options: Options) -> El {
    let mut edges = row().gap(6.).flex_wrap();
    for (top, id, label) in [
        (true, "Top", tr!("overlay.top")),
        (false, "Bottom", tr!("overlay.bottom")),
    ] {
        edges = edges.child(controls::chip(
            p,
            format!("overlay/{id}"),
            label,
            top == options.top,
            true,
            move |s| s.change_overlay(|o| o.top = top),
        ));
    }
    let mut alignments = row().gap(6.).flex_wrap();
    for (align, id, label) in [
        (Alignment::Left, "Left", tr!("nav.left")),
        (Alignment::Centre, "Centre", tr!("overlay.centre")),
        (Alignment::Right, "Right", tr!("nav.right")),
    ] {
        alignments = alignments.child(controls::chip(
            p,
            format!("overlay/{id}"),
            label,
            align == options.align,
            true,
            move |s| s.change_overlay(|o| o.align = align),
        ));
    }
    surface::setting_row(
        p,
        tr!("overlay.position"),
        tr!("overlay.position_help"),
        "",
        row()
            .gap(18.)
            .flex_wrap()
            .shrink()
            .child(edges)
            .child(alignments),
    )
}

fn background(s: &State, p: &Palette) -> El {
    let desktop = &s.manager.desktop;
    let current = desktop.options.background;
    let hsv = desktop.background_edit.unwrap_or_else(|| match current {
        Background::Custom(rgb) => Hsv::from_srgb8(rgb),
        _ => Hsv::from_color(p.panel),
    });
    let custom = match current {
        Background::Custom(_) => current,
        _ => Background::Custom(hsv.to_srgb8()),
    };
    let mut choices = row().items_center().gap(6.).flex_wrap();
    for (id, label, background) in [
        ("overlay/none", tr!("overlay.none"), Background::None),
        ("overlay/theme", tr!("actions.theme"), Background::Theme),
        ("overlay/custom", tr!("overlay.custom"), custom),
    ] {
        choices = choices.child(controls::chip(
            p,
            id,
            label,
            current == background,
            true,
            move |s| {
                if current == custom {
                    s.manager.desktop.background_edit = Some(hsv);
                }
                s.change_overlay(|o| o.background = background);
            },
        ));
    }
    if current == custom {
        choices = choices.child(
            el().size(30., 30.)
                .radius(6.)
                .border(1., p.line)
                .fill(hsv.to_color()),
        );
    }
    let mut editor = col().gap(10.).shrink().child(choices);
    if current == custom {
        let apply = |s: &mut State, hsv: Hsv| {
            s.manager.desktop.background_edit = Some(hsv);
            s.change_overlay(|o| o.background = Background::Custom(hsv.to_srgb8()));
        };
        let width = (super::room() - 90.).clamp(160., 340.);
        editor = editor.child(
            controls::colour_picker(
                ColorPicker::new(hsv)
                    .size(width, 128.)
                    .on_change(|s: &mut State, hsv, _| {
                        s.manager.desktop.background_edit = Some(hsv)
                    })
                    .on_commit(move |s: &mut State, hsv, _| apply(s, hsv))
                    .build(&p.kit()),
                hsv,
                apply,
            )
            .key("overlay/background-picker"),
        );
    }
    surface::setting_row(
        p,
        tr!("overlay.background"),
        tr!("overlay.background_help"),
        "",
        editor,
    )
}

fn display_choices(s: &State, p: &Palette) -> El {
    let mut displays = row().gap(6.).flex_wrap().shrink();
    for (primary, id, label) in [
        (false, "Follow Cursor", tr!("overlay.follow_cursor")),
        (true, "Primary", tr!("overlay.primary")),
    ] {
        displays = displays.child(controls::chip(
            p,
            format!("overlay/{id}"),
            label,
            s.manager.desktop.options.primary_display == primary,
            true,
            move |s| s.change_overlay(|o| o.primary_display = primary),
        ));
    }
    displays
}

pub(crate) fn settings(s: &State, p: &Palette) -> El {
    let options = s.manager.desktop.options;
    let available = options.mode != Mode::Off && s.overlay_available();
    let mut modes = row().gap(6.).flex_wrap().shrink();
    for mode in Mode::ALL {
        modes = modes.child(controls::chip(
            p,
            mode.id(),
            mode.label(),
            options.mode == mode,
            true,
            move |s| s.change_overlay(|o| o.mode = mode),
        ));
    }
    let hint = match options.mode {
        Mode::Off => tr!("overlay.off_help"),
        Mode::Always => tr!("overlay.always_help"),
        Mode::Layers => tr!("overlay.layers_help"),
        Mode::Shortcut => tr!("overlay.shortcut_help"),
    };
    let mut content = col().gap(16.).child(
        surface::card(
            p,
            tr!("overlay.overlay"),
            col()
                .gap(10.)
                .child(surface::setting_row(
                    p,
                    tr!("overlay.show_overlay"),
                    hint,
                    "",
                    modes,
                ))
                .children((options.mode == Mode::Layers).then(|| {
                    controls::check(
                        p,
                        "overlay/include-persistent",
                        tr!("overlay.include_persistent"),
                        tr!("overlay.include_persistent_help"),
                        options.include_persistent,
                        true,
                        |s| s.change_overlay(|o| o.include_persistent = !o.include_persistent),
                    )
                }))
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .flex_wrap()
                        .gap(12.)
                        .child(controls::check(
                            p,
                            "overlay/focus",
                            tr!("overlay.show_when_focused"),
                            tr!("overlay.focus_help"),
                            options.show_focused,
                            options.mode != Mode::Off,
                            |s| s.change_overlay(|o| o.show_focused = !o.show_focused),
                        ))
                        .child(el().grow(1.))
                        .child(
                            controls::button(
                                p,
                                "overlay/preview",
                                tr!("overlay.preview_for_3s"),
                                available,
                                false,
                            )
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
            tr!("overlay.overlay_appearance"),
            col()
                .gap(18.)
                .child(surface::setting_row(
                    p,
                    tr!("overlay.display"),
                    tr!("overlay.display_help"),
                    "",
                    display_choices(s, p),
                ))
                .child(position(p, options))
                .child(adjustment(
                    p,
                    ("Width", tr!("overlay.width"), tr!("overlay.width_help")),
                    options.width_percent,
                    Options::WIDTH,
                    tr!("units.percent", value = options.width_percent),
                    |o, v| o.width_percent = v,
                ))
                .child(adjustment(
                    p,
                    (
                        "Opacity",
                        tr!("overlay.opacity"),
                        tr!("overlay.opacity_help"),
                    ),
                    options.opacity,
                    Options::OPACITY,
                    tr!("units.percent", value = options.opacity),
                    |o, v| o.opacity = v,
                ))
                .child(timing(
                    p,
                    ("Delay", tr!("overlay.delay"), tr!("overlay.delay_help")),
                    options.show_delay_ms,
                    Options::MAX_DELAY_MS,
                    |o, v| o.show_delay_ms = v,
                ))
                .child(timing(
                    p,
                    (
                        "Fade in",
                        tr!("overlay.fade_in"),
                        tr!("overlay.fade_in_help"),
                    ),
                    options.fade_in_ms,
                    Options::MAX_FADE_MS,
                    |o, v| o.fade_in_ms = v,
                ))
                .child(timing(
                    p,
                    (
                        "Fade out",
                        tr!("overlay.fade_out"),
                        tr!("overlay.fade_out_help"),
                    ),
                    options.fade_out_ms,
                    Options::MAX_FADE_MS,
                    |o, v| o.fade_out_ms = v,
                ))
                .child(background(s, p)),
        )
        .key("overlay/appearance"),
    );
    for session in s.sessions().filter(|s| s.simulated()) {
        let Some(kb) = session.ready() else { continue };
        let Some(layout) = kb.layout else { continue };
        let id = session.id;
        let preview = col()
            .gap(12.)
            .child(surface::note(
                p,
                tr!("overlay.choose_a_layer_then_preview_it_above"),
            ))
            .child(layer_chips(
                p,
                kb,
                kb.active_layer.unwrap_or_default(),
                &format!("overlay/layer/{id}"),
                move |s, layer| s.route(id, move |keyboard| keyboard.select_layer(layer)),
            ));
        content = content.child(surface::card(
            p,
            &tr!(
                "overlay.try_it_on_a_virtual_layout_display_name",
                layout_display_name = layout.display_name
            ),
            preview,
        ));
    }
    content
}

#[test]
fn only_the_keyboard_is_visible_without_a_background() {
    let layout = &keyboards::DYGMA_DEFY;
    let mut state = State::new();
    state.connect_virtual(layout);
    let env = rune::Env {
        system_dark: true,
        scale: 1.,
    };
    for background in [
        Background::None,
        Background::Theme,
        Background::Custom([20, 40, 60]),
    ] {
        state.manager.desktop.options.background = background;
        let dimensions = size(layout, 800., background);
        let mut rt = rune::Runtime::new(state, preview, dimensions, env);
        rt.frame(1.);
        let elements = rt.elements();
        let panel = elements
            .iter()
            .find(|el| el.key.as_deref() == Some("overlay"))
            .unwrap();
        let framed = background != Background::None;
        assert_eq!(panel.fill.a > 0., framed);
        assert_eq!(panel.border_color.is_some(), framed);
        assert_eq!(
            elements
                .iter()
                .any(|el| el.text.as_deref() == Some(layout.display_name)),
            framed
        );
        assert!(elements.iter().any(|el| el.text.as_deref() == Some("Q")));
        if !framed {
            assert_eq!(panel.inset, [0.; 4]);
            assert_eq!(dimensions.1, (800. * layout.height / layout.width).ceil());
        }
        state = rt.state;
    }
}

#[test]
fn primary_display_is_pinned_even_when_listed_second() {
    use rune::{Display, DisplayId, DisplayTarget};
    let display = |id, primary| Display {
        id: Some(DisplayId::from_raw(id)),
        name: Some(format!("DP-{id}")),
        position: (0, 0),
        size: (1920, 1080),
        scale: 1.,
        primary,
    };
    let mut screens = [display(1, false), display(2, true)];
    screens[0].size = (1440, 3440);
    screens[1].size = (3840, 2160);
    assert_eq!(
        display_target(false, Some("DP-1"), &screens),
        DisplayTarget::Id(DisplayId::from_raw(1))
    );
    assert_eq!(
        display_target(false, Some("missing"), &screens),
        DisplayTarget::UnderPointer
    );
    assert_eq!(
        display_target(true, None, &screens),
        DisplayTarget::Id(DisplayId::from_raw(2))
    );
    assert_eq!(
        display_target(false, None, &screens),
        DisplayTarget::UnderPointer
    );
    screens[1].primary = false;
    assert_eq!(
        display_target(true, None, &screens),
        DisplayTarget::Id(DisplayId::from_raw(2))
    );
    screens.reverse();
    assert_eq!(
        display_target(false, Some("DP-1"), &screens),
        DisplayTarget::Id(DisplayId::from_raw(1))
    );
}

#[test]
fn overlay_uses_logical_display_width_and_fits_both_orientations() {
    let layout = &keyboards::DYGMA_DEFY;
    for (width, height, scale) in [
        (3840., 2160., 1.),
        (1440., 3440., 1.),
        (3840., 2160., 2.),
        (3840., 2160., 1.5),
        (5120., 1440., 1.),
    ] {
        let logical = (width / scale, height / scale);
        for align in [Alignment::Left, Alignment::Centre, Alignment::Right] {
            for width_percent in [10, 20, 40, 60, 99, 100] {
                let options = Options {
                    width_percent,
                    align,
                    ..Default::default()
                };
                let (x, y, w, h) = bounds(layout, options, logical);
                assert!((w / logical.0 - f32::from(width_percent) / 100.).abs() < 0.0001);
                assert!(x >= 0. && y >= 0. && x + w <= logical.0 && y + h <= logical.1);
                if width_percent == 100 {
                    assert_eq!((x, w), (0., logical.0));
                }
            }
        }
    }
}
