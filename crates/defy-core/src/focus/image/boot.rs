//! Explicit comparison of stock plugin startup on a sealed image.
use super::*;

pub struct Boot {
    pub focus: Focus,
    pub buffer: [u8; SIZE],
}

fn reset_interval(data: &[u8; SIZE]) -> bool {
    word(data, KEYSCAN) == 0x00ff
}

const TIMINGS: [(&str, usize, u16); 4] = [
    ("mouse.speedDelay", MOUSE + 1, 65534),
    ("mouse.accelDelay", MOUSE + 4, 65534),
    ("mouse.wheelDelay", MOUSE + 7, 65534),
    ("qukeys.holdTimeout", QUKEYS, 60000),
];

#[derive(Default)]
pub(in crate::focus) struct Repairs {
    high: [u8; 4],
    reset_delay: bool,
}

impl Repairs {
    pub(in crate::focus) fn edited(&mut self, name: &str) {
        if self.high != [0; 4]
            && let Some(i) = TIMINGS.iter().position(|entry| entry.0 == name)
        {
            self.high[i] = 0;
        }
    }

    pub(super) fn apply(&self, data: &mut [u8]) {
        if self.reset_delay {
            data[ROLES + 4..ROLES + 6].fill(0);
        }
        for (high, (_, at, _)) in self.high.into_iter().zip(TIMINGS) {
            if high != 0 {
                data[at + 1] = high;
            }
        }
    }
}

impl journal::Runtime {
    /// Run plugin defaults only after the selected journal image passes strict decoding.
    pub fn open_with_plugin_defaults<'a>(
        &'a mut self,
        journal: &'a mut journal::Journal,
    ) -> Result<(&'a mut Focus, journal::Controller<'a>), Error> {
        let (focus, controller) = self.open_with_side_defaults(journal)?;
        let selected = controller.journal().selected();
        let settings = &mut focus.settings;
        for (at, name) in [(FADE, "led.fade"), (RF_POWER, "wireless.rf.power")] {
            if selected[at] == 255 {
                settings.reset_scalar(name);
                focus.image_commit = true;
            }
        }
        if word(selected, ROLES + 8) == 0xffff {
            for name in [
                "superkeys.waitfor",
                "superkeys.holdstart",
                "superkeys.repeat",
                "superkeys.overlap",
                "superkeys.timeout",
            ] {
                settings.reset_scalar(name);
            }
            settings.repairs.reset_delay = true;
            focus.image_commit = true;
        }
        for (at, name) in [
            (MOUSE, "mouse.speed"),
            (MOUSE, "mouse.speedLimit"),
            (MOUSE + 3, "mouse.accelSpeed"),
            (MOUSE + 6, "mouse.wheelSpeed"),
            (QUKEYS + 3, "qukeys.minimumHoldTime"),
            (QUKEYS + 4, "qukeys.minimumPriorInterval"),
        ] {
            if selected[at] == 255 {
                settings.reset_scalar(name);
            }
        }
        for (i, (name, at, limit)) in TIMINGS.into_iter().enumerate() {
            if word(selected, at) > limit {
                settings.reset_scalar(name);
                settings.repairs.high[i] = selected[at + 1];
            }
        }
        Ok((focus, controller))
    }

    /// Apply side defaults to a strictly decoded session while recovery keeps the selected image.
    pub fn open_with_side_defaults<'a>(
        &'a mut self,
        journal: &'a mut journal::Journal,
    ) -> Result<(&'a mut Focus, journal::Controller<'a>), Error> {
        let (focus, controller) = self.open(journal)?;
        let selected = controller.journal().selected();
        if selected[BATTERY] == 0xff {
            let name = "wireless.battery.savingMode";
            assert!(focus.settings.command(name, &[0], &mut focus.reply));
            focus.image_commit = true;
        }
        if reset_interval(selected) {
            focus.keyscan = 15;
            focus.image_commit = true;
        }
        Ok((focus, controller))
    }
}

