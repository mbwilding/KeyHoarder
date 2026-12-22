#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mouse {
    pub speed: u8,
    pub repeat_ms: u16,
    pub acceleration: u8,
    pub acceleration_interval_ms: u16,
    pub scroll_speed: u8,
    pub scroll_repeat_ms: u16,
    pub max_speed: u8,
}

impl Mouse {
    pub const DEFAULT: Self = Self {
        speed: 44,
        repeat_ms: 2,
        acceleration: 54,
        acceleration_interval_ms: 2,
        scroll_speed: 6,
        scroll_repeat_ms: 100,
        max_speed: 157,
    };
}
impl Default for Mouse {
    fn default() -> Self {
        Self::DEFAULT
    }
}

use crate::hid::mouse_report;

const UP: u8 = 1;
const DOWN: u8 = 2;
const LEFT: u8 = 4;
const RIGHT: u8 = 8;
const WHEEL: u8 = 16;
const BUTTON: u8 = 64;

pub struct Pointer {
    settings: Mouse,
    held: u32,
    buttons: u8,
    last_move: u16,
    last_accel: u16,
    last_wheel: u16,
    step: u8,
    remainder: [i16; 2],
}

impl Default for Pointer {
    fn default() -> Self {
        Self {
            settings: Mouse::DEFAULT,
            held: 0,
            buttons: 0,
            last_move: 0,
            last_accel: 0,
            last_wheel: 0,
            step: 0,
            remainder: [0; 2],
        }
    }
}

impl Pointer {
    pub(crate) fn moving(&self) -> bool {
        self.held != 0
    }

    pub fn configure(&mut self, settings: Mouse) {
        self.settings = settings;
    }

    pub fn update(&mut self, now: u32, held: impl Iterator<Item = u16>) -> Option<[u8; 6]> {
        self.update_with_buttons(now, held, core::convert::identity)
    }

    pub(crate) fn update_with_buttons(
        &mut self,
        now: u32,
        held: impl Iterator<Item = u16>,
        merge: impl FnOnce(u8) -> u8,
    ) -> Option<[u8; 6]> {
        let now = now as u16;
        let settings = self.settings;
        let mut keys = 0;
        let mut buttons = 0;
        let mut movement = 0;
        let mut scroll = 0;
        for key in held {
            match key {
                0x5041..=0x505f => buttons |= key as u8 & !BUTTON,
                0x5001..=0x501f => {
                    let code = key as u8;
                    keys |= 1 << code;
                    if code & WHEEL == 0 {
                        movement |= code;
                    } else if scroll == 0 {
                        scroll = code;
                    }
                }
                _ => {}
            }
        }
        if keys & !self.held != 0 {
            self.last_move = now;
            self.last_accel = now;
            self.last_wheel = now.wrapping_sub(settings.scroll_repeat_ms);
        }
        self.held = keys;

        let mut delta = [0; 2];
        if movement == 0 {
            self.step = 0;
        } else if now.wrapping_sub(self.last_move) > settings.repeat_ms {
            self.last_move = now;
            if now.wrapping_sub(self.last_accel) > settings.acceleration_interval_ms {
                self.last_accel = now;
                let increment = settings.acceleration;
                if self.step < 255 - increment {
                    self.step += increment;
                }
            }
            let axis = |positive, negative| {
                let direction =
                    i8::from(movement & positive != 0) - i8::from(movement & negative != 0);
                i16::from(direction.wrapping_mul(settings.speed as i8))
            };
            let mut axes = [axis(RIGHT, LEFT), axis(DOWN, UP)];
            let mut limit = i16::from(settings.max_speed);
            if !axes.contains(&0) {
                axes = axes.map(diagonal);
                limit = diagonal(limit);
            }
            let gain = acceleration(self.step);
            for i in 0..2 {
                let subpixels = if axes[i] == 0 {
                    0
                } else {
                    (axes[i] * gain + self.remainder[i]).clamp(-limit, limit)
                };
                delta[i] = (subpixels / 16) as i8;
                self.remainder[i] = subpixels % 16;
            }
        }

        let mut wheel = 0;
        let mut pan = 0;
        if scroll != 0 && now.wrapping_sub(self.last_wheel) > settings.scroll_repeat_ms {
            self.last_wheel = now;
            let speed = settings.scroll_speed as i8;
            if scroll & UP != 0 {
                wheel = speed;
            } else if scroll & DOWN != 0 {
                wheel = speed.wrapping_neg();
            } else if scroll & LEFT != 0 {
                pan = speed.wrapping_neg();
            } else if scroll & RIGHT != 0 {
                pan = speed;
            }
        }
        let buttons = merge(buttons);
        if buttons == self.buttons && delta == [0; 2] && wheel == 0 && pan == 0 {
            return None;
        }
        self.buttons = buttons;
        Some(mouse_report(buttons, delta[0], delta[1], wheel, pan))
    }
}

