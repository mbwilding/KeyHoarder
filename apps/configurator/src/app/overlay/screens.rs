use super::*;

#[derive(Default, Clone, PartialEq, Eq)]
pub(crate) struct ScreenLayouts(Vec<((u32, u32), Appearance)>);

impl ScreenLayouts {
    pub(crate) fn for_window(&self, screen: (f32, f32)) -> Option<&Appearance> {
        let mut matches = self.0.iter().filter(|((w, h), _)| {
            (*w as f32 - screen.0).abs() <= 1. && (*h as f32 - screen.1).abs() <= 1.
        });
        let (_, a) = matches.next()?;
        matches.next().is_none().then_some(a)
    }
}

fn monitor_key(display: &rune::Display) -> u64 {
    display
        .name
        .as_deref()
        .unwrap_or("")
        .bytes()
        .fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
        })
}

impl Desktop {
    pub(super) fn replace_displays(&mut self, displays: Vec<rune::Display>) {
        if self.layout_screen.is_none() {
            self.layout_screen = self.primary().map(|i| self.monitor_ids[i]);
        }
        let mut keys: Vec<_> = displays
            .iter()
            .map(|d| {
                let id = d.id.as_ref()?;
                let old = self
                    .displays
                    .iter()
                    .position(|prev| prev.id.as_ref() == Some(id) && prev.name == d.name)?;
                Some(self.monitor_ids[old])
            })
            .collect();
        for (i, d) in displays.iter().enumerate() {
            if keys[i].is_none() {
                let mut key = monitor_key(d);
                while keys.contains(&Some(key)) {
                    key = key.wrapping_add(1);
                }
                keys[i] = Some(key);
            }
        }
        self.monitor_ids = keys.into_iter().flatten().collect();
        self.displays = displays;
        for surface in &mut self.surfaces {
            surface.invalidate_display();
        }
        self.stop_tracking();
    }

    pub(crate) fn monitor_choice(&self, index: usize) -> DisplayChoice {
        DisplayChoice::Monitor(self.monitor_ids[index])
    }

    fn primary(&self) -> Option<usize> {
        self.displays.iter().position(|d| d.primary).or_else(|| {
            self.displays
                .iter()
                .enumerate()
                .max_by_key(|(_, d)| u64::from(d.size.0) * u64::from(d.size.1))
                .map(|(i, _)| i)
        })
    }

    fn resolve(&self, view: View, cursor: Option<u64>) -> Option<usize> {
        let key = match self.options.appearance(view).display {
            DisplayChoice::Cursor => cursor,
            DisplayChoice::Primary => None,
            DisplayChoice::Monitor(key) => Some(key),
        };
        key.and_then(|key| self.monitor_ids.iter().position(|&id| id == key))
            .or_else(|| self.primary())
    }

    pub(super) fn output(&self, view: View) -> Option<usize> {
        if self.preview_until.is_some() {
            self.editing(self.selected)
                .and_then(|i| self.resolve(view, Some(self.monitor_ids[i])))
        } else {
            self.resolve(view, self.cursor_output)
        }
    }

    pub(crate) fn editing(&self, view: View) -> Option<usize> {
        self.resolve(view, self.layout_screen)
    }

    pub(crate) fn same_display(&self, view: View, selected: View) -> bool {
        self.options.appearance(view).display == DisplayChoice::Cursor
            || self.editing(view) == self.editing(selected)
    }

    pub(crate) fn screen(&self, view: View) -> (f32, f32) {
        let Some(i) = self.editing(view) else {
            return (1920., 1080.);
        };
        self.logical_size(i)
    }

    fn logical_size(&self, i: usize) -> (f32, f32) {
        let d = &self.displays[i];
        let scale = (d.scale as f32).max(0.1);
        if d.size.0 == 0 || d.size.1 == 0 {
            return (1920., 1080.);
        }
        (d.size.0 as f32 / scale, d.size.1 as f32 / scale)
    }

