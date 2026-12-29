#![no_std]
#![forbid(unsafe_code)]

mod canvas;
mod layout;
mod media;
pub use layout::*;
pub use media::*;

use canvas::Canvas;
pub use hardware_profiles::DisplayMode;
pub use keyboard_drivers::ls011b7dh03::Frame;
use keyboard_drivers::ls011b7dh03::Panel;
use keyboard_links::Status;

pub const INVERSION_MS: u64 = 33;
pub const FRAME_MS: u64 = 2 * INVERSION_MS;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Starting,
    Unpaired,
    Slots([bool; 5]),
    Host(Status),
    Wireless {
        status: Status,
        active: bool,
        saved: bool,
        usb: bool,
    },
    Right {
        signal_percent: Option<u8>,
        level: Option<u8>,
        millivolts: u16,
        usb: bool,
    },
}

pub struct Screen {
    layout: Option<Layout>,
    mode: DisplayMode,
    panel: Panel,
    image: Frame,
    previous: Option<(View, (u8, u8))>,
}

impl Screen {
    pub fn new(mode: DisplayMode) -> Self {
        Self {
            layout: None,
            mode,
            panel: Panel::default(),
            image: Frame::WHITE,
            previous: None,
        }
    }

    pub fn configure(&mut self, layout: Layout) {
        if self.layout == Some(layout) {
            return;
        }
        self.layout = Some(layout);
        self.previous = None;
        self.panel.invalidate();
    }

    pub fn clear(&mut self) -> &[u8] {
        self.panel.clear()
    }

    pub fn transfer_failed(&mut self) {
        self.panel.invalidate();
    }

    pub fn update(&mut self, view: View, now_ms: u64) -> &[u8] {
        if let (Some((View::Right { usb: old, .. }, _)), View::Right { usb, .. }) =
            (self.previous, view)
            && old != usb
        {
            self.panel.invalidate();
        }
        let fallback;
        let layout = if let Some(layout) = self.layout.as_ref() {
            layout
        } else {
            fallback = view.factory(self.mode);
            &fallback
        };
        let phase = view.phase(layout, now_ms);
        if self.previous != Some((view, phase)) {
            view.draw(&mut self.image, layout, phase);
            self.previous = Some((view, phase));
        }
        self.panel.update(&self.image)
    }
}

impl View {
    pub fn render(self, frame: &mut Frame) {
        self.render_mode(frame, DisplayMode::default());
    }

    pub fn render_mode(self, frame: &mut Frame, mode: DisplayMode) {
        self.render_at(frame, mode, 0);
    }

    pub fn render_at(self, frame: &mut Frame, mode: DisplayMode, now_ms: u64) {
        self.render_layout(frame, &self.factory(mode), now_ms);
    }

    fn factory(self, mode: DisplayMode) -> Layout {
        Layout::factory(matches!(self, Self::Right { .. }), mode)
    }

    pub fn render_layout(self, frame: &mut Frame, layout: &Layout, now_ms: u64) {
        self.draw(frame, layout, self.phase(layout, now_ms));
    }

    pub fn page(self) -> Page {
        match self {
            Self::Starting => Page::Startup,
            Self::Unpaired => Page::Setup,
            Self::Slots(_) => Page::Bluetooth,
            _ => Page::Main,
        }
    }

    pub fn positioned(self, mut w: Widget) -> Widget {
        if w.centre_idle && w.kind == Kind::Connection {
            let has_signal = match self {
                Self::Right { signal_percent, .. } => signal_percent.is_some(),
                Self::Host(st) | Self::Wireless { status: st, .. } => {
                    st.online
                        && matches!(
                            st.host,
                            keyboard_links::Host::Bluetooth {
                                rssi_dbm: Some(_),
                                ..
                            }
                        )
                }
                _ => false,
            };
            if !has_signal {
                w.x = (WIDTH - w.size().0) / 2;
            }
        }
        w
    }

