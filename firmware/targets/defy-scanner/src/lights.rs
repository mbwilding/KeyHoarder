use crate::{Battery, Status};
use dygma_protocol::bluetooth_lights as bt;
use dygma_protocol::{BATTERY_SAVING, Error, Packet, Side};

use keyboard_lighting::{Animation, Effect, FRAME_MS, Timing, scale};

fn position(index: usize) -> (usize, usize) {
    if index < 27 {
        (index / 7, index % 7)
    } else {
        (4, index - 27)
    }
}

#[derive(Default)]
pub struct Lights {
    bluetooth: [u8; 18],
    palette: [[u8; 4]; 16],
    keys: [[u8; 18]; 10],
    glow: [[u8; 27]; 10],
    brightness: [u8; 2],
    animation: Animation<35>,
    pub(super) battery: Option<Battery>,
    saving: bool,
    local: Option<Status>,
    remote: Option<Status>,
    since: u32,
    now: u32,
    frame: u32,
    right: bool,
    held: [u8; 5],
    #[cfg(all(feature = "mixed-budget", feature = "dock-budget"))]
    pub(super) searching: u8,
    host: bool,
    pub(super) asleep: bool,
}

impl Lights {
    pub(super) fn status(&self) -> Option<Status> {
        self.local.or(self.remote)
    }

    pub(super) fn override_status(&mut self, status: Option<Status>) -> bool {
        let old = self.status();
        self.local = status;
        self.status_changed(old)
    }

    fn status_changed(&mut self, old: Option<Status>) -> bool {
        if old == self.status() {
            return false;
        }
        if let (
            Some(Status::Pairing { advertising: a, .. }),
            Some(Status::Pairing { advertising: b, .. }),
        ) = (old, self.status())
            && a == b
        {
            return true;
        }
        self.since = self.now;
        self.frame = self.now;
        true
    }

    pub fn layer(&self) -> Option<u8> {
        match self.animation.effect() {
            Effect::Layer(layer) => Some(layer),
            _ => None,
        }
    }

    pub(super) fn saving_on_battery(&self) -> bool {
        self.saving && matches!(self.battery, Some(Battery::Level(0..=20)))
    }

    pub fn rgbw(&self, index: usize) -> [u8; 4] {
        let (colour, level) = self.pixel(index, 255);
        scale(colour, level)
    }

    pub(super) fn wake_in_ms(&self, now: u32) -> Option<u32> {
        if self.brightness == [0; 2] {
            return None;
        }
        let animated = match self.status() {
            Some(status) => status.animated(self.battery, self.frame.wrapping_sub(self.since)),
            None => self.host && (self.breathing() || self.animation.needs_frame()),
        };
        animated.then(|| FRAME_MS.saturating_sub(now.wrapping_sub(self.frame)))
    }

    pub(super) fn tick(&mut self, now: u32, side: Side, keys: [u8; 5]) -> bool {
        if !crate::LIGHTING {
            return false;
        }
        self.now = now;
        self.right = side == Side::Right;
        if self.brightness == [0; 2] {
            return false;
        }
        let elapsed = now.wrapping_sub(self.frame);
        if elapsed < FRAME_MS
            && !(matches!(self.animation.effect(), Effect::Stalker(_)) && self.held != keys)
        {
            return false;
        }
        if let Some(status) = self.status() {
            let animate = status.animated(self.battery, self.frame.wrapping_sub(self.since));
            self.frame = now;
            return animate;
        }
        self.held = keys;
        let changed = self.animation.tick(now, |i| {
            let (row, col) = position(i);
            keys[row] & (1 << col) != 0
        });
        self.frame = now;
        (changed || self.breathing()) && self.host
    }

    fn breathing(&self) -> bool {
        self.bluetooth[17] & 0x80 != 0
    }

    fn bluetooth_colour(&self, index: usize) -> Option<[u8; 4]> {
        let mut code = if index < 35 {
            (self.bluetooth[index / 2] >> (4 * (index % 2))) & 15
        } else {
            0
        };
        if code == 0 && index >= 27 {
            code = self.bluetooth[17] >> 4;
        }
        let value = if code & bt::BREATHE == 0 {
            255
        } else {
            let t = (self.frame % 2000).abs_diff(1000);
            (16 + (t * t * (3000 - 2 * t) / 1_000_000) * 239 / 1000) as u8
        };
        Some(match code & 7 {
            bt::RED => [value, 0, 0, 0],
            bt::GREEN => [0, value, 0, 0],
            bt::BLUE => [0, 0, value, 0],
            bt::WHITE => [0, 0, 0, value],
            bt::OFF => [0; 4],
            _ => return None,
        })
    }

