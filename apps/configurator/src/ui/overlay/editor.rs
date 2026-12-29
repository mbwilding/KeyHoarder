use crate::{
    app::{
        State,
        overlay::{Appearance, View},
    },
    ui::theme::Palette,
};
use rune::{Cursor, Drag, El, Key, KeyEvent, Phase, Tx, el};

pub(super) const HANDLE_MARGIN: f32 = 12.;

#[derive(Default)]
pub(crate) struct EditorState {
    origin: Option<(Appearance, super::Content)>,
}

impl crate::app::overlay::Desktop {
    pub(crate) fn cancel_drag(&mut self) {
        if let Some((original, _)) = self.editor.origin.take() {
            self.move_view(self.selected, original);
        }
    }
}

#[derive(Clone, Copy)]
enum Gesture {
    Move,
    Resize { left: bool, top: bool },
    Place,
}

#[derive(Clone, Copy)]
struct Monitor {
    screen: (f32, f32),
    scale: f32,
}

pub(super) fn editor(s: &State, p: &Palette, width: f32, height: f32) -> El {
    let desktop = &s.manager.desktop;
    let selected = desktop.selected;
    let screen = desktop.screen(selected);
    let scale = ((width - 2. * HANDLE_MARGIN).max(1.) / screen.0)
        .min((height - 2. * HANDLE_MARGIN).max(1.) / screen.1);
    let monitor = Monitor { screen, scale };
    let (w, h) = (screen.0 * scale, screen.1 * scale);
    let mut preview = monitor.backdrop(s, p, w, h);
    for view in View::ALL
        .into_iter()
        .filter(|&v| v != selected && desktop.same_display(v, selected))
        .chain(std::iter::once(selected))
    {
        preview = monitor.add_widget(preview, s, p, view);
    }
    el().w_full()
        .h(h + 2. * HANDLE_MARGIN)
        .center()
        .child(preview)
}

impl Monitor {
    fn backdrop(self, s: &State, p: &Palette, w: f32, h: f32) -> El {
        let desktop = &s.manager.desktop;
        let selected = desktop.selected;
        let dragging = desktop.editor.origin.is_some();
        let a = desktop.editing_appearance(selected);
        let grid = |centre: bool, pos| {
            if dragging && centre && pos == 5000 {
                p.accent_soft
            } else {
                p.faint.alpha(if centre { 0.23 } else { 0.10 })
            }
        };
        let mut preview = el()
            .key("overlay/canvas")
            .size(w, h)
            .radius(6.)
            .fill(p.well)
            .border(1., p.line)
            .label(tr!("overlay.position"))
            .help(tr!("overlay.position_help"))
            .on_drag(move |s: &mut State, drag, tx| {
                self.drag(s, selected, Gesture::Place, drag, tx)
            });
        for i in 1..8 {
            preview = preview.child(el().size(1., h).fill(grid(i == 4, a.x)).pin(
                Some(w * i as f32 / 8.),
                Some(0.),
                None,
                None,
            ));
        }
        for i in 1..4 {
            preview = preview.child(el().size(w, 1.).fill(grid(i == 2, a.y)).pin(
                Some(0.),
                Some(h * i as f32 / 4.),
                None,
                None,
            ));
        }
        preview
    }

