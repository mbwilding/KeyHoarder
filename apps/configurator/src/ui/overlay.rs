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
    overlay::{Appearance, Background, Fade, View, input::Graph},
};
use rune::{AppHandle, Color, Cx, El, col, el, row, text};
pub(crate) mod editor;
mod keystrokes;
mod settings;
pub(crate) use keystrokes::Keystrokes;
pub(crate) use settings::settings;

const PADDING: f32 = 14.;
const HEADER: f32 = 36.;

pub(crate) struct Window {
    pub app: AppHandle<State>,
    pub panes: [Pane; 3],
}

pub(crate) struct Pane {
    pub frame: Option<Frame>,
    pub fade: Option<Fade>,
    pub alpha: rune::Live<f32>,
}

pub(crate) struct Frame {
    pub content: Content,
    pub appearance: Appearance,
    pub layouts: crate::app::overlay::ScreenLayouts,
    pub theme: Theme,
}

pub(crate) enum Content {
    Layer(Layer),
    Speed(Graph),
    Keys(Keystrokes),
}

pub(crate) struct Layer {
    layout: &'static keyboards::Keyboard,
    layer: u8,
    title: String,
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

impl Content {
    pub(crate) fn layer(kb: &Keyboard, layer: u8) -> Self {
        Self::Layer(Layer {
            layout: kb.layout.expect("overlay requires a physical layout"),
            layer,
            title: kb.layer_title(layer),
            faces: (0..kb.positions())
                .map(|i| key_face(kb, layer, i, None))
                .collect(),
        })
    }
    pub(crate) fn held(&mut self, held: [u8; config_protocol::KEY_BYTES]) {
        let Self::Layer(board) = self else { return };
        for (i, face) in board.faces.iter_mut().enumerate() {
            face.marked = config_protocol::key_bit(board.layout.rows, board.layout.columns, i)
                .is_some_and(|(byte, mask)| held[byte] & mask != 0);
        }
    }

    pub(crate) fn bounds(
        &self,
        a: &Appearance,
        (width, height): (f32, f32),
    ) -> (f32, f32, f32, f32) {
        let w = width * (f32::from(a.width_percent) / 100.);
        let h = match self {
            Self::Layer(layer) => size(layer.layout, w, a.background).1,
            Self::Speed(_) => w * 0.26,
            Self::Keys(keys) => keys.height(w),
        }
        .min((height - 80.).max(1.));
        let offset = |spare: f32, inset: f32, at: u16| {
            let inset = inset.min(spare / 2.);
            inset + (spare - 2. * inset) * (f32::from(at) / 10000.)
        };
        (
            offset(width - w, 20., a.x),
            offset(height - h, 40., a.y),
            w,
            h,
        )
    }

