use crate::{
    app::{Keyboard, Page, State, Tone},
    model::artwork,
    ui::{
        components::{controls, surface},
        theme::{self, Palette},
    },
};
use keyboard_links::{Host, Status, Telemetry};
use nice_view::{
    DisplayMode, Frame, HEIGHT, Kind, Layout, Page as Screen, Screens, View, WIDTH, Widget,
};
use rune::{
    Cursor, Drag, El, FileDialogOptions, FileHandle, ImageFilter, Key, Phase, Pixels, Tx, col, el,
    row, text,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ConnectionPreview {
    #[default]
    Live,
    Usb,
    Bluetooth,
}

#[derive(Default)]
pub(crate) struct Editor {
    side: usize,
    pub page: Screen,
    connection: ConnectionPreview,
    caption: rune::TextEdit,
    pub selected: Option<usize>,
    drag: Option<(Widget, Widget)>,
    status: Option<config_protocol::ScreenStatus>,
    next_status: f64,
    ms: u64,
}

impl Editor {
    pub(crate) fn reloaded(&self) -> Self {
        Self {
            side: self.side,
            page: self.page,
            connection: self.connection,
            ..Self::default()
        }
    }

    fn select(&mut self, side: usize, index: Option<usize>) {
        self.page = self.page_for(side);
        self.side = side;
        self.selected = index;
        self.drag = None;
    }

    fn select_widget(&mut self, side: usize, index: usize, w: Widget) {
        self.select(side, Some(index));
        let text = if w.kind == Kind::LayerLabel {
            "LAYER"
        } else {
            std::str::from_utf8(w.caption()).unwrap_or_default()
        };
        self.caption = rune::TextEdit::new(text.to_owned());
    }

    fn page_for(&self, side: usize) -> Screen {
        if self.page == Screen::Bluetooth && side == 1 {
            Screen::Main
        } else {
            self.page
        }
    }

    fn preview(&self, screens: &Screens, side: usize) -> Layout {
        let mut layout = screens.layouts[side];
        let page = self.page_for(side);
        let mut widgets = layout.page(page);
        if side == self.side
            && let (Some(i), Some((_, w))) = (self.selected, self.drag)
        {
            widgets[i] = Some(w);
        }
        layout.set_page(page, widgets);
        layout
    }
}

pub(crate) fn tick(s: &mut State, t: f64, tx: &mut Tx) -> bool {
    if s.page != Page::Screens || s.ui.panel.is_some() {
        return false;
    }
    let Some(screens) = s.ready().and_then(|kb| kb.screens) else {
        return false;
    };
    if !s.simulated() {
        if t >= s.ui.screen.next_status {
            s.ui.screen.next_status = t + 1.;
            if s.pending == 0 && !s.saving && !s.discarding {
                s.send(&config_protocol::Request::ReadScreenStatus, |s, r| {
                    if let config_protocol::Response::ScreenStatus(status) = r {
                        s.ui.screen.status = Some(status);
                    }
                });
            }
        }
        tx.wake_at(s.ui.screen.next_status);
    }
    if !screens
        .layouts
        .iter()
        .enumerate()
        .any(|(i, layout)| layout.animated_on(s.ui.screen.page_for(i)))
    {
        return false;
    }
    let frame = nice_view::FRAME_MS;
    let ms = (t * 1000.) as u64;
    tx.wake_at(t + (frame - ms % frame) as f64 / 1000.);
    let previous = std::mem::replace(&mut s.ui.screen.ms, ms);
    ms / frame != previous / frame
}

fn title(kind: Kind, right: bool) -> &'static str {
    match kind {
        Kind::Rectangle => tr!("screens.rectangle"),
        Kind::Outline => tr!("screens.outline"),
        Kind::Text => tr!("macros.text"),
        Kind::Connection => tr!("screens.connection"),
        Kind::Bars => tr!("screens.bars"),
        Kind::Radio => tr!("screens.radio"),
        Kind::SlotMark => tr!("screens.slot_mark"),
        Kind::SlotState => tr!("screens.slot_state"),
        Kind::Picture => tr!("screens.picture"),
        Kind::Header => tr!("screens.header"),
        Kind::Status => tr!("screens.status"),
        Kind::Divider => tr!("screens.divider"),
        Kind::LayerLabel => tr!("screens.layer"),
        Kind::LayerNumber => tr!("screens.number"),
        Kind::LayerName => tr!("screens.name"),
        Kind::Logo => tr!("screens.logo"),
        Kind::Gauge => tr!("screens.gauge"),
        Kind::Percentage => tr!("screens.percent"),
        Kind::Voltage => tr!("screens.voltage"),
        Kind::Source => tr!("screens.source"),
        Kind::Signal if right => tr!("screens.signal"),
        Kind::Signal => tr!("screens.rssi"),
        Kind::Locks => tr!("screens.locks"),
        Kind::OtherBattery => tr!("screens.other_battery"),
        Kind::OtherVoltage => tr!("screens.other_voltage"),
        Kind::SplitLink => tr!("screens.link"),
    }
}