    fn add_widget(self, mut preview: El, s: &State, p: &Palette, view: View) -> El {
        let desktop = &s.manager.desktop;
        let dragging = desktop.editor.origin.is_some();
        let Self { screen, scale } = self;
        let sample = super::sample(s, view);
        let a = desktop.editing_appearance(view);
        let (x, y, width, height) = sample.bounds(&a, screen);
        let (x, y, w, h) = (x * scale, y * scale, width * scale, height * scale);
        let editing = view == desktop.selected;
        let enabled = desktop.options.enabled && desktop.options.active(view);
        let opacity = if enabled {
            1.
        } else if editing {
            0.75
        } else {
            0.5
        };
        let content = sample
            .render(p, &a, (width, height))
            .origin(0., 0.)
            .scale(scale)
            .pin(Some(0.), Some(0.), None, None)
            .inert();
        let widget = el()
            .key(format!("overlay/place/{view:?}"))
            .role("button")
            .label(view.label())
            .help(tr!("overlay.position_help"))
            .focusable(true)
            .size(w, h)
            .hit_slop_xy((12. - w / 2.).max(0.), (12. - h / 2.).max(0.))
            .pin(Some(x), Some(y), None, None)
            .radius(3.)
            .border(
                if editing { 2. } else { 1. },
                if editing { p.accent_soft } else { p.line },
            )
            .hover_border(p.accent_soft)
            .cursor(if dragging && editing {
                Cursor::Grabbing
            } else {
                Cursor::Grab
            })
            .on_press(move |s: &mut State| s.manager.desktop.select_view(view))
            .on_drag(move |s: &mut State, drag, tx| self.drag(s, view, Gesture::Move, drag, tx))
            .on_key_preview(move |s: &mut State, event, _| self.nudge(s, view, event))
            .child(
                el().size(w, h)
                    .pin(Some(0.), Some(0.), None, None)
                    .clip_rounded(3.)
                    .layer_opacity(opacity)
                    .child(content),
            );
        preview = preview.child(widget);
        if editing {
            for (i, (left, top)) in [(true, true), (false, true), (false, false), (true, false)]
                .into_iter()
                .enumerate()
            {
                let corner = Gesture::Resize { left, top };
                let cx = if left { x - 4. } else { x + w + 4. };
                let offset = (10. - h / 2.).max(4.);
                let cy = if top { y - offset } else { y + h + offset };
                preview = preview.child(
                    el().key(format!("overlay/resize/{view:?}/{i}"))
                        .label(tr!("overlay.width"))
                        .size(16., 16.)
                        .pin(Some(cx - 8.), Some(cy - 8.), None, None)
                        .center()
                        .cursor(if left == top {
                            Cursor::ResizeNwse
                        } else {
                            Cursor::ResizeNesw
                        })
                        .on_drag(move |s: &mut State, drag, tx| {
                            self.drag(s, view, corner, drag, tx)
                        })
                        .child(
                            el().size(10., 10.)
                                .radius(2.)
                                .fill(p.card)
                                .border(2., p.accent_soft),
                        ),
                );
            }
        }
        preview
    }

    fn drag(self, s: &mut State, view: View, gesture: Gesture, drag: &Drag, tx: &mut Tx) {
        if drag.phase == Phase::Down {
            let sample = super::sample(s, view);
            let desktop = &mut s.manager.desktop;
            desktop.select_view(view);
            desktop.editor.origin = Some((desktop.editing_appearance(view), sample));
            tx.focus(format!("overlay/place/{view:?}"), false);
        }
        let desktop = &mut s.manager.desktop;
        let Some((origin, sample)) = desktop.editor.origin.as_ref() else {
            return;
        };
        let origin = *origin;
        let finished = drag.phase == Phase::Up;
        let next = if drag.cancelled() {
            origin
        } else {
            let delta = match gesture {
                Gesture::Place => (drag.x / self.scale, drag.y / self.scale),
                _ => (drag.dx / self.scale, drag.dy / self.scale),
            };
            self.adjust(sample, origin, gesture, delta, !tx.mods().shift)
        };
        if finished {
            desktop.editor.origin = None;
        }
        let changed = desktop.editing_appearance(view) != next;
        if changed {
            desktop.move_view(view, next);
        }
        if finished && next != origin {
            s.save_overlay();
        }
        if changed || finished {
            s.sync_overlay();
        }
        tx.settle();
    }

    fn nudge(self, s: &mut State, view: View, event: &KeyEvent) -> bool {
        let mods = event.mods;
        if mods.ctrl
            || mods.logo
            || mods.cmd
            || mods.alt
            || s.manager.desktop.editor.origin.is_some()
        {
            return false;
        }
        let step = if mods.shift { 10. } else { 1. };
        let delta = match event.key {
            Key::Left => (-step, 0.),
            Key::Right => (step, 0.),
            Key::Up => (0., -step),
            Key::Down => (0., step),
            _ => return false,
        };
        s.manager.desktop.select_view(view);
        let origin = s.manager.desktop.editing_appearance(view);
        let next = self.adjust(&super::sample(s, view), origin, Gesture::Move, delta, false);
        s.position_overlay(view, next);
        true
    }

    fn adjust(
        self,
        sample: &super::Content,
        mut a: Appearance,
        gesture: Gesture,
        (dx, dy): (f32, f32),
        snap: bool,
    ) -> Appearance {
        if !matches!(gesture, Gesture::Place) && dx == 0. && dy == 0. {
            return a;
        }
        let (x, y, w, h) = sample.bounds(&a, self.screen);
        let threshold = if snap { 5. / self.scale } else { 0. };
        let (x, y, threshold) = match gesture {
            Gesture::Move => (x + dx, y + dy, threshold),
            Gesture::Place => (dx - w * 0.5, dy - h * 0.5, threshold),
            Gesture::Resize { left, top } => {
                let ratio = h / w;
                let horizontal = if left { -dx } else { dx };
                let vertical = if top { -dy } else { dy };
                let width = w + (horizontal + vertical * ratio) / (1. + ratio * ratio);
                let (min, max) = Appearance::WIDTH;
                a.width_percent = ((width * 100. / self.screen.0).round() as u16).clamp(min, max);
                let (_, _, nw, nh) = sample.bounds(&a, self.screen);
                (
                    if left { x + w - nw } else { x },
                    if top { y + h - nh } else { y },
                    0.,
                )
            }
        };
        let (l, t, _, _) = sample.bounds(&Appearance { x: 0, y: 0, ..a }, self.screen);
        let (r, b, _, _) = sample.bounds(
            &Appearance {
                x: 10000,
                y: 10000,
                ..a
            },
            self.screen,
        );
        if !matches!(gesture, Gesture::Move) || dx != 0. {
            a.x = position(x, l, r, a.x, threshold);
        }
        if !matches!(gesture, Gesture::Move) || dy != 0. {
            a.y = position(y, t, b, a.y, threshold);
        }
        a
    }
}