    pub(super) fn follows_custom_layout(&self) -> bool {
        View::ALL.into_iter().any(|v| {
            self.options.active(v)
                && self.options.appearance(v).display == DisplayChoice::Cursor
                && self.layouts.has(v)
        })
    }

    pub(super) fn follows_unknown_screen(&self, view: View) -> bool {
        self.options.appearance(view).display == DisplayChoice::Cursor
            && self.displays.len() != 1
            && self.preview_until.is_none()
            && self.cursor_output.is_none()
    }

    pub(super) fn screen_layouts(&self, view: View) -> ScreenLayouts {
        if !self.follows_unknown_screen(view) || !self.layouts.has(view) {
            return ScreenLayouts::default();
        }
        ScreenLayouts(
            (0..self.displays.len())
                .map(|i| {
                    let (w, h) = self.logical_size(i);
                    (
                        (w.round() as u32, h.round() as u32),
                        self.appearance_on(view, Some(i)),
                    )
                })
                .collect(),
        )
    }

    pub(super) fn appearance_on(&self, view: View, monitor: Option<usize>) -> Appearance {
        self.layouts.resolve(
            view,
            monitor.map(|i| self.monitor_ids[i]),
            *self.options.appearance(view),
        )
    }

    pub(crate) fn editing_appearance(&self, view: View) -> Appearance {
        self.appearance_on(view, self.editing(self.selected))
    }

    pub(crate) fn select_view(&mut self, view: View) {
        if self.options.appearance(self.selected).display != DisplayChoice::Cursor {
            self.layout_screen = self.editing(self.selected).map(|i| self.monitor_ids[i]);
        }
        self.selected = view;
    }

    pub(crate) fn move_view(&mut self, view: View, a: Appearance) {
        if let Some(i) = self.editing(view) {
            self.layouts
                .set(self.monitor_ids[i], view, a, *self.options.appearance(view));
        } else {
            let target = self.options.appearance_mut(view);
            target.x = a.x;
            target.y = a.y;
            target.width_percent = a.width_percent;
        }
    }

    fn stop_tracking(&mut self) {
        #[cfg(target_os = "linux")]
        let mango = self.cursor.take().is_some();
        #[cfg(not(target_os = "linux"))]
        let mango = false;
        if mango || self.pointer.is_some() || self.cursor_output.is_some() {
            self.screen_generation = self.screen_generation.wrapping_add(1);
        }
        self.pointer = None;
        self.cursor_output = None;
    }
}

impl State {
    pub(crate) fn overlay_displays(&mut self, displays: Vec<rune::Display>) {
        let desktop = &mut self.manager.desktop;
        if desktop.displays != displays {
            desktop.cancel_drag();
            desktop.preview_until = None;
            desktop.replace_displays(displays);
            self.sync_overlay();
        }
    }

    pub(crate) fn edit_screen(&mut self, choice: DisplayChoice) {
        let DisplayChoice::Monitor(key) = choice else {
            return;
        };
        let d = &mut self.manager.desktop;
        d.cancel_drag();
        d.layout_screen = Some(key);
        self.cancel_overlay_preview();
    }

    pub(crate) fn pin_overlay(&mut self, view: View, choice: DisplayChoice) {
        let d = &mut self.manager.desktop;
        d.cancel_drag();
        d.select_view(view);
        self.cancel_overlay_preview();
        self.change_overlay(|o| o.appearance_mut(view).display = choice);
    }

    pub(crate) fn position_overlay(&mut self, view: View, a: Appearance) {
        self.manager.desktop.move_view(view, a);
        self.save_overlay();
        self.sync_overlay();
    }

    pub(crate) fn reset_overlay(&mut self, view: View) {
        self.cancel_overlay_preview();
        let desktop = &mut self.manager.desktop;
        desktop.cancel_drag();
        desktop.background_edit[view.index()] = None;
        let changed = desktop.layouts.reset(view);
        let old = desktop.options;
        self.change_overlay(|o| o.reset(view));
        if changed && old == self.manager.desktop.options {
            self.save_overlay();
            self.sync_overlay();
        }
    }
}