fn readings(kb: &Keyboard, sample: bool, editor: &Editor) -> [View; 2] {
    let live = editor.status.unwrap_or_default();
    let mut halves = Telemetry::default();
    let mut usb = [false; 2];
    if sample {
        halves.left.level = Some(81);
        halves.left.millivolts = 4010;
        halves.right.level = Some(68);
        halves.right.millivolts = 3910;
        halves.right.connected = true;
    } else if let Some(sides) = kb.sides {
        for (index, info) in [&mut halves.left, &mut halves.right]
            .into_iter()
            .enumerate()
        {
            info.level = sides[index].level;
            info.millivolts = kb.millivolts[index];
            info.connected = sides[index].connected;
            usb[index] = info.connected && sides[index].status.is_none();
        }
    }
    let layer = kb.active_layer.unwrap_or(0);
    let mut layer_name = [0; keyboard_links::LAYER_NAME_BYTES];
    if let Some(name) = kb.layer_names.get(usize::from(layer)) {
        let n = name.len().min(layer_name.len());
        layer_name[..n].copy_from_slice(&name.as_bytes()[..n]);
    }
    let host = match (editor.connection, sample) {
        (ConnectionPreview::Usb, _) => Host::Usb,
        (ConnectionPreview::Bluetooth, _) | (ConnectionPreview::Live, true) => Host::Bluetooth {
            slot: 0,
            rssi_dbm: Some(-59),
        },
        (ConnectionPreview::Live, false) => match live.bluetooth {
            Some((slot, rssi_dbm)) => Host::Bluetooth { slot, rssi_dbm },
            None => Host::Usb,
        },
    };
    let status = Status {
        host,
        online: true,
        layer,
        layer_name,
        locks: live.locks,
        halves,
    };
    [
        View::Wireless {
            status,
            active: true,
            saved: true,
            usb: usb[0] || editor.connection == ConnectionPreview::Usb,
        },
        View::Right {
            signal_percent: if sample {
                Some(78)
            } else {
                live.signal.filter(|_| halves.right.connected)
            },
            level: halves.right.level,
            millivolts: halves.right.millivolts,
            usb: usb[1],
        },
    ]
}

fn pixels(view: View, layout: &Layout, ms: u64) -> Pixels {
    let mut frame = Frame::WHITE;
    view.render_layout(&mut frame, layout, ms);
    let mut rgba = Vec::with_capacity(usize::from(WIDTH) * usize::from(HEIGHT) * 4);
    for y in 0..usize::from(HEIGHT) {
        for x in 0..usize::from(WIDTH) {
            let c = if frame.white(159 - y, x) { 255 } else { 0 };
            rgba.extend_from_slice(&[c, c, c, 255]);
        }
    }
    Pixels::from_rgba(WIDTH.into(), HEIGHT.into(), rgba)
}

fn edit(s: &mut State, side: usize, change: impl FnOnce(&mut Layout)) {
    if let Some(screens) = s.ready().and_then(|kb| kb.screens) {
        let mut layout = screens.layouts[side];
        let page = s.ui.screen.page_for(side);
        let main = layout.widgets;
        layout.widgets = layout.page(page);
        change(&mut layout);
        let edited = layout.widgets;
        layout.widgets = main;
        layout.set_page(page, edited);
        if !layout.has_picture() {
            layout.media = nice_view::Media::EMPTY;
        }
        s.set_screen(side, layout);
    }
}

fn overlaps(w: Widget, other: Widget) -> bool {
    let (width, height) = w.size();
    let (ow, oh) = other.size();
    w.x < other.x + ow && other.x < w.x + width && w.y < other.y + oh && other.y < w.y + height
}