    pub(crate) fn render(&self, p: &Palette, a: &Appearance, (w, h): (f32, f32)) -> El {
        let overlay = col().size(w, h).layer_opacity(f32::from(a.opacity) / 100.);
        let (fill, ink) = match a.background {
            Background::None => (None, p.text),
            Background::Theme => (Some(p.panel), p.text),
            Background::Custom([r, g, b]) => {
                let c = Color::srgb_u8(r, g, b);
                (
                    Some(c),
                    if c.luminance() > 0.18 {
                        Color::BLACK
                    } else {
                        Color::WHITE
                    },
                )
            }
        };
        let overlay = if let Some(fill) = fill {
            overlay
                .radius(16_f32.min(h / 5.))
                .fill(fill)
                .border(1., p.line)
        } else {
            overlay
        };
        match self {
            Self::Layer(frame) => {
                let (horizontal, vertical) = insets(a.background);
                let board = keyboard::thumbnail_with(
                    p,
                    frame.layout,
                    [(w - horizontal).max(1.), (h - vertical).max(1.)],
                    |i| frame.faces[i].clone(),
                )
                .self_center();
                let overlay = overlay.key("overlay");
                if fill.is_none() {
                    return overlay.child(board);
                }
                let header = row()
                    .w_full()
                    .h(26.)
                    .gap(9.)
                    .items_center()
                    .child(select::number_badge(
                        p,
                        &format!("#{}", frame.layer + 1),
                        true,
                    ))
                    .child(
                        text(frame.title.clone())
                            .font(theme::HEADING)
                            .color(ink)
                            .shrink(),
                    )
                    .child(el().grow(1.));
                let header = if w > 360. {
                    header
                        .child(Icon::Keyboard.draw(ink.alpha(0.7), 16.))
                        .child(
                            text(frame.layout.display_name)
                                .font(theme::SMALL)
                                .color(ink.alpha(0.85)),
                        )
                } else {
                    header
                };
                overlay
                    .padding(PADDING)
                    .gap(HEADER - 26.)
                    .child(header)
                    .child(board)
            }
            Self::Speed(graph) => {
                let accent = if matches!(a.background, Background::Custom(_)) {
                    ink
                } else {
                    p.accent_soft
                };
                let number = col()
                    .center()
                    .size(w * 0.3, h)
                    .child(
                        text(graph.wpm.to_string())
                            .font(rune::TextStyle::new(h * 0.38, 700.))
                            .color(ink),
                    )
                    .child(
                        text(tr!("overlay.wpm"))
                            .font(rune::TextStyle::new(h * 0.16, 600.))
                            .color(ink.alpha(0.8)),
                    );
                overlay.key("overlay/speed-graph").child(
                    row().items_center().child(number).child(sparkline(
                        graph,
                        w * 0.64,
                        h * 0.62,
                        accent,
                    )),
                )
            }
            Self::Keys(strokes) => overlay
                .key("overlay/keystrokes")
                .child(strokes.render(p, w, h, ink)),
        }
    }
}

fn sparkline(graph: &Graph, w: f32, h: f32, colour: Color) -> El {
    let max = f32::from(
        graph
            .points
            .iter()
            .flatten()
            .copied()
            .max()
            .unwrap_or(0)
            .max(40),
    );
    let dx = w / graph.points.len().saturating_sub(1).max(1) as f32;
    let mut shape = rune::Shape::new().stroke([[0., h], [w, h]], 1., colour.alpha(0.35));
    let mut path = Vec::new();
    for (i, value) in graph.points.iter().chain([&None]).enumerate() {
        if let Some(value) = value {
            path.push([i as f32 * dx, h - h * f32::from(*value) / max]);
        } else if let Some(&end) = path.last() {
            if path.len() == 1 {
                path.push([end[0] + 1., end[1]]);
            }
            let mut area = path.clone();
            area.extend([[end[0], h], [path[0][0], h]]);
            shape = shape.fill(area, colour.alpha(0.16)).stroke(
                std::mem::take(&mut path),
                (h * 0.045).clamp(1., 4.),
                colour,
            );
        }
    }
    el().size(w, h).shape(shape)
}

pub(crate) fn sample(s: &State, view: View) -> Content {
    match view {
        View::Layer => {
            if let Some(kb) = s.sample_keyboard() {
                let mut content = Content::layer(kb, kb.active_layer.unwrap_or(kb.default_layer));
                content.held([0; config_protocol::KEY_BYTES]);
                return content;
            }
            let layout = &keyboards::DYGMA_DEFY;
            let mut faces = vec![Face::default(); layout.positions()];
            for key in layout.keys {
                faces[layout.index(key)].led = key
                    .led
                    .map(|led| layout.factory_color(usize::from(led)))
                    .and_then(|entry| layout.palette.get(usize::from(entry)).copied())
                    .map(crate::app::colour::preview)
                    .filter(|rgb| *rgb != [0; 3]);
            }
            Content::Layer(Layer {
                layout,
                layer: 0,
                title: tr!("overlay.layer_view").into(),
                faces,
            })
        }
        View::Speed => Content::Speed(Graph {
            wpm: 82,
            points: [
                34, 41, 38, 48, 70, 74, 68, 61, 57, 52, 0, 0, 0, 55, 61, 70, 83, 86, 79, 64, 58,
                71, 77, 69, 78, 82,
            ]
            .into_iter()
            .map(|v| (v != 0).then_some(v))
            .collect(),
        }),
        View::Keys => Content::Keys(Keystrokes::sample(s.manager.desktop.options.keys)),
    }
}

pub(crate) fn view(window: &Window, cx: &mut Cx<Window>) -> El {
    let screen = (cx.window_width(), cx.window_height());
    let mut root = el().w_full().h_full();
    for pane in &window.panes {
        let Some(frame) = &pane.frame else { continue };
        let appearance = frame
            .layouts
            .for_window(screen)
            .unwrap_or(&frame.appearance);
        let (x, y, w, h) = frame.content.bounds(appearance, screen);
        let p = frame.theme.for_window(cx);
        root = root.child(
            frame
                .content
                .render(&p, appearance, (w, h))
                .live_opacity(&pane.alpha)
                .pin(Some(x), Some(y), None, None),
        );
    }
    root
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

pub fn overlay_views_snapshot(spec: &mut rune::AppSpec<State>) {
    spec.size = (1240., 418.);
    spec.view = |s, cx| {
        let p = s.manager.appearance.for_window(cx);
        let kb = s.ready().expect("connected keyboard");
        let mut layer = Content::layer(kb, kb.active_layer.unwrap_or_default());
        layer.held(kb.held);
        let o = &s.manager.desktop.options;
        row()
            .size(1240., 418.)
            .items_center()
            .padding(28.)
            .gap(32.)
            .fill(p.page)
            .child(layer.render(
                &p,
                &o.layer,
                size(kb.layout.unwrap(), 784., o.layer.background),
            ))
            .child(
                col()
                    .gap(22.)
                    .items_center()
                    .child(sample(s, View::Speed).render(&p, &o.speed.appearance, (368., 96.)))
                    .child(sample(s, View::Keys).render(&p, &o.keys.appearance, (368., 66.))),
            )
    }
}

fn preview(s: &State, cx: &mut Cx<State>) -> El {
    let kb = s.ready().expect("connected keyboard");
    let mut content = Content::layer(kb, kb.active_layer.unwrap_or_default());
    content.held(kb.held);
    content.render(
        &s.manager.appearance.for_window(cx),
        &s.manager.desktop.options.layer,
        (cx.window_width(), cx.window_height()),
    )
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
        state.manager.desktop.options.layer.background = background;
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
    for (width, height, scale) in [
        (3840., 2160., 1.),
        (1440., 3440., 1.),
        (3840., 2160., 2.),
        (3840., 2160., 1.5),
        (5120., 1440., 1.),
    ] {
        let logical = (width / scale, height / scale);
        for align in [0, 5000, 10000] {
            for width_percent in [10, 20, 40, 60, 99, 100] {
                let options = Appearance {
                    width_percent,
                    x: align,
                    ..Default::default()
                };
                let (x, y, w, h) = sample(&State::new(), View::Layer).bounds(&options, logical);
                assert!((w / logical.0 - f32::from(width_percent) / 100.).abs() < 0.0001);
                assert!(x >= 0. && y >= 0. && x + w <= logical.0 && y + h <= logical.1);
                if width_percent == 100 {
                    assert_eq!((x, w), (0., logical.0));
                }
            }
        }
    }
}
