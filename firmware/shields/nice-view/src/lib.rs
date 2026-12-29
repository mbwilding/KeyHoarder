#![no_std]
#![forbid(unsafe_code)]

mod canvas;

use canvas::Canvas;
pub use hardware_profiles::DisplayMode;
pub use keyboard_drivers::ls011b7dh03::Frame;
use keyboard_drivers::ls011b7dh03::Panel;
use keyboard_links::{Host, Status};

pub const INVERSION_MS: u64 = 33;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Starting,
    Unpaired,
    Slots([bool; 5]),
    Host(Status),
    Right {
        signal_percent: Option<u8>,
        level: Option<u8>,
        millivolts: u16,
        usb: bool,
    },
}

pub struct Screen {
    mode: DisplayMode,
    panel: Panel,
    image: Frame,
    previous: Option<View>,
}

impl Screen {
    pub fn new(mode: DisplayMode) -> Self {
        Self {
            mode,
            panel: Panel::default(),
            image: Frame::WHITE,
            previous: None,
        }
    }

    pub fn clear(&mut self) -> &[u8] {
        self.panel.clear()
    }

    pub fn transfer_failed(&mut self) {
        self.panel.invalidate();
    }

    pub fn update(&mut self, view: View) -> &[u8] {
        if let (Some(View::Right { usb: old, .. }), View::Right { usb, .. }) = (self.previous, view)
            && old != usb
        {
            self.panel.invalidate();
        }
        if self.previous != Some(view) {
            view.render_mode(&mut self.image, self.mode);
            self.previous = Some(view);
        }
        self.panel.update(&self.image)
    }
}

impl View {
    pub fn render(self, frame: &mut Frame) {
        self.render_mode(frame, DisplayMode::default());
    }

    pub fn render_mode(self, frame: &mut Frame, mode: DisplayMode) {
        *frame = Frame::WHITE;
        let mut c = Canvas(frame);
        match self {
            Self::Starting => {
                c.radio(55, 5);
                c.centre(90, b"STARTING", 1);
            }
            Self::Unpaired => {
                c.header(b"SETUP");
                c.radio(36, 0);
                c.centre(78, b"PAIR BOTH", 1);
                c.centre(92, b"HALVES IN", 1);
                c.centre(106, b"INSTALLER", 1);
            }
            Self::Slots(slots) => {
                c.header(b"BLUETOOTH");
                for (i, used) in slots.into_iter().enumerate() {
                    let y = 26 + i * 22;
                    c.badge(0, y, &[b'1' + i as u8], used);
                    c.text(24, y + 3, if used { b"SAVED" } else { b"FREE" }, 1, false);
                }
                c.rule(139);
                c.centre(147, b"SELECT SLOT", 1);
            }
            Self::Host(status) => {
                match status.host {
                    Host::Usb => c.header(b"USB"),
                    Host::Bluetooth { slot, rssi_dbm } => {
                        c.bluetooth(slot, rssi_dbm.filter(|_| status.online))
                    }
                }
                c.centre(
                    23,
                    if status.online {
                        b"CONNECTED"
                    } else {
                        b"WAITING"
                    },
                    1,
                );
                c.rule(36);
                c.centre(44, b"LAYER", 1);
                c.number(56, status.layer.saturating_add(1), 4, false);
                c.layer_name(&status.layer_name);
                c.rule(112);
                let halves = status.halves;
                c.battery(122, b'L', true, halves.left.level);
                c.battery(142, b'R', halves.right.connected, halves.right.level);
            }
            Self::Right {
                signal_percent,
                level,
                millivolts,
                usb,
            } => {
                c.header(b"RIGHT");
                c.radio(30, signal_percent.unwrap_or(0).div_ceil(20));
                if let Some(percent) = signal_percent {
                    c.number(65, percent, 1, true);
                } else {
                    c.centre(65, b"NO LINK", 1);
                }
                c.rule(82);
                if let Some(level) = level {
                    c.number(94, level, 2, true);
                    let digit = |n| b'0' + ((millivolts / n) % 10u16) as u8;
                    c.centre(
                        118,
                        &[digit(1000), b'.', digit(100), digit(10), b' ', b'V'],
                        1,
                    );
                } else {
                    c.centre(104, b"--", 2);
                }
                c.rule(136);
                c.centre(145, if usb { b"USB POWER" } else { b"BATTERY" }, 1);
            }
        }
        if mode == DisplayMode::Dark {
            frame.invert();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyboard_links::Telemetry;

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
    fn host_layer_name_and_batteries_render_in_separate_regions() {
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
        state.halves.right.connected = true;
        state.halves.right.level = Some(0);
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
            Canvas(&mut number).number(56, layer + 1, 4, false);
            assert!(!changed(&actual, &number, 56, 84));
        }
        let mut screen = Screen::new(DisplayMode::Dark);
        screen.update(View::Host(state));
        state.locks = 7;
        assert_eq!(screen.update(View::Host(state)).len(), 2);
        for name in ["NavNum", "Sym+Num", "ABCDEFGHIJKL", "Ångström", ""] {
            state.layer_name.fill(0);
            state.layer_name[..name.len()].copy_from_slice(name.as_bytes());
            assert!(screen.update(View::Host(state)).len() > 2);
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
    fn right_bars_and_label_use_the_same_percentage() {
        for percent in (0..=100).map(Some).chain([None]) {
            let mut image = Frame::WHITE;
            View::Right {
                signal_percent: percent,
                level: None,
                millivolts: 0,
                usb: false,
            }
            .render_mode(&mut image, DisplayMode::Light);
            for i in 0..5 {
                let filled = usize::from(percent.unwrap_or(0)) > 20 * i;
                assert_eq!(!image.white(159 - 52, 13 + 10 * i), filled);
            }
            let mut label = Frame::WHITE;
            match percent {
                Some(value) => Canvas(&mut label).number(65, value, 1, true),
                None => Canvas(&mut label).centre(65, b"NO LINK", 1),
            }
            assert!(!changed(&image, &label, 62, 78));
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
            let packet = screen.update(view);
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
            assert_eq!(screen.update(view).len(), 2);
        }
        screen.transfer_failed();
        assert_eq!(screen.update(right(true)).len(), 1498);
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
        assert!(!changed(&before, &image, 0, 82));
        assert!(changed(&before, &image, 94, 125));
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