pub fn replay(image: &[u8; SIZE]) -> Result<Boot, Error> {
    header(image, false)?;
    let mut data = *image;
    let mut defaults = [0xff; SIZE];
    encode(&mut Focus::default(), &mut defaults)?;

    for at in [FADE, BATTERY, RF_POWER] {
        if data[at] == 0xff {
            data[at] = defaults[at];
        }
    }
    if data[IDLE + 8..IDLE + 12] == [0xff; 4] {
        data[IDLE] = defaults[IDLE];
        data[IDLE + 4..MOUSE].copy_from_slice(&defaults[IDLE + 4..MOUSE]);
    }
    if reset_interval(&data) {
        data[KEYSCAN] = defaults[KEYSCAN];
    }
    if data[BRIGHTNESS + 4] != 0 {
        data[BRIGHTNESS..KEYMAP].copy_from_slice(&defaults[BRIGHTNESS..KEYMAP]);
    }
    if word(&data, ROLES + 8) == 0xffff {
        data[ROLES + 4..ROLES + 6].fill(0);
        data[ROLES + 6..MACROS].copy_from_slice(&defaults[ROLES + 6..MACROS]);
    }

    if data[MOUSE] == 255 {
        data[MOUSE + 9] = defaults[MOUSE + 9];
    }
    for at in [MOUSE, MOUSE + 3, MOUSE + 6, QUKEYS + 3, QUKEYS + 4] {
        if data[at] == 255 {
            data[at] = defaults[at];
        }
    }
    if data[QUKEYS + 2] > 100 {
        data[QUKEYS + 2] = defaults[QUKEYS + 2];
    }
    for (_, at, limit) in TIMINGS {
        if word(&data, at) > limit {
            data[at..at + 2].copy_from_slice(&defaults[at..at + 2]);
        }
    }
    appended(&mut data, &defaults);
    let mut focus = restore(&data)?;
    // Flash::update takes a byte even when the plugin passes a word.
    focus.settings.repairs.reset_delay = word(image, ROLES + 8) == 0xffff;
    for (i, (_, at, _)) in TIMINGS.into_iter().enumerate() {
        if data[at + 1] != image[at + 1] {
            focus.settings.repairs.high[i] = image[at + 1];
        }
        data[at + 1] = image[at + 1];
    }
    Ok(Boot {
        focus,
        buffer: data,
    })
}