fn add(s: &mut State, side: usize, kind: Kind, point: Option<(i32, i32)>) {
    let Some(mut layout) = s
        .ready()
        .and_then(|kb| kb.screens)
        .map(|screens| screens.layouts[side])
    else {
        return;
    };
    let page = s.ui.screen.page_for(side);
    if !layout.enabled || !page.accepts(kind, side == 1) || !layout.available(kind) {
        return;
    }
    layout.widgets = layout.page(page);
    let Some(index) = layout.widgets[..layout.capacity()]
        .iter()
        .position(Option::is_none)
    else {
        return;
    };
    let mut widget = kind.widget(0, 0, 1);
    let (w, h) = widget.size();
    let (x, y) = point.unwrap_or((i32::from(WIDTH) / 2, i32::from(HEIGHT) / 2));
    widget.place(x - i32::from(w) / 2, y - i32::from(h) / 2);
    if point.is_none() {
        'search: for y in 0..=HEIGHT - h {
            for x in 0..=WIDTH - w {
                let candidate = Widget { x, y, ..widget };
                if layout
                    .widgets
                    .iter()
                    .flatten()
                    .all(|other| !overlaps(candidate, *other))
                {
                    widget = candidate;
                    break 'search;
                }
            }
        }
    }
    s.ui.screen.select_widget(side, index, widget);
    edit(s, side, |l| l.widgets[index] = Some(widget));
}

fn drag(
    s: &mut State,
    (side, index): (usize, usize),
    w: Widget,
    zoom: f32,
    resize: bool,
    d: &Drag,
    tx: &mut Tx,
) {
    let editor = &mut s.ui.screen;
    if d.phase == Phase::Down {
        editor.select_widget(side, index, w);
        editor.drag = Some((w, w));
        tx.focus(format!("screen/{side}/widget/{index}"), false);
    }
    if d.cancelled() {
        editor.drag = None;
        return;
    }
    let Some((origin, current)) = &mut editor.drag else {
        return;
    };
    if d.dx == 0. && d.dy == 0. {
        *current = *origin;
        if d.phase == Phase::Up {
            editor.drag = None;
        }
        return;
    }
    if resize {
        let (width, height) = origin.size();
        let mut dx = (d.dx / zoom).round() as i32;
        let dy = (d.dy / zoom).round() as i32;
        if origin.kind == Kind::Logo && dy.abs() > dx.abs() {
            dx = (dy * 58) / 54;
        }
        *current = *origin;
        let max_w = if origin.kind == Kind::Logo {
            (u16::from(HEIGHT - origin.y) * 58 / 54).min(68) as u8
        } else {
            WIDTH
        };
        let width = (i32::from(width) + dx).clamp(1, i32::from(max_w.min(WIDTH - origin.x))) as u8;
        let height = (i32::from(height) + dy).clamp(1, i32::from(HEIGHT - origin.y)) as u8;
        current.set_bounds(width, height);
    } else {
        let mut x = i32::from(origin.x) + (d.dx / zoom).round() as i32;
        let mut y = i32::from(origin.y) + (d.dy / zoom).round() as i32;
        if !tx.mods().shift {
            let (width, height) = origin.size();
            let snap = |v: &mut i32, max: u8| {
                for target in [0, i32::from(max / 2), i32::from(max)] {
                    if (*v - target).abs() <= 1 {
                        *v = target;
                        break;
                    }
                }
            };
            if d.dx != 0. {
                snap(&mut x, WIDTH - width);
            }
            if d.dy != 0. {
                snap(&mut y, HEIGHT - height);
            }
        }
        current.place(x, y);
    }
    if d.phase == Phase::Up {
        let next = *current;
        editor.drag = None;
        edit(s, side, |layout| layout.widgets[index] = Some(next));
    }
    tx.settle();
}

fn import_art(s: &mut State, side: usize, result: std::io::Result<Vec<u8>>) {
    let Some(mut layout) = s
        .ready()
        .and_then(|kb| kb.screens)
        .map(|screens| screens.layouts[side])
    else {
        return;
    };
    if !layout.enabled || s.page != Page::Screens {
        return;
    }
    let page = s.ui.screen.page_for(side);
    let mut widgets = layout.page(page);
    let index_of = |kind| {
        widgets
            .iter()
            .position(|item| item.is_some_and(|w| w.kind == kind))
    };
    let Some(index) = index_of(Kind::Picture)
        .or_else(|| index_of(Kind::Logo))
        .or_else(|| {
            widgets[..layout.capacity()]
                .iter()
                .position(Option::is_none)
        })
    else {
        return s.notify(Tone::Bad, tr!("screens.full"));
    };
    let widget = match widgets[index] {
        Some(w) if w.kind == Kind::Picture => w,
        Some(w) => {
            let mut picture = Kind::Picture.widget(w.x, w.y, 3);
            picture.place(i32::from(w.x), i32::from(w.y) - 2);
            picture
        }
        None => Kind::Picture.widget(5, 45, 3),
    };
    widgets[index] = Some(widget);
    layout.set_page(page, widgets);
    let budget = layout.media_pixels();
    if budget < 256 {
        return s.notify(Tone::Bad, tr!("screens.storage"));
    }
    let Some(media) = result
        .ok()
        .and_then(|bytes| artwork::convert_to_fit(&bytes, budget))
    else {
        return s.notify(Tone::Bad, tr!("screens.invalid"));
    };
    layout.media = media;
    s.ui.screen.select_widget(side, index, widget);
    s.set_screen(side, layout);
}