fn acceleration(step: u8) -> i16 {
    let step = i16::from(step);
    if step < 128 {
        1 + step * step / 128
    } else {
        let remaining = 256 - step;
        255 - remaining * remaining / 128
    }
}

fn diagonal(value: i16) -> i16 {
    match value * 99 / 140 {
        0 => value,
        adjusted => adjusted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_change_immediately_and_ignore_warp_and_keyboard_keys() {
        let mut p = Pointer::default();
        let keys = [0x5041, 0x5050, 0x5025, 0x5060, 0x0004, 0x4401];
        assert_eq!(p.update(1, keys.into_iter()), Some([2, 17, 0, 0, 0, 0]));
        assert_eq!(p.update(2, keys.into_iter()), None);
        assert_eq!(p.update(3, [0x5041].into_iter()), Some([2, 1, 0, 0, 0, 0]));
        assert_eq!(p.update(3, [].into_iter()), Some([2, 0, 0, 0, 0, 0]));
        assert_eq!(p.update(3, [].into_iter()), None);
    }

    #[test]
    fn strict_move_timer_accumulates_signed_subpixels_across_wrap() {
        let mut p = Pointer::default();
        p.configure(Mouse {
            speed: 1,
            repeat_ms: 1,
            acceleration_interval_ms: 64,
            ..Mouse::DEFAULT
        });
        let start = u32::MAX - 9;
        for t in 0..32 {
            assert_eq!(p.update(start.wrapping_add(t), [0x5004].into_iter()), None);
        }
        assert_eq!(
            p.update(22, [0x5004].into_iter()),
            Some([2, 0, 255, 0, 0, 0])
        );
        assert_eq!(p.update(24, [0x5004, 0x5008].into_iter()), None);
        assert_eq!(p.update(26, [0x5004, 0x5008].into_iter()), None);
    }

    #[test]
    fn acceleration_limits_diagonal_drag_and_resets_when_idle() {
        let mut p = Pointer::default();
        p.configure(Mouse {
            speed: 24,
            repeat_ms: 0,
            max_speed: 127,
            acceleration: 64,
            acceleration_interval_ms: 1,
            ..Mouse::DEFAULT
        });
        let drag = [0x5009, 0x5042];
        assert_eq!(p.update(0, drag.into_iter()), Some([2, 2, 0, 0, 0, 0]));
        assert_eq!(p.update(1, drag.into_iter()), Some([2, 2, 1, 255, 0, 0]));
        assert_eq!(p.update(2, drag.into_iter()), Some([2, 2, 5, 251, 0, 0]));
        assert_eq!(p.update(3, [].into_iter()), Some([2, 0, 0, 0, 0, 0]));
        assert_eq!(p.update(4, [0x5002].into_iter()), None);
        assert_eq!(p.update(5, [0x5002].into_iter()), None);
        assert_eq!(p.remainder, [0, 15]);
        assert_eq!(p.update(6, [0x5002].into_iter()), Some([2, 0, 0, 7, 0, 0]));
        assert_eq!(
            [0, 64, 127, 128, 192, 254].map(acceleration),
            [1, 33, 127, 127, 223, 255]
        );
    }

    #[test]
    fn wheel_pans_and_scrolls_at_configured_intervals() {
        for (key, wheel, pan) in [
            (0x5011, 3, 0),
            (0x5012, 253, 0),
            (0x5014, 0, 253),
            (0x5018, 0, 3),
        ] {
            let mut p = Pointer::default();
            p.configure(Mouse {
                scroll_speed: 3,
                scroll_repeat_ms: 5,
                ..Mouse::DEFAULT
            });
            let report = Some([2, 0, 0, 0, wheel, pan]);
            assert_eq!(p.update(0, [key].into_iter()), None);
            assert_eq!(p.update(1, [key].into_iter()), report);
            assert_eq!(p.update(6, [key].into_iter()), None);
            assert_eq!(p.update(7, [key].into_iter()), report);
            assert_eq!(p.update(13, [].into_iter()), None);
        }
    }
}