fn position(value: f32, min: f32, max: f32, old: u16, threshold: f32) -> u16 {
    if max <= min {
        return old;
    }
    let span = max - min;
    let relative = ((value - min) / span).clamp(0., 1.);
    let nearest = (relative * 2.).round() * 0.5;
    if (nearest - relative).abs() * span <= threshold {
        (nearest * 10000.) as u16
    } else {
        (relative * 10000.).round() as u16
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime};

    fn runtime() -> Runtime<State> {
        fn preview(s: &State, cx: &mut Cx<State>) -> El {
            editor(s, &s.manager.appearance.for_window(cx), 600., 320.)
        }
        let mut state = State::new();
        state.connect_virtual(&keyboards::DYGMA_DEFY);
        let env = Env {
            system_dark: true,
            scale: 1.,
        };
        let mut rt = Runtime::new(state, preview, (640., 320.), env);
        rt.frame(1.);
        rt
    }

    #[test]
    fn disabled_views_can_be_moved_and_nudged_independently() {
        let mut rt = runtime();
        let before = rt.state.manager.desktop.options;
        let (x, y) = rt.find("overlay/place/Speed").unwrap();
        let (cx, cy) = rt.find("overlay/canvas").unwrap();
        rt.pointer_down(x, y);
        rt.frame(1.);
        rt.pointer_move(cx + 2., cy);
        rt.frame(1.);
        rt.pointer_up(cx + 2., cy);
        rt.frame(1.);
        assert_eq!(rt.state.manager.desktop.selected, View::Speed);
        let a = rt.state.manager.desktop.options.speed.appearance;
        assert_eq!((a.x, a.y), (5000, 5000));
        rt.key(KeyEvent {
            key: Key::Left,
            mods: Default::default(),
        });
        rt.frame(1.);
        let after = rt.state.manager.desktop.options;
        assert!(after.speed.appearance.x < a.x);
        assert_eq!(after.speed.appearance.y, a.y);
        assert_eq!(after.keys, before.keys);
        assert_eq!(after.layer, before.layer);
        assert!(!after.enabled);
    }

    #[test]
    fn cancelling_a_drag_restores_the_original_position() {
        let mut rt = runtime();
        let before = rt.state.manager.desktop.options;
        let (x, y) = rt.find("overlay/place/Layer").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x + 25., y - 25.);
        rt.frame(1.);
        assert_ne!(rt.state.manager.desktop.options, before);
        rt.cancel_pointer();
        rt.frame(1.);
        assert_eq!(rt.state.manager.desktop.options, before);
        assert!(rt.state.manager.desktop.editor.origin.is_none());
    }

    #[test]
    fn dragging_each_corner_keeps_the_opposite_corner_fixed() {
        for (i, (dx, dy)) in [(26., 10.), (-26., 10.), (-26., -10.), (26., -10.)]
            .into_iter()
            .enumerate()
        {
            let mut rt = runtime();
            let opposite = format!("overlay/resize/Layer/{}", (i + 2) % 4);
            let (ax, ay) = rt.find(&opposite).unwrap();
            let (x, y) = rt.find(&format!("overlay/resize/Layer/{i}")).unwrap();
            rt.pointer_down(x, y);
            rt.pointer_move(x + dx, y + dy);
            rt.frame(1.);
            rt.pointer_up(x + dx, y + dy);
            rt.frame(1.);
            assert!(rt.state.manager.desktop.options.layer.width_percent < 40);
            let (bx, by) = rt.find(&opposite).unwrap();
            assert!((ax - bx).abs() <= 1. && (ay - by).abs() <= 1.);
        }
    }

    #[test]
    fn positioning_clamps_and_keeps_alignment_if_no_space_remains() {
        assert_eq!(position(-100., 20., 200., 5000, 0.), 0);
        assert_eq!(position(220., 20., 200., 5000, 0.), 10000);
        assert_eq!(position(114., 20., 200., 0, 5.), 5000);
        assert_eq!(position(114., 20., 200., 0, 0.), 5222);
        assert_eq!(position(99., 0., 0., 8543, 5.), 8543);
    }
}
