//! IS31FL3731 picture mode. Each scan services at most one driver.

use crate::{
    Bus,
    wiring::{KEYS, LEDS, ROWS},
};
use keyboard_engine::lighting::{Animation, Lighting, rgb_pwm};

pub const LEFT: u8 = 0x74;
pub const RIGHT: u8 = 0x77;

const COMMAND: u8 = 0xfd;
const FUNCTION_PAGE: u8 = 0x0b;
const SHUTDOWN: u8 = 0x0a;

pub fn shut_down(bus: &mut impl Bus, address: u8) -> bool {
    bus.write(address, &[COMMAND, FUNCTION_PAGE]) && bus.write(address, &[SHUTDOWN, 0])
}

const MAX_PWM: u8 = 175;
const CHANNELS: usize = 144;
const BLOCK: usize = 16;
type Frame = [u8; CHANNELS];

pub(crate) const fn channels(key: usize) -> [usize; 3] {
    let [r, g, b] = crate::wiring::WIRING[key].1;
    [r as usize, g as usize, b as usize]
}

const HALF: usize = KEYS / 2;

const ENABLE: [u8; 19] = {
    let mut mask = [0; 19];
    let mut key = 0;
    while key < HALF {
        let mut i = 0;
        while i < 3 {
            let channel = channels(key)[i];
            assert!(channel < CHANNELS);
            mask[1 + channel / 8] |= 1 << (channel % 8);
            i += 1;
        }
        key += 1;
    }
    mask
};

fn render(
    animation: &mut Animation<KEYS>,
    state: &Lighting,
    rows: [u16; ROWS],
    now: u32,
    frames: &mut [Frame; 2],
) {
    state.render_keys(animation, now, &rows, &LEDS, |key, colour, level| {
        for (channel, value) in channels(key)
            .into_iter()
            .zip(rgb_pwm(colour, level, MAX_PWM))
        {
            frames[key / HALF][channel] = value;
        }
    });
}

#[derive(Default)]
enum Stage {
    #[default]
    Unknown,
    Off,
    Configure,
    Select,
    Enable,
    ClearBlink,
    Paint,
    Wake,
    Resume,
    Ready,
}

struct Driver {
    stage: Stage,
    retry: Option<u32>,
    sent: Frame,
    cursor: usize,
}

impl Default for Driver {
    fn default() -> Self {
        Self {
            stage: Stage::Unknown,
            retry: None,
            sent: [0; CHANNELS],
            cursor: 0,
        }
    }
}

impl Driver {
    fn step(&mut self, bus: &mut impl Bus, address: u8, now: u32, on: bool, frame: &Frame) -> bool {
        use Stage::*;
        if let Some(start) = self.retry {
            if now.wrapping_sub(start) < 100 {
                return false;
            }
            self.retry = None;
        }
        let ok = if !on || matches!(self.stage, Unknown) {
            if matches!(self.stage, Off) {
                return false;
            }
            self.stage = Off;
            shut_down(bus, address)
        } else {
            let mut write = |bytes: &[u8]| bus.write(address, bytes);
            match self.stage {
                Unknown => unreachable!(),
                Off => {
                    self.stage = Configure;
                    write(&[0, 0, 0])
                }
                Configure => {
                    self.stage = Select;
                    write(&[5, 0, 0]) && write(&[8, 0, 0])
                }
                Select => {
                    self.stage = Enable;
                    write(&[COMMAND, 0])
                }
                Enable => {
                    self.stage = ClearBlink;
                    write(&ENABLE)
                }
                ClearBlink => {
                    self.stage = Paint;
                    self.cursor = 0;
                    let mut blank = [0; 19];
                    blank[0] = 0x12;
                    write(&blank)
                }
                Paint | Ready => {
                    let initial = matches!(self.stage, Paint);
                    for _ in 0..CHANNELS / BLOCK {
                        let at = self.cursor;
                        self.cursor = (at + BLOCK) % CHANNELS;
                        let data = &frame[at..at + BLOCK];
                        if initial || self.sent[at..at + BLOCK] != *data {
                            let mut packet = [0; BLOCK + 1];
                            packet[0] = 0x24 + at as u8;
                            packet[1..].copy_from_slice(data);
                            self.sent[at..at + BLOCK].copy_from_slice(data);
                            if initial && self.cursor == 0 {
                                self.stage = Wake;
                            }
                            return self.result(now, write(&packet));
                        }
                    }
                    return false;
                }
                Wake => {
                    self.stage = Resume;
                    write(&[COMMAND, FUNCTION_PAGE]) && write(&[SHUTDOWN, 1])
                }
                Resume => {
                    self.stage = Ready;
                    write(&[COMMAND, 0])
                }
            }
        };
        self.result(now, ok)
    }

    fn result(&mut self, now: u32, ok: bool) -> bool {
        if !ok {
            self.stage = Stage::Unknown;
            self.retry = Some(now);
        }
        true
    }
}

pub struct Lights {
    drivers: [Driver; 2],
    animation: Animation<KEYS>,
    frames: [Frame; 2],
    next: usize,
}

