use super::*;
use crate::{
    app::overlay::{KeyMode, Keys},
    model::keycode::{self as kc, Action},
    platform::{self, Os},
    ui::components::{icons, key_label},
};

const CAP: f32 = 0.8;
const PLUS: f32 = 0.46;
const GAP: f32 = 0.3;
const INNER: f32 = 0.94;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Keystrokes {
    strokes: Vec<Vec<u16>>,
    limit: u16,
}

impl Keystrokes {
    pub(crate) fn new(keys: Keys, strokes: Vec<Vec<u16>>) -> Self {
        Self {
            strokes,
            limit: keys.limit,
        }
    }

    pub(super) fn sample(keys: Keys) -> Self {
        use hid_reports::Key::{
            self, A, C, D, E, Enter, F, LCtrl, LShift, P, Q, R, S, T, Tab, V, W, X, Y, Z,
        };
        let examples: &[&[Key]] = if keys.mode == KeyMode::All {
            &[&[Q], &[W], &[E], &[R], &[T], &[Y], &[A], &[S], &[D], &[F]]
        } else {
            &[
                &[LCtrl, C],
                &[LCtrl, A],
                &[LCtrl, X],
                &[LCtrl, V],
                &[LCtrl, F],
                &[LCtrl, S],
                &[LCtrl, Z],
                &[Enter],
                &[Tab],
                &[LCtrl, LShift, P],
            ]
        };
        let start = examples.len().saturating_sub(usize::from(keys.limit));
        Self::new(
            keys,
            examples[start..]
                .iter()
                .map(|codes| codes.iter().map(|&key| key as u16).collect())
                .collect(),
        )
    }

    pub(super) fn height(&self, w: f32) -> f32 {
        let count = f32::from(self.limit.max(1));
        let units = count * CAP + (count - 1.) * GAP;
        (w * 0.17).min((w * INNER / units).max(28.))
    }

    pub(super) fn render(&self, p: &Palette, w: f32, h: f32, ink: Color) -> El {
        let unit = self.height(w).min(h);
        let font = rune::TextStyle::new(unit * 0.38, 600.);
        let gap = unit * GAP;
        let available = w * INNER;
        let mut remaining = available;
        let mut groups = Vec::new();
        for (age, stroke) in self.strokes.iter().rev().enumerate() {
            let caps: Vec<_> = stroke
                .iter()
                .map(|&code| {
                    let legend = Legend::new(code);
                    let width = legend.width(font, unit);
                    (code, legend, width)
                })
                .collect();
            let caps_width = caps.iter().map(|(_, _, w)| *w).sum::<f32>();
            let joins = stroke.len().saturating_sub(1) as f32;
            let compact = caps_width + unit * PLUS * joins > available;
            let separator = if compact { unit * 0.08 } else { unit * PLUS };
            let width = caps_width + separator * joins;
            if age > 0 && width > remaining + 0.01 {
                break;
            }
            remaining -= width + gap;
            let fit = ((available - separator * joins) / caps_width.max(1.)).min(1.);
            let mut group = row()
                .key(format!("overlay/stroke/{}", self.strokes.len() - age - 1))
                .center()
                .size(width.min(available), h)
                .layer_opacity((1. - age as f32 * 0.1).max(0.45));
            for (j, (code, legend, width)) in caps.into_iter().enumerate() {
                if j > 0 {
                    let spacer = el().size(separator, h).center();
                    group = group.child(if compact {
                        spacer
                    } else {
                        spacer.child(text("+").font(font).color(ink))
                    });
                }
                group = group.child(
                    el().size(width * fit, unit * 0.78)
                        .label(kc::name(code))
                        .radius(unit * 0.13)
                        .border(1., p.key_line)
                        .fill(p.raised)
                        .center()
                        .child(legend.draw(font, unit, p.text).scale(fit)),
                );
            }
            groups.push(group);
        }
        row()
            .instant_changes()
            .size(w, h)
            .center()
            .gap(gap)
            .children(groups.into_iter().rev())
    }
}

struct Legend {
    icon: Option<&'static str>,
    label: String,
}