    fn phase(self, layout: &Layout, now_ms: u64) -> (u8, u8) {
        if !layout.enabled {
            return (0, 0);
        }
        let widgets = layout.page(self.page());
        let contains = |kind| widgets.iter().flatten().any(|w| w.kind == kind);
        let logo = if contains(Kind::Logo) {
            ((now_ms / FRAME_MS) % 24) as u8
        } else {
            0
        };
        (
            logo,
            if contains(Kind::Picture) {
                layout.media.frame(now_ms)
            } else {
                0
            },
        )
    }

    fn draw(self, frame: &mut Frame, layout: &Layout, phase: (u8, u8)) {
        *frame = Frame::WHITE;
        if !layout.enabled {
            return;
        }
        let mut c = Canvas(frame);
        let widgets = layout.page(self.page());
        for &widget in widgets.iter().flatten() {
            if !widget.kind.shape()
                && widget.kind != Kind::SlotMark
                && widget.valid(matches!(self, Self::Right { .. }))
            {
                c.widget(self.positioned(widget), self, phase, &layout.media);
            }
        }
        for &widget in widgets.iter().flatten() {
            let marked = widget.kind == Kind::SlotMark
                && matches!(self, Self::Slots(values) if values[usize::from(widget.slot-1)]);
            if (widget.kind.shape() || marked) && widget.valid(false) {
                c.shape(widget);
            }
        }
        if layout.mode == DisplayMode::Dark {
            frame.invert();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyboard_links::{Host, Telemetry};

    fn status() -> Status {
        Status {
            host: Host::Usb,
            online: true,
            layer: 0,
            layer_name: *b"Base\0\0\0\0\0\0\0\0",
            locks: 0,
            halves: Telemetry::default(),
        }
    }

    fn changed(before: &Frame, after: &Frame, start: usize, end: usize) -> bool {
        (start..end).any(|y| (0..68).any(|x| before.white(159 - y, x) != after.white(159 - y, x)))
    }

    #[test]
    fn dark_is_the_default_and_light_inverts_every_pixel() {
        for view in [
            View::Starting,
            View::Host(status()),
            View::Right {
                signal_percent: Some(100),
                level: Some(82),
                millivolts: 4020,
                usb: false,
            },
            View::Slots([true; 5]),
            View::Unpaired,
        ] {
            let mut dark = Frame::WHITE;
            let mut light = Frame::WHITE;
            view.render(&mut dark);
            view.render_mode(&mut light, DisplayMode::Light);
            assert!(!dark.white(0, 0));
            assert!(light.white(0, 0));
            light.invert();
            assert!(light == dark);
        }
    }

    #[test]
    fn host_layer_name_and_battery_render_in_separate_regions() {
        let mut state = status();
        let mut before = Frame::WHITE;
        View::Host(state).render(&mut before);
        let mut after = Frame::WHITE;
        state.host = Host::Bluetooth {
            slot: 4,
            rssi_dbm: None,
        };
        state.online = false;
        state.layer = 9;
        state.layer_name = *b"System\0\0\0\0\0\0";
        state.halves.left.level = Some(100);
        state.halves.left.millivolts = 4200;
        View::Host(state).render(&mut after);
        for (start, end) in [
            (0, 16),
            (23, 30),
            (56, 84),
            (93, 106),
            (122, 132),
            (142, 152),
        ] {
            assert!(changed(&before, &after, start, end), "{start}..{end}");
        }
        View::Host(status()).render(&mut after);
        assert!(before == after);
    }

    #[test]
    fn layer_numbers_match_the_configurator_and_locks_are_hidden() {
        let mut state = status();
        for layer in 0..10 {
            state.layer = layer;
            let mut actual = Frame::WHITE;
            View::Host(state).render_mode(&mut actual, DisplayMode::Light);
            let mut number = Frame::WHITE;
            let digits = [b'1', b'0' + (layer + 1) % 10];
            Canvas(&mut number).centre(56, &digits[usize::from(layer < 9)..], 4);
            assert!(!changed(&actual, &number, 56, 84));
        }
        let mut screen = Screen::new(DisplayMode::Dark);
        screen.update(View::Host(state), 0);
        state.locks = 7;
        assert_eq!(screen.update(View::Host(state), 0).len(), 2);
        for name in ["NavNum", "Sym+Num", "ABCDEFGHIJKL", "Ångström", ""] {
            state.layer_name.fill(0);
            state.layer_name[..name.len()].copy_from_slice(name.as_bytes());
            assert!(screen.update(View::Host(state), 0).len() > 2);
        }
    }

    #[test]
    fn bluetooth_meter_only_shows_connected_host_samples() {
        let mut state = status();
        let mut frame = Frame::WHITE;
        for (dbm, bars) in [(-86, 1), (-85, 2), (-75, 3), (-65, 4), (-55, 5)] {
            state.host = Host::Bluetooth {
                slot: 2,
                rssi_dbm: Some(dbm),
            };
            View::Host(state).render_mode(&mut frame, DisplayMode::Light);
            for i in 0..5 {
                assert_eq!(frame.white(159 - 11, 38 + i * 5), i < bars);
            }
        }
        state.online = false;
        View::Host(state).render(&mut frame);
        state.host = Host::Bluetooth {
            slot: 2,
            rssi_dbm: None,
        };
        let mut waiting = Frame::WHITE;
        View::Host(state).render(&mut waiting);
        assert!(frame == waiting);
        state.online = true;
        View::Host(state).render(&mut frame);
        assert!(!changed(&frame, &waiting, 0, 16));
    }

    #[test]
    fn right_header_reports_link_signal() {
        for percent in (0..=100).map(Some).chain([None]) {
            let mut image = Frame::WHITE;
            View::Right {
                signal_percent: percent,
                level: None,
                millivolts: 0,
                usb: false,
            }
            .render_mode(&mut image, DisplayMode::Light);
            if let Some(percent) = percent {
                for i in 0..5 {
                    assert_eq!(
                        image.white(159 - 11, 38 + i * 5),
                        usize::from(percent) > 20 * i
                    );
                }
            } else {
                let mut label = Frame::WHITE;
                let mut c = Canvas(&mut label);
                c.text(22, 4, b"LINK", 1, false);
                c.shape(Kind::Rectangle.widget(0, 0, 1));
                c.centre(23, b"NO LINK", 1);
                assert!(!changed(&image, &label, 0, 36));
            }
        }
    }

    #[test]
    fn right_redraws_on_each_power_change_then_returns_to_idle() {
        let mut screen = Screen::new(DisplayMode::Dark);
        let right = |usb| View::Right {
            signal_percent: Some(100),
            level: Some(78),
            millivolts: 3980,
            usb,
        };
        for usb in [true, false, true] {
            let view = right(usb);
            let mut expected = Frame::WHITE;
            view.render(&mut expected);
            let packet = screen.update(view, 0);
            assert_eq!(packet.len(), 1498);
            for (column, line) in packet[1..1497].as_chunks::<22>().0.iter().enumerate() {
                assert_eq!(line[0], (column + 1) as u8);
                for y in 0..160 {
                    assert_eq!(
                        line[1 + y / 8] & (1 << (y % 8)) != 0,
                        expected.white(y, column)
                    );
                }
            }
            assert_eq!(screen.update(view, 0).len(), 2);
        }
        screen.transfer_failed();
        assert_eq!(screen.update(right(true), 0).len(), 1498);
    }

    #[test]
    fn right_reports_only_local_state_and_link_changes() {
        let mut image = Frame::WHITE;
        let mut panel = Panel::default();
        let right = |signal_percent| View::Right {
            signal_percent,
            level: Some(100),
            millivolts: 4200,
            usb: true,
        };
        right(Some(100)).render(&mut image);
        panel.update(&image);
        right(None).render(&mut image);
        let data = panel.update(&image);
        assert!((25..1498).contains(&data.len()));
        assert_eq!(panel.update(&image).len(), 2);
        let before = image.clone();
        View::Right {
            signal_percent: None,
            level: None,
            millivolts: 0,
            usb: false,
        }
        .render(&mut image);
        assert!(!changed(&before, &image, 0, 112));
        assert!(changed(&before, &image, 122, 134));
        assert!(changed(&before, &image, 145, 152));
    }

    #[test]
    fn saved_slots_update_individually_and_setup_clears_them() {
        let mut image = Frame::WHITE;
        View::Slots([false; 5]).render(&mut image);
        let before = image.clone();
        View::Slots([false, false, true, false, false]).render(&mut image);
        assert!(!changed(&before, &image, 0, 70));
        assert!(changed(&before, &image, 70, 83));
        assert!(!changed(&before, &image, 83, 160));
        View::Unpaired.render(&mut image);
        let mut clean = Frame::WHITE;
        View::Unpaired.render(&mut clean);
        assert!(image == clean);
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    const RIGHT: View = View::Right {
        level: Some(68),
        millivolts: 3910,
        usb: false,
        signal_percent: Some(78),
    };

    #[test]
    fn animation_only_moves_the_logo_and_skips_static_frames() {
        let mut image = Frame::WHITE;
        RIGHT.render(&mut image);
        let mut screen = Screen::new(DisplayMode::Dark);
        assert_eq!(screen.update(RIGHT, 0).len(), 1498);
        assert_eq!(screen.update(RIGHT, FRAME_MS - 1).len(), 2);
        for i in 1..=24 {
            let mut frame = Frame::WHITE;
            RIGHT.render_at(&mut frame, DisplayMode::Dark, i * FRAME_MS);
            assert!((2..1498).contains(&screen.update(RIGHT, i * FRAME_MS).len()));
            assert_eq!(image == frame, i == 24);
            for x in 0..68 {
                for y in (0..47).chain(101..160) {
                    assert_eq!(image.white(159 - y, x), frame.white(159 - y, x));
                }
            }
        }
        let mut layout = Layout::factory(true, DisplayMode::Dark);
        layout.widgets[3] = None;
        screen.configure(layout);
        screen.update(RIGHT, 0);
        assert_eq!(screen.update(RIGHT, FRAME_MS * 5).len(), 2);
        layout.enabled = false;
        assert!(!layout.animated());
        RIGHT.render_layout(&mut image, &layout, 100);
        assert!(image == Frame::WHITE);
    }

    #[test]
    fn every_component_fits_at_the_edges_and_invalid_layouts_are_rejected() {
        use keyboard_links::{Host, Status, Telemetry};
        let host = View::Wireless {
            status: Status {
                host: Host::Bluetooth {
                    slot: 4,
                    rssi_dbm: Some(-128),
                },
                online: false,
                layer: 9,
                layer_name: *b"ABCDEFGHIJKL",
                locks: 7,
                halves: Telemetry::default(),
            },
            active: true,
            saved: true,
            usb: true,
        };
        for (right, view) in [(false, host), (true, RIGHT)] {
            let mut layout = Layout::factory(right, DisplayMode::Light);
            for kind in Kind::ALL {
                for scale in 0..=kind.max_scale() {
                    let mut w = kind.widget(0, 0, 1);
                    w.resize(scale);
                    w.inverted = !kind.shape();
                    w.place(999, 999);
                    layout.media = if kind == Kind::Picture {
                        Media::new(1, 1, &[10]).unwrap()
                    } else {
                        Media::EMPTY
                    };
                    layout.widgets[0] = Some(w);
                    let bytes = layout.encode();
                    let parsed = Layout::decode(&bytes, right);
                    if !kind.supported(right) {
                        assert!(parsed.is_none());
                        continue;
                    }
                    assert_eq!(parsed, Some(layout));
                    for i in 0..24 {
                        view.render_layout(&mut Frame::WHITE.clone(), &layout, i * FRAME_MS);
                    }
                }
            }
            let mut data = layout.encode();
            for i in [0, 3, 4] {
                let old = data[i];
                data[i] = 255;
                assert!(Layout::decode(&data, right).is_none());
                data[i] = old;
            }
            assert!(Layout::decode(&data[1..], right).is_none());
        }
    }
}
