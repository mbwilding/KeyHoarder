use super::*;

#[derive(Clone, PartialEq, Eq)]
struct Destination {
    display: rune::DisplayTarget,
    follow: bool,
}

pub(super) struct Surface {
    pub host: OverlayHandle<Window>,
    pub visible: bool,
    destination: Option<Destination>,
}

impl Surface {
    fn locate_after_show(&self, index: usize, generation: u64) {
        self.host.after_presented(move |win, outcome, _| {
            if !outcome.is_presented() {
                return;
            }
            win.app.update_if(move |s, _| {
                let d = &s.manager.desktop;
                if d.cursor_output.is_none() && matches!(d.pointer, Some(Ok(_))) {
                    let host = &d.surfaces[index].host;
                    let screen = d.displays.iter().position(|display| {
                        host.screen_to_local(display.position)
                            .is_some_and(|(x, y)| x.abs() < 1. && y.abs() < 1.)
                    });
                    s.cursor_screen(generation, screen);
                }
                false
            });
        });
    }

    pub(super) fn invalidate_display(&mut self) {
        self.destination = None;
    }

    pub fn new(host: OverlayHandle<Window>) -> Self {
        Self {
            host,
            visible: false,
            destination: None,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Data {
    Layer(Stamp),
    Speed(input::Graph),
    Keys(ui::Keystrokes),
    Sample { count: u16 },
}

#[derive(Clone, PartialEq, Eq)]
struct Picture {
    source: usize,
    data: Data,
    appearance: Appearance,
    layouts: ScreenLayouts,
    theme: Theme,
    locale: usize,
    preview: bool,
}

#[derive(Default)]
pub(super) struct Slot {
    pub delay: ShowDelay,
    pub fading: Option<Instant>,
    pub finished: bool,
    surface: usize,
    picture: Option<Picture>,
}

impl Slot {
    pub fn source(&self) -> Option<usize> {
        self.picture.as_ref().map(|p| p.source)
    }
}

impl Desktop {
    fn destination(&self, view: View) -> Destination {
        if self.follows_unknown_screen(view) {
            return Destination {
                display: ui::display_target(false, None, &self.displays),
                follow: true,
            };
        }
        let display = self
            .output(view)
            .and_then(|i| self.displays[i].id.clone())
            .map_or(rune::DisplayTarget::Primary, rune::DisplayTarget::Id);
        Destination {
            display,
            follow: false,
        }
    }

    pub(super) fn follows_cursor(&self) -> bool {
        View::ALL.into_iter().any(|v| {
            self.slots[v.index()].picture.is_some()
                && self.options.appearance(v).display == DisplayChoice::Cursor
        })
    }

    pub(super) fn next_wake(&self, state: &State, now: Instant) -> Option<Duration> {
        let waiting = View::ALL
            .into_iter()
            .filter_map(|v| {
                let (_, start) = self.slots[v.index()].delay.0?;
                Some(
                    Duration::from_millis(self.options.appearance(v).show_delay_ms.into())
                        .saturating_sub(now.saturating_duration_since(start)),
                )
            })
            .min();
        if !self.options.enabled
            || (!self.options.active(View::Speed) && !self.options.active(View::Keys))
        {
            return waiting;
        }
        state
            .sessions()
            .filter(|s| !s.flash.busy())
            .filter_map(|s| {
                s.overlay
                    .input
                    .wake(now, self.options.speed, self.options.keys)
            })
            .chain(waiting)
            .min()
    }
}

impl State {
    fn picture(&self, view: View, now: Instant) -> Option<Picture> {
        let d = &self.manager.desktop;
        let options = &d.options;
        let preview = d.preview_until.is_some() && (d.selected == view || options.active(view));
        if !preview && (!options.enabled || !options.active(view)) {
            return None;
        }
        let (source, data) = if preview
            && view == View::Layer
            && let Some((stamp, _)) = self.overlay_source()
        {
            (stamp.id, Data::Layer(stamp))
        } else if preview {
            (
                0,
                Data::Sample {
                    count: if view == View::Keys {
                        options.keys.limit
                    } else {
                        1
                    },
                },
            )
        } else {
            match view {
                View::Layer => {
                    let (stamp, _) = self.overlay_source()?;
                    (stamp.id, Data::Layer(stamp))
                }
                View::Speed => {
                    let session = self
                        .sessions()
                        .filter(|s| !s.flash.busy())
                        .max_by_key(|s| s.overlay.input.last_typing())?;
                    (
                        session.id,
                        Data::Speed(session.overlay.input.speed(now, options.speed)?),
                    )
                }
                View::Keys => {
                    let session = self
                        .sessions()
                        .filter(|s| !s.flash.busy())
                        .max_by_key(|s| s.overlay.input.last_key())?;
                    (
                        session.id,
                        Data::Keys(ui::Keystrokes::new(
                            options.keys,
                            session.overlay.input.keys(now, options.keys)?,
                        )),
                    )
                }
            }
        };
        Some(Picture {
            source,
            data,
            appearance: d.appearance_on(view, d.output(view)),
            layouts: d.screen_layouts(view),
            theme: self.manager.appearance,
            locale: crate::i18n::LANGUAGE.locale(),
            preview,
        })
    }

    fn content(&self, view: View, data: &Data) -> Content {
        match data {
            Data::Layer(stamp) => {
                let kb = self
                    .sessions()
                    .find(|s| s.id == stamp.id)
                    .and_then(State::ready)
                    .expect("layer source is ready");
                let mut board = Content::layer(kb, stamp.layer);
                board.held(stamp.held);
                board
            }
            Data::Keys(strokes) => Content::Keys(strokes.clone()),
            Data::Speed(graph) => Content::Speed(graph.clone()),
            Data::Sample { .. } => ui::sample(self, view),
        }
    }

    pub(super) fn sync_surfaces(&mut self, now: Instant, restoring: bool) {
        let d = &self.manager.desktop;
        if d.surfaces.is_empty()
            || (!d.options.enabled
                && d.preview_until.is_none()
                && d.slots
                    .iter()
                    .all(|s| s.picture.is_none() && s.delay.0.is_none()))
        {
            return;
        }
        let mut slots = std::mem::take(&mut self.manager.desktop.slots);
        let d = &self.manager.desktop;
        let targets = View::ALL.map(|v| d.destination(v));
        let mut active = [false; 3];
        let mut reveal = [[false; 3]; 3];
        for v in View::ALL {
            let i = v.index();
            let slot = &mut slots[i];
            let dest = targets.iter().position(|t| *t == targets[i]).unwrap();
            let next = self.picture(v, now);
            if slot.picture.is_none() {
                let source = next
                    .as_ref()
                    .filter(|p| !p.preview && !restoring)
                    .map(|p| p.source);
                if slot
                    .delay
                    .waiting(source, d.options.appearance(v).show_delay_ms, now)
                    .is_some()
                {
                    continue;
                }
                slot.delay = ShowDelay::default();
            }
            if next.is_none()
                && let Some(old) = &slot.picture
            {
                let a = d.options.appearance(v);
                let keep = !old.preview
                    && d.options.enabled
                    && d.options.active(v)
                    && self
                        .sessions()
                        .any(|s| s.id == old.source && !s.flash.busy());
                if keep && a.fade_out_ms > 0 && !slot.finished && slot.surface == dest {
                    if slot.fading.is_none() {
                        let ms = a.fade_out_ms;
                        d.surfaces[dest].host.update_if(move |win, tx| {
                            win.panes[i].animate(Some(now), 0., ms, tx);
                            false
                        });
                        slot.fading = Some(now);
                    }
                    active[dest] = true;
                    continue;
                }
            }
            if slot.picture.is_some() && (slot.surface != dest || next.is_none()) {
                d.surfaces[slot.surface].host.update(move |win, tx| {
                    let pane = &mut win.panes[i];
                    pane.frame = None;
                    pane.reset_fade();
                    tx.settle();
                });
                *slot = Slot::default();
            }
            let Some(picture) = next else { continue };
            active[dest] = true;
            let host = &d.surfaces[dest].host;
            let opening = slot.picture.is_none();
            let resuming = slot.fading.take().is_some();
            slot.finished = false;
            let ms = picture.appearance.fade_in_ms;
            if opening
                || resuming
                || slot
                    .picture
                    .as_ref()
                    .is_some_and(|p| p.appearance.fade_in_ms != ms)
            {
                host.update_if(move |win, tx| {
                    let pane = &mut win.panes[i];
                    if opening {
                        pane.prepare_reveal(ms, tx);
                    } else if resuming || pane.fade.is_some() {
                        pane.animate(Some(now), 1., ms, tx);
                    }
                    false
                });
                reveal[dest][i] = opening && ms > 0;
            }
            if slot.picture.as_ref() == Some(&picture) {
                continue;
            }
            let same_layer = match (slot.picture.as_ref(), &picture.data) {
                (
                    Some(Picture {
                        data: Data::Layer(old),
                        locale,
                        ..
                    }),
                    Data::Layer(new),
                ) if *locale == picture.locale => {
                    Stamp {
                        held: new.held,
                        ..*old
                    } == *new
                }
                _ => false,
            };
            let a = picture.appearance;
            let layouts = picture.layouts.clone();
            let theme = picture.theme;
            if same_layer && let Data::Layer(stamp) = &picture.data {
                let held = stamp.held;
                host.update(move |win, _| {
                    if let Some(frame) = &mut win.panes[i].frame {
                        frame.content.held(held);
                        frame.appearance = a;
                        frame.layouts = layouts;
                        frame.theme = theme;
                    }
                });
            } else {
                let frame = Frame {
                    content: self.content(v, &picture.data),
                    appearance: a,
                    layouts,
                    theme,
                };
                host.update(move |win, tx| {
                    if i == View::Layer.index() {
                        tx.settle();
                    }
                    win.panes[i].frame = Some(frame);
                });
            }
            slot.picture = Some(picture);
            slot.surface = dest;
        }
        let d = &mut self.manager.desktop;
        d.slots = slots;
        let locate = d.cursor_output.is_none()
            && d.displays.len() > 1
            && d.follows_custom_layout()
            && rune::desktop_pointer_supported();
        for (index, surface) in d.surfaces.iter_mut().enumerate() {
            if active[index] {
                let reopen = !surface.visible || surface.destination.is_none();
                let moved = surface.destination.as_ref() != Some(&targets[index]);
                if moved {
                    let target = &targets[index];
                    surface.host.set_follow_pointer(target.follow);
                    surface.host.set_display(target.display.clone());
                    surface.destination = Some(target.clone());
                }
                if reopen {
                    surface.host.show();
                }
                if locate
                    && targets[index].follow
                    && (moved || !surface.visible || d.pointer.is_none())
                {
                    surface.locate_after_show(index, d.screen_generation);
                }
                let ready = reveal[index];
                if ready.contains(&true) {
                    surface.host.after_committed(move |win, _, tx| {
                        tx.live_only();
                        for (pane, begin) in win.panes.iter_mut().zip(ready) {
                            if begin {
                                pane.begin_reveal(Instant::now(), tx);
                            }
                        }
                    });
                }
            } else if surface.visible {
                surface.host.hide();
            }
            surface.visible = active[index];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(s: &mut State, code: u16) {
        let kb = s.ready().unwrap();
        let pos = kb.keys[..kb.positions()]
            .iter()
            .position(|&key| key == code)
            .unwrap();
        s.simulate_key(pos);
        s.simulate_key(pos);
    }

    #[test]
    fn overlay_key_restores_visible_views_without_waiting_for_automatic_delays() {
        let mut s = State::new();
        s.connect_virtual(&keyboards::DYGMA_DEFY);
        let mut app = App::new(crate::app_spec());
        let host = app.overlay(
            rune::OverlaySpec::new("overlay-test", (900., 360.), ui::view),
            Window::new(app.handle()),
        );
        s.manager.desktop.surfaces.push(Surface::new(host));
        s.change_overlay(|o| {
            o.mode = Mode::Always;
            o.layer.show_delay_ms = 2000;
            o.keys.mode = KeyMode::All;
            o.keys.appearance.show_delay_ms = 300;
        });
        let layer = View::Layer.index();
        let keys = View::Keys.index();
        assert!(s.manager.desktop.slots[layer].delay.0.is_some());
        let tap = config_protocol::Event::Overlay {
            toggle: true,
            held: false,
        };
        for enabled in [false, true, false, true] {
            s.route(s.id, |s| s.device_event(tap));
            let d = &s.manager.desktop;
            assert_eq!(d.options.enabled, enabled);
            assert_eq!(d.surfaces[0].visible, enabled);
            assert_eq!(d.slots[layer].source().is_some(), enabled);
            assert!(d.slots[layer].delay.0.is_none());
            assert!(d.slots[keys].source().is_none());
            assert_eq!(d.options.layer.show_delay_ms, 2000);
        }
        press(&mut s, 4);
        s.sync_overlay();
        assert!(s.manager.desktop.slots[keys].delay.0.is_some());
    }

    #[test]
    fn saved_focus_preferences_no_longer_hide_any_view() {
        let mut s = State::new();
        s.connect_virtual(&keyboards::ZSA_VOYAGER_CLASSIC);
        let options = Options::from_saved(
            r#"{
                "enabled": true, "mode": "Always",
                "layer": {"show_focused": false, "opacity": 65},
                "speed": {"mode": "Always", "appearance": {"show_focused": false}},
                "keys": {"mode": "All", "appearance": {"show_focused": false}}
            }"#,
        )
        .unwrap();
        assert_eq!(options.layer.opacity, 65);
        assert!(
            !serde_json::to_string(&options)
                .unwrap()
                .contains("show_focused")
        );
        s.manager.desktop.options = options;
        press(&mut s, 4);
        let now = Instant::now();
        for view in View::ALL {
            assert!(!s.picture(view, now).unwrap().preview);
        }
        s.toggle_overlay();
        for view in View::ALL {
            assert!(s.picture(view, now).is_none());
        }
    }

    #[test]
    fn background_typing_selects_the_right_source_and_the_last_timer_expires() {
        let mut s = State::new();
        s.connect_virtual(&keyboards::ZSA_VOYAGER_CLASSIC);
        let first = s.id;
        s.add_virtual(&keyboards::ZSA_MOONLANDER);
        let second = s.id;
        s.change_overlay(|o| {
            o.mode = Mode::Always;
            o.speed.mode = SpeedMode::Typing;
            o.speed.threshold = 2;
            o.keys.mode = KeyMode::All;
        });
        s.route(first, |board| press(board, 4));
        s.route(second, |board| press(board, 5));
        let now = Instant::now();
        assert!(s.picture(View::Speed, now).is_none());
        assert_eq!(s.picture(View::Keys, now).unwrap().source, second);
        s.route(first, |board| press(board, 6));
        let now = Instant::now();
        assert_eq!(s.picture(View::Keys, now).unwrap().source, first);
        assert_eq!(s.picture(View::Speed, now).unwrap().source, first);
        assert_eq!(
            s.sample_keyboard().unwrap().layout,
            Some(&keyboards::ZSA_VOYAGER_CLASSIC)
        );
        let d = &s.manager.desktop;
        assert!(d.next_wake(&s, now).unwrap() <= Duration::from_millis(250));
        let later = now + Duration::from_secs(2);
        assert!(s.picture(View::Keys, later).is_none());
        assert!(s.picture(View::Speed, later).is_some());
        let idle = later + Duration::from_secs(2);
        assert!(s.picture(View::Speed, idle).is_none());
        assert_eq!(d.next_wake(&s, idle), None);
        assert!(s.picture(View::Layer, idle).is_some());
    }

    #[test]
    fn preview_uses_samples_and_does_not_save_or_replay_keystrokes() {
        let mut s = State::new();
        s.connect_demo();
        s.change_overlay(|o| {
            o.mode = Mode::Always;
            o.keys.mode = KeyMode::All;
            o.keys.appearance.fade_out_ms = 1000;
        });
        press(&mut s, 4);
        let now = Instant::now();
        assert!(matches!(
            s.picture(View::Keys, now).unwrap().data,
            Data::Keys(_)
        ));
        s.ui.panel = Some(crate::app::AppPanel::Overlay);
        s.manager.desktop.selected = View::Speed;
        let mut tx = rune::Tx::default();
        s.preview_overlay(&mut tx);
        for view in [View::Speed, View::Keys] {
            assert!(matches!(
                s.picture(view, now).unwrap().data,
                Data::Sample { .. }
            ));
        }
        assert_eq!(s.manager.desktop.options.speed.mode, SpeedMode::Off);
        s.poll_overlay(3.1, &mut tx);
        assert!(s.picture(View::Speed, now).is_none());
        s.change_overlay(|o| o.keys.mode = KeyMode::Shortcuts);
        assert!(s.picture(View::Keys, now).is_none());
        assert!(s.overlay.input.last_key().is_none());
    }
}