    fn pixel(&self, index: usize, limit: u8) -> ([u8; 4], u8) {
        #[cfg(all(feature = "mixed-budget", feature = "dock-budget"))]
        if crate::LIGHTING && self.searching != 0 && (35..88).contains(&index) {
            return ([self.searching, 0, 0, 0], limit);
        }
        if !crate::LIGHTING
            || index >= 88
            || (index >= 35 && self.saving_on_battery())
            || (!self.host && self.status().is_none())
        {
            return ([0; 4], 0);
        }
        let level = self.brightness[usize::from(index >= 35)].min(limit);
        if let Some(status) = self.status() {
            return (
                status.colour(
                    index,
                    self.right,
                    self.battery,
                    self.now.wrapping_sub(self.since),
                ),
                level,
            );
        }
        if self.animation.effect() != Effect::Off
            && let Some(colour) = self.bluetooth_colour(index)
        {
            return (colour, level);
        }
        let col = if index < 35 {
            position(index).1
        } else {
            (index - 35) * 8 / 53
        };
        let col = if self.right { 15 - col } else { col };
        let colour = self.animation.colour(index, col as u8 * 16, |layer| {
            let layer = usize::from(layer);
            let (pairs, led): (&[u8], _) = if index < 35 {
                (&self.keys[layer], index)
            } else {
                (&self.glow[layer], index - 35)
            };
            let entry = (pairs[led / 2] >> (4 * (led % 2))) & 15;
            self.palette[usize::from(entry)]
        });
        (colour, level)
    }

    fn mode(&mut self, payload: &[u8]) -> Result<(), Error> {
        let id = u32::from_le_bytes(payload[..4].try_into().unwrap());
        let old = self.status();
        let remote = match (id, &payload[8..]) {
            (0xe7b65707, [_]) => Some(Status::Battery),
            (0xe7b65707, _) => return Err(Error::InvalidLength),
            (0x1f808ed4, data) => Some(Status::pairing(data)?),
            _ => None,
        };
        if remote.is_some() {
            self.remote = remote;
            self.status_changed(old);
            return Ok(());
        }
        let step = u16::from_le_bytes([payload[4], payload[5]]);
        let mut timing = Timing::default();
        let effect = match (id, &payload[8..]) {
            (0x244792f5, [layer, _]) if *layer < 10 => Effect::Layer(*layer),
            (0xe50aa21e | 0x863116bf, []) => Effect::Rainbow {
                wave: id == 0xe50aa21e,
            },
            (0x6c702ae3, [_, _, r, _, g, _, b, _, w]) => Effect::Stalker([*r, *g, *b, *w]),
            (0x8c245e46, [r, g, b, w]) => Effect::Solid([*r, *g, *b, *w]),
            (0x244792f5 | 0xe50aa21e | 0x863116bf | 0x6c702ae3 | 0x8c245e46, _) => {
                return Err(Error::InvalidLength);
            }
            _ => Effect::Off,
        };
        self.remote = None;
        self.status_changed(old);
        if effect != self.animation.effect() {
            self.held = [0; 5];
            self.frame = self.now;
        }
        if matches!(effect, Effect::Rainbow { .. } | Effect::Stalker(_))
            && (25..=200).contains(&step)
        {
            timing.speed_percent = step as u8;
        }
        self.animation.select(effect, timing, self.now);
        Ok(())
    }