fn read_art(s: &mut State, side: usize, file: &FileHandle) {
    if file
        .size()
        .is_some_and(|bytes| bytes > artwork::MAX_BYTES as u64)
    {
        return s.notify(Tone::Bad, tr!("screens.invalid"));
    }
    #[cfg(not(target_arch = "wasm32"))]
    import_art(s, side, file.read_bytes());
    #[cfg(target_arch = "wasm32")]
    if let Some(handle) = s.handle.clone() {
        let file = file.clone();
        let id = s.id;
        wasm_bindgen_futures::spawn_local(async move {
            let bytes = file.read().await;
            handle.update(move |s, _| {
                if s.id == id {
                    import_art(s, side, bytes);
                }
            });
        });
    }
}

fn choose_art(s: &mut State, side: usize, tx: &mut Tx) {
    let id = s.id;
    let mut options =
        FileDialogOptions::new().filter(tr!("screens.picture"), &["png", "jpg", "jpeg", "gif"]);
    options.title = tr!("screens.import").into();
    tx.pick_file(options, move |s: &mut State, file, _| {
        if s.id != id || s.page != Page::Screens {
            return;
        }
        match file {
            Ok(Some(file)) => read_art(s, side, &file),
            Err(e) => s.notify(Tone::Bad, tr!("backup.no_file_dialog_e", e = e)),
            Ok(None) => (),
        }
    });
}

fn preview(s: &State, p: &Palette, side: usize, layout: Layout, view: View, zoom: f32) -> El {
    let editor = &s.ui.screen;
    let active = editor.side == side;
    let name = if side == 0 {
        tr!("nav.left")
    } else {
        tr!("nav.right")
    };
    let width = f32::from(WIDTH) * zoom;
    let height = f32::from(HEIGHT) * zoom;
    let mut panel = el()
        .key(format!("screen/{side}/canvas"))
        .size(width, height)
        .label(name)
        .on_press(move |s: &mut State| s.ui.screen.select(side, None));
    if layout.enabled {
        panel = panel
            .pixels(&pixels(view, &layout, editor.ms))
            .image_filter(ImageFilter::Nearest)
            .on_drop_file_handles(move |s: &mut State, files, _| {
                if let [file] = files {
                    read_art(s, side, file)
                }
            })
            .on_payload_drop_as(move |s: &mut State, kind: &Kind, pt, _| {
                add(
                    s,
                    side,
                    *kind,
                    Some(((pt.x / zoom).round() as i32, (pt.y / zoom).round() as i32)),
                )
            });
        let widgets = layout.page(view.page());
        let items = widgets.iter().copied().enumerate();
        let background = |w: Widget| w.kind.shape() || w.kind == Kind::SlotMark;
        for (index, widget) in items
            .clone()
            .filter(|(_, w)| w.is_some_and(background))
            .chain(items.filter(|(_, w)| !w.is_some_and(background)))
        {
            let Some(w) = widget else {
                continue;
            };
            let w = view.positioned(w);
            let selected = active && editor.selected == Some(index);
            let (ww, hh) = w.size();
            panel = panel.child(
                el().key(format!("screen/{side}/widget/{index}"))
                    .role("button")
                    .focusable(true)
                    .label(title(w.kind, side == 1))
                    .size(f32::from(ww) * zoom, f32::from(hh) * zoom)
                    .hit_slop_xy(0., (6. - f32::from(hh) * zoom / 2.).max(0.))
                    .pin(
                        Some(f32::from(w.x) * zoom),
                        Some(f32::from(w.y) * zoom),
                        None,
                        None,
                    )
                    .cursor(if selected && editor.drag.is_some() {
                        Cursor::Grabbing
                    } else {
                        Cursor::Grab
                    })
                    .border(
                        if selected { 2. } else { 0. },
                        if selected { p.accent } else { p.line },
                    )
                    .hover_border(p.accent_soft)
                    .on_drag(move |s: &mut State, d, tx| {
                        drag(s, (side, index), w, zoom, false, d, tx)
                    })
                    .on_key_preview(move |s: &mut State, e, _| {
                        if e.mods.ctrl || e.mods.cmd || e.mods.alt || e.mods.logo {
                            return false;
                        }
                        let step = if e.mods.shift { 5 } else { 1 };
                        let (dx, dy) = match e.key {
                            Key::Left => (-step, 0),
                            Key::Right => (step, 0),
                            Key::Up => (0, -step),
                            Key::Down => (0, step),
                            _ => return false,
                        };
                        s.ui.screen.select_widget(side, index, w);
                        edit(s, side, |layout| {
                            let mut next = w;
                            next.place(i32::from(w.x) + dx, i32::from(w.y) + dy);
                            layout.widgets[index] = Some(next);
                        });
                        true
                    }),
            );
        }
        if active
            && !layout.legacy
            && let Some(index) = editor.selected
            && let Some(w) = widgets[index]
            && w.kind.resizable()
        {
            let (ww, hh) = w.size();
            let x = (f32::from(w.x + ww) * zoom - 7.).clamp(0., width - 11.);
            let y = (f32::from(w.y + hh) * zoom - 7.).clamp(0., height - 11.);
            panel = panel.child(
                el().key(format!("screen/{side}/resize"))
                    .size(11., 11.)
                    .pin(Some(x), Some(y), None, None)
                    .border(1., p.text)
                    .radius(2.)
                    .fill(p.accent)
                    .hit_slop_xy(3., 3.)
                    .cursor(Cursor::ResizeNwse)
                    .on_drag(move |s: &mut State, d, tx| {
                        drag(s, (side, index), w, zoom, true, d, tx)
                    }),
            );
        }
    } else {
        panel = panel
            .fill(p.well)
            .center()
            .child(text(tr!("screens.off")).font(theme::SMALL).color(p.muted));
    }
    col()
        .items_center()
        .gap(10.)
        .child(
            row()
                .w(width + 16.)
                .items_center()
                .justify_between()
                .child(controls::chip(
                    p,
                    format!("screen/{side}/select"),
                    name,
                    active,
                    true,
                    move |s| s.ui.screen.select(side, None),
                ))
                .child(controls::switch(
                    p,
                    format!("screen/{side}/power"),
                    name,
                    layout.enabled,
                    move |s| {
                        s.ui.screen.select(side, None);
                        edit(s, side, |layout| layout.enabled = !layout.enabled);
                    },
                )),
        )
        .child(
            el().padding(7.)
                .radius(9.)
                .fill(p.well)
                .border(2., if active { p.accent } else { p.line })
                .child(panel),
        )
}