fn system_key(os: Os) -> &'static str {
    match os {
        Os::Mac => "M9 9H6a3 3 0 1 1 3-3v12a3 3 0 1 1-3-3h12a3 3 0 1 1-3 3V6a3 3 0 1 1 3 3H9Z",
        Os::Windows => "M3 3h18v18H3zM3 12h18M12 3v18",
        Os::Linux => "M12 2l10 10-10 10L2 12z",
    }
}

fn usage_icon(usage: u8) -> Option<&'static str> {
    match usage {
        224 | 228 => Some("M4 16l8-8 8 8"),
        225 | 229 => Some(Icon::Shift.path()),
        226 | 230 => Some(platform::OPTION_PATH),
        227 | 231 => Some(system_key(platform::current())),
        41 => Some("M3 3h7M3 3v7M3 3l10 10M14 4a8 8 0 1 1-10 10"),
        76 => Some("M21 12l-6-7H3v14h12zM6 9l6 6M12 9l-6 6"),
        _ => icons::key_path(usage),
    }
}

impl Legend {
    fn new(code: u16) -> Self {
        let icon = |path| Self {
            icon: Some(path),
            label: String::new(),
        };
        let layer = |path, n| Self {
            icon: Some(path),
            label: format!("L{}", u16::from(n) + 1),
        };
        match kc::decode(code) {
            Action::Key { usage, .. } => {
                if let Some(path) = usage_icon(usage) {
                    return Self {
                        icon: Some(path),
                        label: if usage == 230 {
                            "R".into()
                        } else {
                            String::new()
                        },
                    };
                }
            }
            Action::LayerShift(n) => return layer(Icon::Shift.path(), n),
            Action::LayerToggle(n) => return layer("M3 8h17l-4-4M21 16H4l4 4", n),
            Action::LayerLock(n) => return layer("M3 12h16M13 6l6 6-6 6", n),
            Action::OneShotLayer(n) => {
                return layer("M12 2a10 10 0 1 1 0 20 10 10 0 1 1 0-20M9 10l3-3v10", n);
            }
            Action::OneShotModifier(n) => {
                return Self {
                    icon: usage_icon(kc::FIRST_MODIFIER + n),
                    label: "1×".into(),
                };
            }
            Action::Macro(n) => {
                return Self {
                    icon: Some(Icon::Macros.path()),
                    label: (u16::from(n) + 1).to_string(),
                };
            }
            Action::Special(s)
                if !matches!(
                    s.top,
                    "Click" | "Mouse" | "Scroll" | "LED" | "Audio" | "Music"
                ) =>
            {
                if let Some(path) = icons::special_path(s) {
                    return icon(path);
                }
            }
            _ => {}
        }
        Self {
            icon: None,
            label: kc::describe(code).compact(),
        }
    }

    fn width(&self, font: rune::TextStyle, unit: f32) -> f32 {
        if self.label.is_empty() || (self.icon.is_none() && self.label.chars().count() == 1) {
            return unit * CAP;
        }
        let inset = if self.icon.is_some() { 0.94 } else { 0.38 };
        (rune::text::measure(&self.label, &[], font, None).0 + unit * inset).max(unit * CAP)
    }