    #[cfg_attr(feature = "keys-only", inline(never))]
    #[cfg_attr(all(feature = "layout", not(feature = "keys-only")), inline(always))]
    pub(super) fn accept(&mut self, p: Packet<'_>) -> Result<bool, Error> {
        if !crate::LIGHTING && matches!(p.command, 21 | 23..=25 | bt::COMMAND) {
            return Ok(false);
        }
        match (p.command, p.payload) {
            (52, [online, _, _, _]) => self.host = *online != 0,
            (20, [keys, glow, _, _]) => {
                self.asleep = false;
                self.brightness = [*keys, *glow];
            }
            (BATTERY_SAVING, [mode]) => {
                let was = self.saving_on_battery();
                self.saving = *mode != 0;
                return Ok(was != self.saving_on_battery());
            }
            (4, []) => {
                self.asleep = true;
                self.brightness = [0; 2];
            }
            (bt::COMMAND, bytes) if bytes.len() == 18 => self.bluetooth.copy_from_slice(bytes),
            (21, bytes) if bytes.len() == 10 && bytes[..4] == 0x244792f5u32.to_le_bytes() => {
                let colours = if bytes[9] == bt::RANGE {
                    bt::expand(bytes[4..8].try_into().unwrap()).ok_or(Error::InvalidLength)?
                } else {
                    [0; 18]
                };
                self.mode(bytes)?;
                self.bluetooth = colours;
            }
            (21, bytes) if bytes.len() == 28 && bytes[..4] == 0x244792f5u32.to_le_bytes() => {
                self.mode(&bytes[..10])?;
                self.bluetooth.copy_from_slice(&bytes[10..]);
            }
            (21, bytes) if bytes.len() >= 8 => self.mode(bytes)?,
            (23, [offset, data @ ..]) if !data.is_empty() && data.len() % 4 == 0 => {
                let start = usize::from(*offset);
                let colors = data.as_chunks::<4>().0;
                self.palette
                    .get_mut(start..start + colors.len())
                    .ok_or(Error::InvalidLength)?
                    .copy_from_slice(colors);
            }
            (24, [layer, data @ ..]) if *layer < 10 && data.len() == 18 => {
                self.keys[usize::from(*layer)].copy_from_slice(data)
            }
            (25, [layer, data @ ..]) if *layer < 10 && data.len() == 27 => {
                self.glow[usize::from(*layer)].copy_from_slice(data)
            }
            (4 | 20 | 21 | 23 | 24 | 25 | bt::COMMAND | BATTERY_SAVING | 52, _) => {
                return Err(Error::InvalidLength);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

fn key_slot(key: usize) -> usize {
    match key {
        0..21 => 4 * (key % 7) + key / 7,
        21..27 => 28 + (key - 21) / 2 + 4 * key.is_multiple_of(2) as usize,
        _ => 4 * (key - 27) + 3,
    }
}

impl Lights {
    fn pwm(&self, index: usize, limit: u8) -> [u8; 4] {
        let (colour, level) = self.pixel(index, limit);
        // Defy 2.6.0 scales keys to 80% and strips to 50% before truncating.
        let gain = u32::from(level) * if index < 35 { 8 } else { 5 };
        colour.map(|channel| (u32::from(channel) * gain / 2550) as u8)
    }

    pub fn strip_buffer(&self, limit: u8) -> [u32; 53] {
        core::array::from_fn(|i| {
            let [r, g, b, w] = self.pwm(35 + i, limit);
            u32::from_be_bytes([g, r, b, w])
        })
    }

    pub fn key_buffer(&self) -> [u8; 198] {
        let mut out = [0; 198];
        for key in 0..35 {
            let slot = key_slot(key);
            let start = 18 * (slot / 4) + 4 * (slot % 4);
            out[start..start + 4].copy_from_slice(&self.pwm(key, 255));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    #[test]
    fn saving_only_repaints_when_the_low_battery_override_changes() {
        let mut lights = Lights::default();
        let mode = |payload| Packet {
            device: 5,
            command: BATTERY_SAVING,
            more: false,
            payload,
        };
        assert!(!lights.accept(mode(&[1])).unwrap());
        lights.battery = Some(Battery::Level(20));
        assert!(!lights.accept(mode(&[1])).unwrap());
        assert_eq!(lights.accept(mode(&[])), Err(Error::InvalidLength));
        assert_eq!(lights.accept(mode(&[0, 1])), Err(Error::InvalidLength));
        assert!(lights.accept(mode(&[0])).unwrap());
        assert!(lights.accept(mode(&[1])).unwrap());
        lights.battery = Some(Battery::Charging);
        assert!(!lights.accept(mode(&[0])).unwrap());
        let bad_sleep = Packet {
            command: 4,
            ..mode(&[1])
        };
        assert_eq!(lights.accept(bad_sleep), Err(Error::InvalidLength));
    }

    #[test]
    fn stock_output_preserves_the_whole_slider_range() {
        let mut lights = Lights {
            host: true,
            ..Default::default()
        };
        lights
            .animation
            .select(Effect::Layer(0), Timing::default(), 0);
        for level in 0..=255u8 {
            lights.brightness = [level; 2];
            for value in 0..=255u8 {
                lights.palette[0] = [value; 4];
                let product = u32::from(level) * u32::from(value);
                assert_eq!(lights.pwm(0, 255), [(product * 4 / 1275) as u8; 4]);
                assert_eq!(lights.pwm(35, 255), [(product / 510) as u8; 4]);
            }
        }
    }

    #[test]
    fn controller_timing_reaches_the_scanner() {
        use dygma_split_link::half_lighting::HalfLighting;
        use keyboard_engine::{delivery::Display, lighting::Update};
        use keyboard_settings::Model;

        let mut model = Model::default();
        model
            .set(keyboard_settings::Field::AnimationSpeed, 150)
            .unwrap();
        let mut display = Display::default();
        let mut lights = Lights {
            host: true,
            brightness: [255; 2],
            ..Default::default()
        };
        lights.palette[1] = [255, 0, 0, 0];
        lights.palette[2] = [0, 0, 255, 0];
        lights.keys[0][0] = 1;
        lights.keys[1][0] = 2;
        lights.glow[0][26] = 2;
        lights.glow[1][26] = 1;
        let send = |display: &Display, lights: &mut Lights| {
            let mut buf = [0; dygma_protocol::MAX_PAYLOAD];
            let packet = display
                .state
                .packet(Side::Left, Update::Mode, true, true, false, &mut buf)
                .unwrap();
            lights.accept(packet).unwrap();
        };
        model.apply_lighting(&mut display);
        send(&display, &mut lights);
        assert_eq!(lights.rgbw(0), [255, 0, 0, 0]);
        assert_eq!(lights.rgbw(87), [0, 0, 255, 0]);
        display.set_layer(1);
        send(&display, &mut lights);
        assert_eq!(lights.key_buffer()[..4], [0, 0, 204, 0]);
        assert_eq!(lights.strip_buffer(255)[52].to_be_bytes(), [0, 127, 0, 0]);
        assert_eq!(lights.wake_in_ms(0), None);
        model.set_mode(1).unwrap();
        model.apply_lighting(&mut display);
        send(&display, &mut lights);
        lights.tick(40, Side::Left, [0; 5]);
        assert_eq!(
            lights.animation.colour(0, 0, |_| unreachable!()),
            [246, 9, 0, 0]
        );
    }

    #[test]
    fn rainbow_wave_wraps_smoothly_on_both_strips() {
        for side in [Side::Left, Side::Right] {
            let mut lights = Lights {
                host: true,
                brightness: [255; 2],
                ..Default::default()
            };
            lights
                .animation
                .select(Effect::Rainbow { wave: true }, Timing::default(), 0);
            lights.tick(FRAME_MS, side, [0; 5]);
            let first = lights.strip_buffer(255);
            let mut previous = first;
            for frame in 2..=256 {
                lights.tick(frame * FRAME_MS, side, [0; 5]);
                let next = lights.strip_buffer(255);
                for (i, (a, b)) in previous.into_iter().zip(next).enumerate() {
                    assert!(
                        a.to_be_bytes()
                            .into_iter()
                            .zip(b.to_be_bytes())
                            .all(|(x, y)| x.abs_diff(y) <= 2),
                        "{side:?} LED {i} frame {frame}: {a:08x} to {b:08x}"
                    );
                }
                previous = next;
            }
            assert_eq!(previous, first);
        }
    }

    #[test]
    fn strip_order_brightness_and_last_nibble() {
        let mut lights = Lights {
            host: true,
            brightness: [0, 255],
            ..Default::default()
        };
        lights
            .animation
            .select(Effect::Layer(9), Timing::default(), 0);
        lights.palette[1] = [255, 128, 64, 32];
        for i in 0..53 {
            lights.glow[9].fill(0);
            lights.glow[9][i / 2] = 1 << (4 * (i % 2));
            let mut expected = [0; 53];
            expected[i] = 0x20401008;
            assert_eq!(lights.strip_buffer(128), expected);
        }
        lights.brightness[1] = 64;
        assert_eq!(lights.strip_buffer(128)[52], 0x10200804);
        lights.glow[9][26] = 0x10;
        assert_eq!(lights.strip_buffer(255), [0; 53]);
    }

    #[test]
    fn each_key_has_a_unique_slot_with_two_padding_bytes_per_group() {
        let mut lights = Lights {
            host: true,
            brightness: [255, 0],
            ..Default::default()
        };
        lights
            .animation
            .select(Effect::Layer(0), Timing::default(), 0);
        lights.palette[1] = [1, 2, 3, 4];
        let mut seen = [false; 35];
        for key in 0..35 {
            let slot = key_slot(key);
            assert!(!seen[slot]);
            seen[slot] = true;
            lights.keys[0].fill(0);
            lights.keys[0][key / 2] = 1 << (4 * (key % 2));
            let mut expected = [0; 198];
            let start = slot * 4 + slot / 4 * 2;
            expected[start..start + 4].copy_from_slice(&[0, 1, 2, 3]);
            assert_eq!(lights.key_buffer(), expected);
        }
        lights.host = false;
        assert_eq!(lights.key_buffer(), [0; 198]);
    }

    #[test]
    #[ignore = "requires DEFY_TEST_DATA/keyscanner.bin"]
    fn key_slots_match_the_release() {
        let bytes = defy_tools::scanner().unwrap();
        for key in 0..35 {
            assert_eq!(key_slot(key), bytes[0x203d4 + key] as usize);
        }
    }
}
