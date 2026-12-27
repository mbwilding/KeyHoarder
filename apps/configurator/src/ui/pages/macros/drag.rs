use super::{Macro, Palette, State, TILE_HEIGHT, TILE_WIDTH, TIMELINE};
use rune::{Curve, DragPayload, Easing, El, PayloadHover, PointerPress, Tx, el};

const GUTTER: f32 = 2.;
const PADDING: f32 = 8.;
const SLOT_HEIGHT: f32 = TIMELINE - 12.;

struct StepPayload {
    session: usize,
    index: usize,
    from: usize,
    program: Macro,
}

impl StepPayload {
    fn current(&self, s: &State) -> bool {
        s.id == self.session
            && s.ui.macro_open
            && !s.ui.macro_recording
            && s.ui.macro_index == self.index
            && s.ready().and_then(|kb| kb.macros.get(self.index)) == Some(&self.program)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct StepDrag {
    pub from: usize,
    pub to: Option<usize>,
    pointer: PointerPress,
}

impl StepDrag {
    pub fn hover(s: &mut State, hover: &PayloadHover, to: Option<usize>, tx: &mut Tx) {
        let Some(drag) = hover.downcast_ref::<StepPayload>() else {
            return;
        };
        let next = hover.point().filter(|_| drag.current(s)).map(|point| Self {
            from: drag.from,
            to,
            pointer: point.window(),
        });
        if s.ui.macro_drag == next {
            tx.live_only();
        } else {
            s.ui.macro_drag = next;
        }
    }

    fn width(self) -> f32 {
        rune::memo::layout_size(&format!("step/{}", self.from)).map_or(TILE_WIDTH, |size| size[0])
    }
}

pub fn drag_preview(s: &State, p: &Palette, window_width: f32) -> Option<El> {
    let drag = s.ui.macro_drag?;
    let step = s.ready()?.macros.get(s.ui.macro_index)?.get(drag.from)?;
    let width = drag.width();
    let left = (drag.pointer.x - width / 2.).clamp(0., (window_width - width).max(0.));
    let top = (drag.pointer.y - TILE_HEIGHT / 2. - 22.).max(0.);
    Some(
        super::face(
            p,
            super::step_text(step),
            &super::step_colours(p, step, true),
            super::grip(p.text),
        )
        .key("drag-step")
        .absolute(left, top)
        .w(width)
        .raise()
        .inert()
        .border(2., p.accent)
        .shadow(5., 12., p.shadow.alpha(0.48))
        .rotate(-0.035),
    )
}

pub(super) fn source(tile: El, from: usize) -> El {
    tile.cursor(rune::Cursor::Grab)
        .draggable(move |s: &State| {
            let index = s.ui.macro_index;
            let program = s.ready()?.macros.get(index)?;
            Some(DragPayload::new(StepPayload {
                session: s.id,
                index,
                from,
                program: program.clone(),
            }))
        })
        .drag_threshold(rune::drag_out::DRAG_THRESHOLD + 3.)
        .drag_preview_opacity(0.)
        .on_payload_drag_end(|s: &mut State, _, _| s.ui.macro_drag = None)
}

fn target(area: El, to: usize) -> El {
    area.accepts_payload(|s: &State, payload| {
        payload
            .downcast_ref::<StepPayload>()
            .is_some_and(|drag| drag.current(s))
    })
    .on_payload_hover(move |s: &mut State, hover, tx| StepDrag::hover(s, hover, Some(to), tx))
    .on_payload_drop_as(move |s: &mut State, drag: &StepPayload, _, _| {
        if drag.current(s) {
            s.move_step(drag.from, to);
        }
    })
}

pub(super) fn edge(to: usize) -> El {
    target(el().min_w(PADDING - GUTTER).h(SLOT_HEIGHT), to)
}

pub(super) struct Preview {
    from: usize,
    to: usize,
    width: f32,
}

impl Preview {
    pub(super) fn new(s: &State) -> Option<Self> {
        let drag = s.ui.macro_drag?;
        Some(Self {
            from: drag.from,
            to: drag.to?,
            width: drag.width(),
        })
    }
}

// Only the tiles move. Their slots stay put so shifting a tile never changes the drop target.
pub(super) fn slot(p: &Palette, preview: Option<&Preview>, i: usize, mut tile: El) -> El {
    let mut area = el()
        .key(format!("step-slot/{i}"))
        .px(GUTTER)
        .pt(PADDING)
        .h(SLOT_HEIGHT);
    if let Some(&Preview { from, to, width }) = preview {
        if i == to {
            let right = to > from;
            area = area.child(
                el().key("step-gap")
                    .pin(
                        (!right).then_some(GUTTER),
                        Some(PADDING),
                        right.then_some(GUTTER),
                        None,
                    )
                    .size(width, TILE_HEIGHT)
                    .radius(4.)
                    .fill(p.accent.alpha(0.1))
                    .border(1.5, p.accent.alpha(0.65))
                    .inert(),
            );
        }
        if i == from {
            tile = tile.opacity(0.);
        } else {
            let distance = width + 2. * GUTTER;
            let dx = if from < i && i <= to {
                -distance
            } else if to <= i && i < from {
                distance
            } else {
                0.
            };
            tile = tile
                .inert()
                .animated_changes()
                .offset_motion(Curve::tween(0.14, Easing::EASE_OUT))
                .offset(dx, 0.);
        }
    }
    target(area.child(tile), i)
}