fn pointer_bounds(displays: &[rune::Display]) -> Vec<[f64; 4]> {
    #[cfg(target_os = "macos")]
    return displays.iter().map(rune::Display::native_bounds).collect();
    #[cfg(not(target_os = "macos"))]
    {
        let Some(main) = displays
            .iter()
            .find(|d| d.primary)
            .or_else(|| displays.first())
        else {
            return vec![];
        };
        let scale = main.scale.max(0.1);
        displays
            .iter()
            .map(|d| {
                [
                    (f64::from(d.position.0) - f64::from(main.position.0)) / scale,
                    (f64::from(d.position.1) - f64::from(main.position.1)) / scale,
                    f64::from(d.size.0) / scale,
                    f64::from(d.size.1) / scale,
                ]
            })
            .collect()
    }
}

fn screen_at(bounds: &[[f64; 4]], x: f32, y: f32) -> Option<usize> {
    let (x, y) = (f64::from(x), f64::from(y));
    bounds
        .iter()
        .position(|&[l, t, w, h]| (l..l + w).contains(&x) && (t..t + h).contains(&y))
}

impl State {
    pub(super) fn track_overlay_screen(&mut self) {
        let d = &mut self.manager.desktop;
        if d.displays.len() < 2 || !d.follows_cursor() || d.preview_until.is_some() {
            d.stop_tracking();
            return;
        }
        let Some(handle) = &self.handle else { return };
        let generation = d.screen_generation;
        #[cfg(target_os = "linux")]
        if std::env::var_os("MANGO_INSTANCE_SIGNATURE").is_some() {
            if d.cursor.is_none() {
                d.cursor = mango::watch(handle.clone(), generation);
            }
            return;
        }
        if d.pointer.is_some() || !rune::desktop_pointer_supported() || !d.follows_custom_layout() {
            return;
        }
        let bounds = pointer_bounds(&d.displays);
        let app = handle.clone();
        let mut previous = None;
        d.pointer = Some(handle.observe_desktop_pointer(move |event| {
            let Some(index) = screen_at(&bounds, event.x, event.y) else {
                return;
            };
            if previous.replace(index) != Some(index) {
                app.update_if(move |s, _| {
                    if matches!(s.manager.desktop.pointer, Some(Ok(_))) {
                        s.cursor_screen(generation, Some(index));
                    }
                    false
                });
            }
        }));
    }