fn appended(data: &mut [u8; SIZE], defaults: &[u8; SIZE]) {
    if data[COMBOS + 3] != COMBO_VERSION {
        data[COMBOS + 2..AUTO_SHIFT].copy_from_slice(&defaults[COMBOS + 2..AUTO_SHIFT]);
    }
    for (at, valid) in [
        (COMBOS, 5..=500),
        (COMBOS + 4, 0..=1000),
        (AUTO_SHIFT, 50..=2000),
        (CAPS_WORD, 0..=30000),
    ] {
        if !valid.contains(&word(data, at)) {
            data[at..at + 2].copy_from_slice(&defaults[at..at + 2]);
        }
    }
    for (at, max) in [
        (COMBOS + 2, 32),
        (AUTO_SHIFT + 2, 1),
        (CAPS_WORD + 2, 1),
        (CAPS_WORD + 3, 7),
    ] {
        if data[at] > max {
            data[at] = defaults[at];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn initial() -> [u8; SIZE] {
        let mut data = [0xff; SIZE];
        encode(&mut Focus::default(), &mut data).unwrap();
        data
    }

    #[test]
    fn delayed_mouse_values_change_on_the_second_boot_but_qukeys_repair_again() {
        let mut data = initial();
        data[MOUSE..BATTERY].fill(255);
        data[QUKEYS..ROLES].fill(255);
        let first = replay(&data).unwrap();
        let second = replay(&first.buffer).unwrap();
        for (name, at, default) in [
            ("mouse.speedDelay", MOUSE + 1, 1),
            ("mouse.accelDelay", MOUSE + 4, 64),
            ("mouse.wheelDelay", MOUSE + 7, 50),
        ] {
            assert_eq!(first.focus.settings.value(name), default);
            assert_eq!(word(&first.buffer, at), 0xff00 | default);
            assert_eq!(second.focus.settings.value(name), 0xff00 | default);
        }
        assert_eq!(word(&first.buffer, QUKEYS), 0xfffa);
        for boot in [&first, &second] {
            assert_eq!(boot.focus.settings.value("qukeys.holdTimeout"), 250);
            assert_eq!(boot.buffer[QUKEYS + 2..ROLES], [80, 50, 75]);
        }
        assert!(second.buffer == first.buffer);
    }

    #[test]
    fn side_defaults_only_queue_a_save_when_a_sentinel_matches() {
        use journal::{Journal, Progress, Runtime};
        use writer::Input;
        for saving in [0, 254, 255] {
            for interval in [0, 15, 254, 255] {
                for brightness in [0, 1, 255] {
                    let mut data = initial();
                    data[BATTERY] = saving;
                    data[KEYSCAN] = interval;
                    data[BRIGHTNESS] = brightness;
                    let expected = replay(&data).unwrap();
                    let mut journal = Journal::new(data).unwrap();
                    let mut runtime = Runtime::default();
                    let (focus, mut controller) =
                        runtime.open_with_side_defaults(&mut journal).unwrap();
                    assert_eq!(focus.saving_mode(), expected.focus.saving_mode());
                    assert_eq!(focus.keyscan, expected.focus.keyscan);
                    assert_eq!(focus.take_keyscan_interval(), None);
                    let changed = expected.buffer != data;
                    let mut input = Input::Live(focus);
                    for elapsed in [0, 1000, 1001] {
                        let progress =
                            controller.poll(&mut input, (u32::MAX - 500).wrapping_add(elapsed));
                        assert_eq!(
                            progress,
                            if !changed {
                                Progress::Idle
                            } else if elapsed <= 1000 {
                                Progress::Wait(1001 - elapsed)
                            } else {
                                Progress::More
                            }
                        );
                    }
                    assert!(controller.journal().selected() == &data);
                }
            }
        }
    }

    #[test]
    fn adjacent_fields_control_speed_limit_and_scan_interval() {
        for (speed, limit, expected) in [(255, 10, 127), (1, 255, 255)] {
            for (brightness, interval) in [(0, 15), (1, 255), (255, 255)] {
                let mut data = initial();
                data[MOUSE] = speed;
                data[MOUSE + 9] = limit;
                data[KEYSCAN] = 255;
                data[BRIGHTNESS] = brightness;
                data[BRIGHTNESS + 4] = 1;
                let boot = replay(&data).unwrap();
                assert_eq!(boot.buffer[KEYSCAN], interval);
                assert_eq!(boot.buffer[MOUSE + 9], expected);
                assert_eq!(boot.buffer[BRIGHTNESS..KEYMAP], [255, 255, 125, 125, 0]);
            }
        }
    }

    #[test]
    fn startup_repairs_preserve_opaque_bytes_and_reset_only_triggered_groups() {
        let defaults = initial();
        let mut data = defaults;
        data[FADE..MOUSE].fill(255);
        data[IDLE + 1..IDLE + 4].fill(42);
        data[ROLES..ROLES + 4].fill(33);
        data[ROLES + 4..MACROS].fill(255);
        data[RF_POWER] = 255;
        data[BATTERY] = 255;
        data[COMBOS..CAPS_WORD + 4].fill(255);
        data[COMBOS] = 42;
        data[COMBOS + 1] = 0;
        data[AUTO_SHIFT + 3] = 77;
        assert!(restore(&data).is_err());
        let boot = replay(&data).unwrap();
        let mut expected = defaults;
        expected[IDLE + 1..IDLE + 4].fill(42);
        expected[ROLES..ROLES + 4].fill(33);
        expected[ROLES + 4..ROLES + 6].fill(0);
        expected[COMBOS] = 42;
        expected[AUTO_SHIFT + 3] = 77;
        assert!(boot.buffer == expected);
        assert!(replay(&boot.buffer).unwrap().buffer == expected);
        assert_eq!(data[FADE], 255);
    }

    #[test]
    fn wrong_count_keeps_entries_but_wrong_layout_blanks_them() {
        let mut data = initial();
        data[COMBOS + 2] = 33;
        data[COMBOS + 6] = 15;
        data[COMBOS + 4] = 7;
        let current = replay(&data).unwrap();
        assert_eq!(current.buffer[COMBOS + 2], 0);
        assert_eq!(current.buffer[COMBOS + 6], 15);
        assert_eq!(current.buffer[COMBOS + 4], 7);
        data[COMBOS + 3] = 1;
        assert!(replay(&data).unwrap().buffer == initial());
    }

    #[test]
    fn sealed_header_required_and_valid_limits_survive() {
        assert!(replay(&[0xff; SIZE]).is_err());
        let mut data = initial();
        data[QUKEYS..QUKEYS + 2].copy_from_slice(&60000u16.to_le_bytes());
        data[QUKEYS + 2..ROLES].copy_from_slice(&[100, 254, 254]);
        data[RF_POWER] = 3;
        data[AUTO_SHIFT..AUTO_SHIFT + 2].copy_from_slice(&2000u16.to_le_bytes());
        data[CAPS_WORD..CAPS_WORD + 2].copy_from_slice(&30000u16.to_le_bytes());
        assert!(replay(&data).unwrap().buffer == data);
        data[QUKEYS..QUKEYS + 2].copy_from_slice(&60001u16.to_le_bytes());
        let boot = replay(&data).unwrap();
        assert_eq!(boot.focus.settings.value("qukeys.holdTimeout"), 250);
        assert_eq!(word(&boot.buffer, QUKEYS), 0xeafa);
    }
}

#[cfg(test)]
mod interruption {
    use super::*;

    #[test]
    fn erased_header_can_be_resealed_over_partial_data() {
        let mut source = Focus {
            only_custom: true,
            default_layer: 3,
            ..Focus::default()
        };
        source.settings.macros[2047] = 7;
        let mut complete = [0xff; SIZE];
        encode(&mut source, &mut complete).unwrap();
        for header_first in [false, true] {
            let mut pages = [0xff; SIZE];
            if header_first {
                pages[..4].copy_from_slice(&complete[..4]);
            }
            let mut accepted = 0;
            let mut missing_macro = 0;
            let mut rejected = [
                (1644, Error::Field("idleleds.time_limit")),
                (1648, Error::Field("idleleds.wireless")),
            ]
            .into_iter();
            for end in (4..=SIZE).step_by(4) {
                if !header_first {
                    assert!(restore(&pages).is_err());
                }
                let mut attempted = pages;
                seal(&mut attempted).unwrap();
                match replay(&attempted) {
                    Err(error) => assert_eq!((end, error), rejected.next().unwrap()),
                    Ok(boot) => {
                        assert_eq!(boot.focus.only_custom, header_first);
                        assert_eq!(boot.focus.default_layer, if header_first { 3 } else { 0 });
                        accepted += 1;
                        if boot.focus.settings.macros[2047] == 255 {
                            missing_macro += 1;
                        }
                    }
                }
                if end < SIZE {
                    pages[end..end + 4].copy_from_slice(&complete[end..end + 4]);
                }
            }
            assert_eq!(rejected.next(), None);
            assert_eq!((accepted, missing_macro), (2046, 1628));
        }
    }
}

#[cfg(test)]
mod timings;
