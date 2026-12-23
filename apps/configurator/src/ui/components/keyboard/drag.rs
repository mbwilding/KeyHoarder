use super::{Face, LabelInk, keycap};
use crate::app::{Keyboard, State};
use crate::ui::theme::{self, Palette};
use rune::{DragPayload, El, PayloadHover, PointerPress, el, row, text};

#[derive(Clone, Copy)]
struct DraggedKey {
    session: usize,
    layer: u8,
    index: usize,
    key: &'static keyboards::Key,
    unit: f32,
}

#[derive(Clone, Copy)]
pub struct KeyDrag {
    source: DraggedKey,
    pointer: PointerPress,
    target: Option<usize>,
}

impl KeyDrag {
    pub fn hover(s: &mut State, hover: &PayloadHover, target: Option<usize>) {
        let Some(&source) = hover.downcast_ref::<DraggedKey>() else {
            return;
        };
        if source.session == s.id {
            s.ui.key_drag = hover.point().map(|point| Self {
                source,
                pointer: point.window(),
                target,
            });
        }
    }

    fn destination(&self, layer: u8) -> Option<usize> {
        self.target
            .filter(|&index| (layer, index) != (self.source.layer, self.source.index))
    }

    pub fn preview_swap(
        &self,
        kb: &Keyboard,
        p: &Palette,
        layer: u8,
        index: usize,
        face: &mut Face,
    ) {
        face.ring = None;
        let target = self.destination(layer);
        if (layer, index) == (self.source.layer, self.source.index) {
            let Some(other) = target else {
                face.dimmed = true;
                return;
            };
            face.legend = kb.legend(kb.key(layer, other));
            if self.source.key.led.is_some() && kb.key_led(other).is_some() {
                face.led = kb.led_color(layer, other);
            }
            face.ring = Some(p.accent);
        } else if target == Some(index) {
            face.ring = Some(p.gradient.start);
        }
    }
}

pub(super) fn draggable(cap: El, index: usize, key: &'static keyboards::Key, unit: f32) -> El {
    cap.on_pressing_change(|s: &mut State, pressing, _| {
        s.ui.pressed_layer = pressing.then_some(s.ui.layer);
    })
    .draggable(move |s: &State| {
        Some(DragPayload::new(DraggedKey {
            session: s.id,
            layer: s.ui.pressed_layer.unwrap_or(s.ui.layer),
            index,
            key,
            unit,
        }))
    })
    .drag_preview_opacity(0.)
    .on_payload_hover(move |s: &mut State, hover, _| KeyDrag::hover(s, hover, Some(index)))
    .on_payload_drag_end(|s: &mut State, _, _| s.ui.key_drag = None)
    .on_payload_drop_as(move |s: &mut State, from: &DraggedKey, _, _| {
        if from.session == s.id {
            s.swap_keys(from.layer, from.index, index);
        }
    })
}

pub fn drag_preview(s: &State, p: &Palette, window_width: f32) -> Option<El> {
    let drag = s.ui.key_drag.as_ref()?;
    let PointerPress { x, y } = drag.pointer;
    let kb = s.ready()?;
    let source = drag.source;
    let key = source.key;
    let unit = (source.unit * 1.2).clamp(46., 76.);
    let (w, h) = (key.w * unit, key.h * unit);
    let tilt = (key.r - 6.).to_radians();
    let (sin, cos) = tilt.sin_cos();
    let width = w * cos.abs() + h * sin.abs();
    let height = h * cos.abs() + w * sin.abs();
    let face = Face {
        legend: kb.legend(kb.key(source.layer, source.index)),
        led: kb.led_color(source.layer, source.index),
        ring: Some(p.accent),
        ..Face::default()
    };
    let swapping = drag.destination(s.ui.layer).is_some();
    let across_layers = source.layer != s.ui.layer;
    let edge = if across_layers { 44. } else { 12. };
    let left = (x - width / 2.).clamp(12., (window_width - width - edge).max(12.));
    let lift = unit * 0.5 + 4.;
    let top = if y > height + 8. {
        (y - height - lift).max(8.)
    } else {
        y + lift
    };
    let mut preview = el()
        .key("drag-key")
        .size(width, height)
        .absolute(left, top)
        .raise()
        .inert()
        .child(
            keycap(p, key, &face, unit)
                .absolute((width - w) / 2., (height - h) / 2.)
                .rotate(tilt)
                .radius(unit * 0.14)
                .shadow(5., 12., p.shadow.alpha(0.48)),
        );
    if swapping || across_layers {
        let mut badge = row()
            .absolute((width + w) / 2. - 15., (height + h.min(unit)) / 2. - 15.)
            .h(22.)
            .min_w(22.)
            .px(if across_layers { 6. } else { 3. })
            .gap(3.)
            .center()
            .radius(11.)
            .linear_gradient(
                std::f32::consts::FRAC_PI_2,
                [(0., p.gradient.start), (1., p.gradient.end)],
            )
            .border(1.5, p.page);
        if across_layers {
            badge = badge.child(
                text(format!("#{}", source.layer + 1))
                    .key("drag-origin-layer")
                    .font(theme::SMALL)
                    .color(p.gradient.ink),
            );
        }
        if swapping {
            badge = badge.child(
                LabelInk::from(p.gradient.ink)
                    .icon("M3 8H21L16 3M21 16H3L8 21", [24., 24.], 15., Some(2.5))
                    .key("swap-badge"),
            );
        }
        preview = preview.child(badge);
    }
    Some(preview)
}