impl Default for Lights {
    fn default() -> Self {
        Self {
            drivers: Default::default(),
            animation: Default::default(),
            frames: [[0; CHANNELS]; 2],
            next: 0,
        }
    }
}

impl Lights {
    pub fn update(
        &mut self,
        bus: &mut impl Bus,
        now: u32,
        right: bool,
        state: Option<&Lighting>,
        rows: [u16; ROWS],
    ) -> u8 {
        let active = state.filter(|s| s.active());
        if let Some(s) = active {
            render(&mut self.animation, s, rows, now, &mut self.frames);
        }
        if !right {
            self.drivers[1].stage = Stage::Unknown;
        }
        for _ in 0..2 {
            let i = self.next;
            self.next ^= 1;
            if (i == 0 || right)
                && self.drivers[i].step(
                    bus,
                    [LEFT, RIGHT][i],
                    now,
                    active.is_some(),
                    &self.frames[i],
                )
            {
                break;
            }
        }
        active.map_or(0, |s| s.layer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::Wires;

    #[test]
    fn shutdown_selects_the_function_page_first() {
        let wires = Wires::default();
        assert!(shut_down(&mut &wires, LEFT));
        assert_eq!(wires.leds.get(), [Some(false), None]);
        wires.unplugged.set(true);
        assert!(!shut_down(&mut &wires, RIGHT));
        wires.unplugged.set(false);
        assert!(shut_down(&mut &wires, RIGHT));
        assert_eq!(wires.leds.get(), [Some(false); 2]);
    }
    #[test]
    fn all_channels_are_unique_and_enabled() {
        for side in 0..2 {
            let mut mask = [0; 19];
            for key in 0..HALF {
                for c in channels(side * HALF + key) {
                    let bit = 1 << (c % 8);
                    assert_eq!(mask[1 + c / 8] & bit, 0);
                    mask[1 + c / 8] |= bit;
                }
            }
            assert_eq!(mask, ENABLE);
        }
    }

    #[test]
    #[cfg(not(moonlander))]
    fn channel_offsets_match_the_voyager_wiring() {
        let expected = [
            [17, 1, 50],
            [18, 2, 34],
            [19, 3, 35],
            [20, 4, 36],
            [21, 5, 37],
            [22, 6, 38],
            [23, 7, 39],
            [112, 96, 128],
            [113, 97, 129],
            [114, 98, 130],
            [115, 99, 131],
            [116, 100, 132],
            [117, 101, 133],
            [25, 9, 58],
            [26, 10, 42],
            [27, 11, 43],
            [28, 12, 44],
            [29, 13, 45],
            [30, 14, 46],
            [31, 15, 47],
            [120, 104, 136],
            [121, 105, 137],
            [122, 106, 138],
            [123, 107, 139],
            [124, 108, 140],
            [125, 109, 141],
            [22, 6, 38],
            [21, 5, 37],
            [20, 4, 36],
            [19, 3, 35],
            [18, 2, 34],
            [17, 1, 50],
            [116, 100, 132],
            [115, 99, 131],
            [114, 98, 130],
            [113, 97, 129],
            [112, 96, 128],
            [23, 7, 39],
            [29, 13, 45],
            [28, 12, 44],
            [27, 11, 43],
            [26, 10, 42],
            [25, 9, 58],
            [117, 101, 133],
            [123, 107, 139],
            [122, 106, 138],
            [121, 105, 137],
            [120, 104, 136],
            [31, 15, 47],
            [30, 14, 46],
            [125, 109, 141],
            [124, 108, 140],
        ];
        assert_eq!(core::array::from_fn::<_, KEYS, _>(channels), expected);
    }

    #[test]
    fn live_layer_and_palette_edits_reach_both_drivers_then_bus_goes_quiet() {
        let mut model = keyboard_settings::Model::new();
        let mut display = keyboard_engine::delivery::Display::default();
        model.set_palette(4, &[255, 0, 0, 0, 0, 255, 0, 0]).unwrap();
        model.set_colors(0, &[1; KEYS]).unwrap();
        model.set_colors(KEYS, &[2; KEYS]).unwrap();
        model.apply_lighting(&mut display);
        display.set_mode(0, false);
        let mut lights = Lights::default();
        let wires = Wires::default();
        let mut now = 0;
        let mut run = |lights: &mut Lights, state: Option<&Lighting>, right| {
            for _ in 0..48 {
                let before = wires.transfers.get();
                lights.update(&mut &wires, now, right, state, [0; ROWS]);
                assert!(wires.transfers.get() - before <= 2);
                now += 2;
            }
        };
        run(&mut lights, Some(&display.state), true);
        assert_eq!(wires.leds.get(), [Some(true); 2]);
        assert_eq!(wires.pwm.get()[0][channels(0)[0]], 175);
        assert_eq!(wires.pwm.get()[1][channels(KEYS - 2)[0]], 175);
        display.set_layer(1);
        run(&mut lights, Some(&display.state), true);
        assert_eq!(wires.pwm.get()[0][channels(0)[0]], 0);
        assert_eq!(wires.pwm.get()[1][channels(KEYS - 2)[1]], 175);
        model.set_colors(KEYS + KEYS - 2, &[1]).unwrap();
        model.set_palette(4, &[0, 0, 255, 0]).unwrap();
        model.apply_lighting(&mut display);
        display.state.brightness[0] = 128;
        run(&mut lights, Some(&display.state), true);
        assert_eq!(wires.pwm.get()[1][channels(KEYS - 2)[2]], 88);
        assert_eq!(wires.pwm.get()[1][channels(KEYS - 2)[1]], 0);
        assert_eq!(wires.pwm.get()[0][channels(0)[1]], 88);
        let before = wires.transfers.get();
        run(&mut lights, Some(&display.state), true);
        assert_eq!(wires.transfers.get(), before);
        wires.unplugged.set(true);
        run(&mut lights, Some(&display.state), false);
        wires.plug_in();
        run(&mut lights, Some(&display.state), true);
        assert_eq!(wires.pwm.get()[1][channels(KEYS - 2)[2]], 88);
        assert_eq!(wires.leds.get(), [Some(true); 2]);
        for off in [None, Some(8), Some(0)] {
            display.state.mode = off.unwrap_or(0);
            display.state.disabled = off == Some(0);
            run(&mut lights, off.map(|_| &display.state), true);
            assert_eq!(wires.leds.get(), [Some(false); 2]);
            display.state.disabled = false;
            display.state.mode = 0;
            run(&mut lights, Some(&display.state), true);
            assert_eq!(wires.leds.get(), [Some(true); 2]);
        }
    }

    #[test]
    fn failed_pwm_write_retries_from_shutdown_after_wrap() {
        let wires = Wires::default();
        let mut driver = Driver::default();
        for _ in 0..20 {
            driver.step(&mut &wires, RIGHT, 0, true, &[12; CHANNELS]);
        }
        wires.unplugged.set(true);
        let now = u32::MAX - 50;
        assert!(driver.step(&mut &wires, RIGHT, now, true, &[26; CHANNELS]));
        wires.plug_in();
        assert!(!driver.step(&mut &wires, RIGHT, 48, true, &[26; CHANNELS]));
        for t in 49..70 {
            driver.step(&mut &wires, RIGHT, t, true, &[26; CHANNELS]);
        }
        assert_eq!(wires.leds.get()[1], Some(true));
        assert_eq!(wires.pwm.get()[1], [26; CHANNELS]);
    }

    #[test]
    fn wired_idle_turns_the_lights_off_and_typing_wakes_them() {
        let events = crate::Events::new();
        events.set_configured(true);
        let idle = |now| {
            events.tick(now);
            events
                .keyboard
                .borrow_mut()
                .tick_idle(now, true, |out| events.output(out));
        };
        idle(600_001);
        assert!(events.display.borrow().disabled());
        events.scan_rows([2, 0, 0, 0, 0], &mut || {});
        assert!(!events.display.borrow().disabled());
    }

    #[test]
    fn effects_and_fade_follow_time_and_keys() {
        let mut anim = Animation::default();
        let mut state = Lighting::default();
        let mut frames = [[0; CHANNELS]; 2];
        let mut rows = [0; ROWS];
        let (row, col) = crate::wiring::logical(KEYS - 2);
        rows[row as usize] = 1 << col;
        for (mode, expected) in [
            (4, [175, 0, 0]),
            (5, [0, 175, 0]),
            (6, [0, 0, 175]),
            (7, [175; 3]),
        ] {
            state.mode = mode;
            render(&mut anim, &state, rows, 0, &mut frames);
            assert_eq!(channels(0).map(|c| frames[0][c]), expected);
        }
        state.mode = 1;
        render(&mut anim, &state, rows, 0, &mut frames);
        assert_ne!(frames[0][channels(0)[0]], frames[0][channels(1)[0]]);
        state.mode = 2;
        render(&mut anim, &state, rows, 85 * 16, &mut frames);
        assert_eq!(frames[0][channels(0)[1]], 175);
        assert_eq!(frames[1][channels(KEYS - 2)[1]], 175);
        state.mode = 3;
        render(&mut anim, &state, rows, 1500, &mut frames);
        assert_eq!(frames[1][channels(KEYS - 2)[0]], 175);
        assert_eq!(frames[1][channels(KEYS - 1)[0]], 0);
        render(&mut anim, &state, [0; ROWS], 1627, &mut frames);
        assert_eq!(frames[1][channels(KEYS - 2)[0]], 88);
        state.mode = 0;
        state.layer = 1;
        state.fade = true;
        state.palette[0] = 255;
        render(&mut anim, &state, rows, 1700, &mut frames);
        assert_eq!(frames[0][channels(0)[0]], 35);
        render(&mut anim, &state, rows, 1900, &mut frames);
        assert_eq!(frames[0][channels(0)[0]], 175);
    }
}