fn properties(
    editor: &Editor,
    p: &Palette,
    side: usize,
    layout: Layout,
    index: usize,
    w: Widget,
) -> El {
    let update = move |s: &mut State, next: Option<Widget>| {
        edit(s, side, |layout| layout.widgets[index] = next)
    };
    let mut body = col().gap(10.);
    let (width, height) = w.size();
    let position = format!("X {}   Y {}    {} × {} px", w.x, w.y, width, height);
    body = body.child(
        row()
            .items_center()
            .gap(8.)
            .flex_wrap()
            .child(text(position).font(theme::SMALL).color(p.soft))
            .child(controls::chip(
                p,
                "screen/centre",
                tr!("screens.centre"),
                false,
                true,
                move |s| {
                    update(
                        s,
                        Some(Widget {
                            x: (WIDTH - width) / 2,
                            centre_idle: false,
                            ..w
                        }),
                    )
                },
            )),
    );
    if !layout.legacy && matches!(w.kind, Kind::Text | Kind::LayerLabel) {
        let field = controls::field(
            p,
            "screen/text",
            tr!("macros.text"),
            &editor.caption,
            0.,
            |s| &mut s.ui.screen.caption,
            |_| {},
        )
        .w_full()
        .max_len(nice_view::TEXT_LEN)
        .select_all_on_focus(true)
        .on_input_change(move |s: &mut State, _| {
            let mut next = w;
            next.kind = Kind::Text;
            next.set_text(&s.ui.screen.caption.text);
            let text = String::from_utf8_lossy(next.caption());
            if text != s.ui.screen.caption.text {
                s.ui.screen.caption.amend_text(text.into_owned());
            }
            update(s, Some(next));
        });
        body = body.child(field);
    }
    if matches!(w.kind, Kind::SlotMark | Kind::SlotState) {
        let mut slots = row().gap(5.).flex_wrap();
        for slot in 1..=5 {
            slots = slots.child(controls::chip(
                p,
                format!("screen/slot/{slot}"),
                &format!("BT{slot}"),
                slot == w.slot,
                true,
                move |s| update(s, Some(Widget { slot, ..w })),
            ));
        }
        body = body.child(slots.key("screen/slots"));
    }
    if w.kind.resizable() && !layout.legacy {
        for (axis, label, value, max) in [
            ("width", tr!("overlay.width"), width, WIDTH),
            ("height", tr!("screens.height"), height, HEIGHT),
        ] {
            if w.kind == Kind::Logo && axis == "height" {
                continue;
            }
            let apply = move |s: &mut State, n: u8| {
                let mut next = w;
                if axis == "width" {
                    next.set_bounds(n, height);
                } else {
                    next.set_bounds(width, n);
                }
                update(s, Some(next));
            };
            let track = controls::slider(
                p,
                format!("screen/{axis}"),
                label,
                f32::from(value - 1) / f32::from(max - 1),
                move |s, x, _| apply(s, 1 + (x.clamp(0., 1.) * f32::from(max - 1)).round() as u8),
                move |s, by, _| apply(s, (i32::from(value) + by).clamp(1, i32::from(max)) as u8),
            );
            body = body.child(
                row()
                    .key(format!("screen/axis/{axis}"))
                    .items_center()
                    .gap(12.)
                    .child(text(label).font(theme::SMALL).color(p.soft).w(72.))
                    .child(track)
                    .child(
                        text(format!("{value} px"))
                            .font(theme::SMALL)
                            .color(p.soft)
                            .w(46.),
                    ),
            );
        }
    }
    if w.max_scale() > 1 && (!w.kind.resizable() || layout.legacy || w.kind == Kind::Picture) {
        let mut sizes = row().gap(5.).flex_wrap();
        for scale in u8::from(w.kind != Kind::LayerName)..=w.max_scale() {
            let label = if scale == 0 {
                tr!("language.automatic").to_owned()
            } else if w.kind == Kind::Picture {
                let (width, height) = Kind::Picture.widget(0, 0, scale).size();
                format!("{width}×{height}")
            } else {
                format!("{scale}×")
            };
            sizes = sizes.child(controls::chip(
                p,
                format!("screen/size/{scale}"),
                &label,
                scale == w.scale && w.bounds == (0, 0),
                true,
                move |s| {
                    let mut next = w;
                    next.resize(scale);
                    update(s, Some(next));
                },
            ));
        }
        body = body.child(
            controls::labelled(
                p,
                if matches!(w.kind, Kind::Gauge | Kind::Picture) {
                    tr!("screens.scale")
                } else {
                    tr!("screens.size")
                },
                sizes,
            )
            .key("screen/sizes"),
        );
    }
    let mut covered = layout
        .widgets
        .iter()
        .copied()
        .enumerate()
        .filter_map(|(i, item)| {
            let other = item?;
            (i != index && overlaps(w, other)).then_some((i, other))
        })
        .peekable();
    if covered.peek().is_some() {
        let choices = covered.map(|(i, other)| {
            controls::chip(
                p,
                format!("screen/overlap/{i}"),
                title(other.kind, side == 1),
                false,
                true,
                move |s| s.ui.screen.select_widget(side, i, other),
            )
        });
        body = body.child(
            row()
                .key("screen/overlaps")
                .gap(6.)
                .items_center()
                .flex_wrap()
                .child(
                    text(tr!("screens.together"))
                        .font(theme::SMALL)
                        .color(p.muted),
                )
                .children(choices),
        );
    }
    let mut actions = row()
        .key("screen/actions")
        .flex_wrap()
        .items_center()
        .gap(6.);
    if w.kind.shape() {
        actions = actions.child(controls::chip(
            p,
            "screen/outline",
            tr!("screens.outline"),
            w.kind == Kind::Outline,
            true,
            move |s| {
                update(
                    s,
                    Some(Widget {
                        kind: if w.kind == Kind::Outline {
                            Kind::Rectangle
                        } else {
                            Kind::Outline
                        },
                        ..w
                    }),
                )
            },
        ));
    } else if w.kind != Kind::SlotMark {
        actions = actions.child(controls::chip(
            p,
            "screen/invert",
            tr!("screens.invert"),
            w.inverted,
            true,
            move |s| {
                update(
                    s,
                    Some(Widget {
                        inverted: !w.inverted,
                        ..w
                    }),
                )
            },
        ));
        if !layout.legacy {
            for (front, key, name) in [
                (false, "back", tr!("screens.back")),
                (true, "front", tr!("screens.front")),
            ] {
                let next = layout
                    .widgets
                    .iter()
                    .enumerate()
                    .filter_map(|(i, widget)| {
                        let other = widget.as_ref()?;
                        (!other.kind.shape()
                            && other.kind != Kind::SlotMark
                            && i != index
                            && (i > index) == front)
                            .then_some(i)
                    })
                    .min_by_key(|i| i.abs_diff(index));
                actions = actions.child(controls::chip(
                    p,
                    format!("screen/{key}"),
                    name,
                    false,
                    next.is_some(),
                    move |s| {
                        if let Some(i) = next {
                            edit(s, side, |l| l.widgets.swap(index, i));
                            s.ui.screen.select_widget(side, i, w);
                        }
                    },
                ));
            }
        }
    }
    actions = actions.child(controls::outline(
        p,
        "screen/remove",
        tr!("devices.remove"),
        true,
        move |s| {
            s.ui.screen.select(side, None);
            update(s, None);
        },
    ));
    body = body.child(actions);
    let name = title(w.kind, side == 1);
    if w.kind == Kind::Picture {
        let media = layout.media;
        let mut label = format!("{name}  ·  {} × {} px", media.width(), media.height());
        if media.frames() > 1 {
            label.push_str(&format!("  × {}", media.frames()));
        }
        surface::card(p, &label, body)
    } else {
        surface::card(p, name, body)
    }
}