    pub(super) fn cursor_screen(&mut self, generation: u64, index: Option<usize>) {
        let d = &mut self.manager.desktop;
        if d.screen_generation != generation {
            return;
        }
        let key = index.and_then(|i| d.monitor_ids.get(i)).copied();
        if d.cursor_output != key {
            d.cursor_output = key;
            self.sync_overlay();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(id: u64, name: &str) -> rune::Display {
        rune::Display {
            id: Some(rune::DisplayId::from_raw(id)),
            name: Some(name.to_owned()),
            position: (0, 0),
            size: (1920, 1080),
            primary: id == 1,
            scale: 1.,
        }
    }

    #[test]
    fn saved_layouts_follow_outputs_across_restart_and_preserve_previous_settings() {
        let (options, layouts) = Options::read(
            r#"{"layer":{"width_percent":74,"opacity":62},"mode":"Always","enabled":true}"#,
        )
        .unwrap();
        let mut d = Desktop {
            options,
            layouts,
            ..Default::default()
        };
        d.replace_displays(vec![display(1, "Laptop"), display(2, "Desk")]);
        let base = d.options.layer;
        let other = Appearance {
            x: 0,
            y: 0,
            width_percent: 35,
            ..base
        };
        d.layout_screen = Some(d.monitor_ids[1]);
        assert_eq!(d.editing_appearance(View::Layer), base);
        d.move_view(View::Layer, other);
        d.options.layer.opacity = 77;
        let (options, layouts) = Options::read(&d.layouts.saved(d.options).unwrap()).unwrap();
        assert_eq!(options, d.options);
        assert_eq!(layouts, d.layouts);
        let mut d = Desktop {
            options,
            layouts,
            ..Default::default()
        };
        d.replace_displays(vec![display(7, "Desk"), display(1, "Laptop")]);
        assert_eq!(
            d.appearance_on(View::Layer, Some(0)),
            Appearance {
                opacity: 77,
                ..other
            }
        );
        assert_eq!(
            d.appearance_on(View::Layer, Some(1)),
            Appearance {
                opacity: 77,
                ..base
            }
        );
    }

    #[test]
    fn preview_uses_editor_monitor_without_changing_live_routing_or_other_pins() {
        let mut d = Desktop::default();
        d.replace_displays(vec![display(1, "A"), display(2, "B")]);
        d.cursor_output = Some(d.monitor_ids[0]);
        d.layout_screen = Some(d.monitor_ids[1]);
        d.options.keys.appearance.display = d.monitor_choice(0);
        assert_eq!(d.output(View::Speed), Some(0));
        assert_eq!(d.editing(View::Speed), Some(1));
        d.preview_until = Some(3.);
        assert_eq!(d.output(View::Speed), Some(1));
        assert_eq!(d.output(View::Keys), Some(0));
        d.preview_until = None;
        assert_eq!(d.output(View::Speed), Some(0));
        d.cursor_output = Some(d.monitor_ids[1]);
        assert_eq!(d.output(View::Speed), Some(1));
        assert_eq!(d.output(View::Keys), Some(0));
    }

    #[test]
    fn duplicate_display_names_keep_live_identity_when_reordered_or_unplugged() {
        let mut d = Desktop::default();
        let a = display(1, "External");
        let b = display(2, "External");
        d.replace_displays(vec![a.clone(), b.clone()]);
        let first = d.monitor_choice(0);
        let second = d.monitor_choice(1);
        assert_ne!(first, second);
        d.replace_displays(vec![b.clone()]);
        assert_eq!(d.monitor_choice(0), second);
        d.replace_displays(vec![b, a]);
        assert_eq!(d.monitor_choice(0), second);
        assert_eq!(d.monitor_choice(1), first);
    }

    #[test]
    fn unknown_output_uses_unique_logical_size_and_never_guesses_between_matches() {
        let mut d = Desktop::default();
        let mut portrait = display(2, "B");
        portrait.size = (2160, 3840);
        portrait.scale = 2.;
        d.replace_displays(vec![display(1, "A"), portrait]);
        d.move_view(
            View::Layer,
            Appearance {
                width_percent: 60,
                ..Default::default()
            },
        );
        let sizes = d.screen_layouts(View::Layer);
        assert_eq!(sizes.for_window((1080., 1920.)).unwrap().width_percent, 40);
        assert_eq!(sizes.for_window((1920., 1080.)).unwrap().width_percent, 60);
        d.replace_displays(vec![display(1, "A"), display(2, "B")]);
        assert!(
            d.screen_layouts(View::Layer)
                .for_window((1920., 1080.))
                .is_none()
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn pointer_crosses_negative_coordinates_at_the_primary_scale() {
        let mut main = display(1, "A");
        main.scale = 2.;
        let mut left = display(2, "B");
        left.position = (-1920, -100);
        let bounds = pointer_bounds(&[left, main]);
        assert_eq!(screen_at(&bounds, -959., -50.), Some(0));
        assert_eq!(screen_at(&bounds, -0.5, 0.), Some(0));
        assert_eq!(screen_at(&bounds, 0., 0.), Some(1));
        assert_eq!(screen_at(&bounds, 960., 10.), None);
    }
}