    fn draw(&self, font: rune::TextStyle, unit: f32, ink: Color) -> El {
        let Some(path) = self.icon else {
            return key_label(&self.label, font, ink);
        };
        let mark = icons::line(path, ink, unit * 0.56);
        if self.label.is_empty() {
            return mark;
        }
        row()
            .items_center()
            .gap(unit * 0.08)
            .child(mark)
            .child(key_label(&self.label, font, ink))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hid_reports::Key;
    use rune::{Env, Runtime};

    fn render(keys: Keystrokes, width: f32) -> Runtime<Keystrokes> {
        let height = keys.height(width);
        let mut rt = Runtime::new(
            keys,
            |keys, cx| {
                let p = crate::ui::theme::Theme::default().for_window(cx);
                keys.render(&p, cx.window_width(), cx.window_height(), p.text)
            },
            (width, height),
            Env {
                system_dark: true,
                scale: 1.,
            },
        );
        rt.frame(1.);
        rt
    }

    #[test]
    fn keys_keep_their_size_as_the_row_fills_and_expires() {
        for (mode, count, width) in [
            (KeyMode::All, 10, 360.),
            (KeyMode::Shortcuts, 3, 360.),
            (KeyMode::Shortcuts, 10, 960.),
        ] {
            let options = Keys {
                mode,
                limit: count,
                ..Default::default()
            };
            let key = if mode == KeyMode::All {
                Key::A
            } else {
                Key::Tab
            };
            let mut key_size = None;
            for n in (1..=count).chain((1..count).rev()) {
                let keys = Keystrokes::new(options, vec![vec![key as u16]; n.into()]);
                let rt = render(keys, width);
                let mut end = 0.;
                for i in 0..n {
                    let [x, y, w, h] = rt.presented(&format!("overlay/stroke/{i}")).unwrap().0;
                    assert!(x >= end - 0.01 && w > 0. && x + w <= width && y == 0.);
                    if i == 0 {
                        assert_eq!((w, h), *key_size.get_or_insert((w, h)));
                    }
                    end = x + w;
                }
                assert!(rt.find(&format!("overlay/stroke/{n}")).is_none());
            }
        }
    }

    #[test]
    fn changing_key_mode_keeps_the_editor_and_overlay_size() {
        for limit in 1..=10 {
            for width in [260., 480., 960.] {
                let height = |mode| {
                    Keystrokes::sample(Keys {
                        mode,
                        limit,
                        ..Keys::default()
                    })
                    .height(width)
                };
                assert_eq!(height(KeyMode::Shortcuts), height(KeyMode::All));
                assert_eq!(height(KeyMode::Off), height(KeyMode::All));
            }
        }
    }

    #[test]
    fn expiring_shortcuts_do_not_leave_ghost_keys() {
        let mut rt = render(
            Keystrokes::new(
                Keys {
                    mode: KeyMode::All,
                    limit: 10,
                    ..Default::default()
                },
                vec![vec![224, 225, 19], vec![224, 6], vec![4], vec![5], vec![6]],
            ),
            480.,
        );
        for index in [0, 2, 0, 0] {
            rt.update(|keys, tx| {
                keys.strokes.remove(index);
                tx.animated();
            });
            for _ in 0..3 {
                rt.frame(1. / 120.);
                let elements = rt.elements();
                assert!(
                    !elements.iter().any(|el| el.exiting),
                    "An expired key is still being drawn"
                );
                let caps = elements.iter().filter(|el| el.border_color.is_some());
                let expected: usize = rt.state.strokes.iter().map(Vec::len).sum();
                assert_eq!(caps.clone().count(), expected);
                let mut end = 0.;
                for cap in caps {
                    let [x, _, w, _] = cap.rect;
                    assert!(x >= end - 0.01, "{x} < {end}");
                    end = x + w;
                }
            }
        }
    }

    #[test]
    fn wide_shortcuts_roll_off_as_whole_groups() {
        let combo = vec![Key::LCtrl as u16, Key::LShift as u16, Key::P as u16];
        let options = Keys {
            mode: KeyMode::All,
            limit: 4,
            ..Default::default()
        };
        let one = render(Keystrokes::new(options, vec![combo.clone()]), 360.);
        let many = render(Keystrokes::new(options, vec![combo.clone(), combo]), 360.);
        assert!(many.find("overlay/stroke/0").is_none());
        assert_eq!(
            one.presented("overlay/stroke/0").unwrap().0,
            many.presented("overlay/stroke/1").unwrap().0
        );
    }

    #[test]
    fn modifiers_and_special_keys_use_graphics_and_layer_numbers_match_the_editor() {
        for key in [
            Key::LCtrl,
            Key::LShift,
            Key::LAlt,
            Key::LGui,
            Key::RAlt,
            Key::Tab,
            Key::Backspace,
            Key::Enter,
            Key::Space,
            Key::VolumeUp,
        ] {
            assert!(Legend::new(key as u16).icon.is_some(), "{key:?}");
        }
        for base in [
            kc::LAYER_SHIFT,
            kc::LAYER_LOCK,
            kc::LAYER_TOGGLE,
            kc::ONESHOT_LAYER,
        ] {
            let cap = Legend::new(base + 2);
            assert!(cap.icon.is_some());
            assert_eq!(cap.label, "L3");
        }
        assert_ne!(system_key(Os::Mac), system_key(Os::Windows));
        assert_ne!(system_key(Os::Linux), system_key(Os::Mac));
    }
}