pub(crate) fn view(s: &State, p: &Palette, kb: &Keyboard) -> El {
    let Some(screens) = kb.screens else {
        return el();
    };
    let editor = &s.ui.screen;
    let side = editor.side;
    let page = editor.page_for(side);
    let mut layout = editor.preview(&screens, side);
    layout.widgets = layout.page(page);
    let width = crate::ui::room();
    let wide = width >= 690.;
    let zoom = if width >= 865. {
        3.
    } else if width >= 350. {
        2.
    } else {
        1.5
    };
    let sample = s.simulated();
    let mut views = readings(kb, sample, editor);
    for (i, view) in views.iter_mut().enumerate() {
        *view = match editor.page_for(i) {
            Screen::Main => *view,
            Screen::Setup => View::Unpaired,
            Screen::Startup => View::Starting,
            Screen::Bluetooth => View::Slots([true, true, false, false, false]),
        };
    }
    for w in layout.widgets.iter_mut().flatten() {
        *w = views[side].positioned(*w);
    }
    let previews = row().gap(16.).items_center().children(
        views
            .into_iter()
            .enumerate()
            .map(|(i, v)| preview(s, p, i, editor.preview(&screens, i), v, zoom)),
    );
    let stage = col()
        .items_center()
        .gap(12.)
        .child(
            text(format!("nice!view    {} × {} px", WIDTH, HEIGHT))
                .font(theme::HEADING)
                .color(p.text),
        )
        .child(previews)
        .child(
            text(if sample || page != Screen::Main {
                tr!("screens.sample")
            } else if !kb.sides.is_some_and(|sides| sides[1].connected) {
                tr!("screens.disconnected")
            } else if !editor.status.is_some_and(|status| status.synchronised) {
                tr!("screens.sync")
            } else if editor.connection != ConnectionPreview::Live {
                tr!("screens.sample")
            } else {
                tr!("screens.live")
            })
            .font(theme::SMALL)
            .color(p.muted),
        );
    let mut settings = col().gap(12.).min_w(0.);
    let mut choices = row().gap(6.).flex_wrap();
    for mode in [DisplayMode::Dark, DisplayMode::Light] {
        let name = if mode == DisplayMode::Dark {
            tr!("theme.dark")
        } else {
            tr!("theme.light")
        };
        choices = choices.child(controls::chip(
            p,
            format!("screen/{mode:?}"),
            name,
            layout.mode == mode,
            layout.enabled,
            move |s| edit(s, side, |l| l.mode = mode),
        ));
    }
    let defaults = Layout::defaults(side == 1, screens.factory_mode, layout.legacy);
    let factory = defaults.page(page);
    let reset = screens.layouts[side].page(page) != factory
        || (page == Screen::Main && (!layout.enabled || layout.mode != defaults.mode));
    let actions = row()
        .gap(8.)
        .flex_wrap()
        .child(controls::outline(
            p,
            "screen/reset",
            tr!("screens.reset"),
            reset,
            move |s| {
                s.ui.screen.select(side, None);
                edit(s, side, |l| {
                    l.widgets = factory;
                    if page == Screen::Main {
                        l.enabled = true;
                        l.mode = defaults.mode;
                    }
                });
            },
        ))
        .child(controls::outline(
            p,
            "screen/clear",
            tr!("screens.clear"),
            layout.enabled && layout.widgets.iter().any(Option::is_some),
            move |s| {
                s.ui.screen.select(side, None);
                edit(s, side, |l| l.widgets.fill(None));
            },
        ));
    settings = settings.child(surface::card(
        p,
        if side == 0 {
            tr!("nav.left")
        } else {
            tr!("nav.right")
        },
        col()
            .gap(12.)
            .child(controls::labelled(p, tr!("overlay.background"), choices))
            .child(actions),
    ));
    if layout.enabled {
        if let Some(index) = editor.selected
            && let Some(w) = layout.widgets[index]
        {
            settings = settings
                .child(properties(editor, p, side, layout, index, w).key("screen/properties"));
        } else {
            settings = settings.child(surface::note(p, tr!("screens.select")).key("screen/select"));
        }
        let full = layout.widgets[..layout.capacity()]
            .iter()
            .all(Option::is_some);
        let mut palette = row().gap(6.).flex_wrap();
        for kind in Kind::ALL
            .into_iter()
            .filter(|k| *k != Kind::Picture && layout.available(*k) && page.accepts(*k, side == 1))
        {
            let button = controls::chip(
                p,
                format!("screen/add/{kind:?}"),
                title(kind, side == 1),
                false,
                !full,
                move |s| add(s, side, kind, None),
            );
            palette = palette.child(if full {
                button
            } else {
                button.cursor(Cursor::Grab).drag_payload(kind)
            });
        }
        let can_import = !full
            || layout
                .widgets
                .iter()
                .flatten()
                .any(|w| matches!(w.kind, Kind::Picture | Kind::Logo));
        let import = controls::button(p, "screen/import", tr!("screens.import"), can_import, false);
        let import = if can_import {
            import.on_press(move |s: &mut State, tx: &mut Tx| choose_art(s, side, tx))
        } else {
            import
        };
        settings = settings.child(surface::card(
            p,
            tr!("screens.add"),
            col()
                .gap(10.)
                .child(
                    text(if full {
                        tr!("screens.full")
                    } else {
                        tr!("screens.guide")
                    })
                    .font(theme::SMALL)
                    .color(p.muted)
                    .wrap(),
                )
                .child(
                    row()
                        .gap(8.)
                        .items_center()
                        .flex_wrap()
                        .child(import)
                        .child(text("PNG · JPEG · GIF").font(theme::SMALL).color(p.muted)),
                )
                .child(palette),
        ));
    }
    let mut tabs = row().gap(6.).flex_wrap();
    for (item, name) in [
        (Screen::Main, tr!("screens.main")),
        (Screen::Bluetooth, tr!("special.bluetooth")),
        (Screen::Startup, tr!("screens.startup")),
        (Screen::Setup, tr!("screens.setup")),
    ] {
        tabs = tabs.child(controls::chip(
            p,
            format!("screen/page/{item:?}"),
            name,
            page == item,
            true,
            move |s| {
                s.ui.screen.page = item;
                let target = if item == Screen::Bluetooth { 0 } else { side };
                s.ui.screen.select(target, None);
            },
        ));
    }
    let tabs = if layout.legacy {
        surface::note(p, tr!("screens.legacy"))
    } else {
        tabs
    };
    let mut toolbar = if wide {
        row().items_center().justify_between().flex_wrap()
    } else {
        col()
    }
    .w_full()
    .gap(12.)
    .child(tabs);
    if page == Screen::Main {
        let mut modes = row().items_center().gap(6.).flex_wrap().child(
            text(tr!("screens.preview"))
                .font(theme::SMALL)
                .color(p.soft),
        );
        for (mode, label) in [
            (ConnectionPreview::Live, tr!("screens.preview_live")),
            (ConnectionPreview::Usb, "USB"),
            (ConnectionPreview::Bluetooth, tr!("special.bluetooth")),
        ] {
            modes = modes.child(controls::chip(
                p,
                format!("screen/preview/{mode:?}"),
                label,
                editor.connection == mode,
                true,
                move |s| s.ui.screen.connection = mode,
            ));
        }
        toolbar = toolbar.child(modes);
    }
    let content = if wide {
        row()
            .w_full()
            .gap(16.)
            .items_start()
            .child(stage)
            .child(settings.grow(1.))
    } else {
        col()
            .w_full()
            .gap(12.)
            .child(stage)
            .child(settings.w_full())
    };
    col().gap(12.).w_full().child(toolbar).child(content)
}
