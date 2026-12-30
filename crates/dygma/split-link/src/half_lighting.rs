//! Lighting packets the stock Defy 2.6.0 halves accept from the Neuron.

use dygma_protocol::{MAX_PAYLOAD, Packet, Side};
use keyboard_engine::lighting::{Indicators, Lighting};

pub const RETRY_LAYERS: u8 = 28;
pub const SLEEP: u8 = 4;
pub const BRIGHTNESS: u8 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Update {
    Palette(u8),
    Keys(u8),
    Underglow(u8),
    Brightness,
    Mode,
    Bluetooth,
    Sleep,
}

pub fn brightness_payload(
    [wired, wireless]: [[u8; 2]; 2],
    both_wired: bool,
    enabled: bool,
) -> [u8; 4] {
    let [keys, glow] = if !keyboard_engine::geometry::LIGHTING || !enabled {
        [0, 0]
    } else if both_wired {
        wired
    } else {
        wireless
    };
    [keys, glow, 0, 1]
}

pub fn indicator_bytes(map: &Indicators, side: Side) -> [u8; 18] {
    let mut data = [0; 18];
    let start = usize::from(side == Side::Right) * 35;
    for (i, &code) in map.leds.iter().skip(start).take(35).enumerate() {
        data[i / 2] |= (code & 15) << (4 * (i % 2));
    }
    data[17] |= map.ambient << 4;
    data
}

const NEURON: u8 = 5;
const PAIRING: u32 = 0x1f808ed4;

#[cfg(feature = "rf-replay")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairingLights {
    pub paired: u8,
    pub selected: Option<u8>,
    pub connected: Option<u8>,
}

#[cfg(feature = "rf-replay")]
pub(crate) fn advertising_slot(
    lights: PairingLights,
    more: bool,
) -> Option<[u8; dygma_protocol::SLOT_SIZE]> {
    let channel = lights.selected.filter(|slot| *slot < 5).unwrap_or(6);
    let mut payload = [
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        20,
        lights.paired & 31,
        lights.connected.map_or(5, |slot| slot.min(5)),
        channel,
        0,
        0,
    ];
    payload[..4].copy_from_slice(&PAIRING.to_le_bytes());
    Packet {
        command: 21,
        device: NEURON,
        more,
        payload: &payload,
    }
    .to_spi_slot()
    .ok()
}

pub trait HalfLighting {
    fn packet<'a>(
        &self,
        side: Side,
        update: Update,
        both_wired: bool,
        online: bool,
        more: bool,
        buf: &'a mut [u8; MAX_PAYLOAD],
    ) -> Option<Packet<'a>>;
}

impl HalfLighting for Lighting {
    fn packet<'a>(
        &self,
        side: Side,
        update: Update,
        both_wired: bool,
        online: bool,
        more: bool,
        buf: &'a mut [u8; MAX_PAYLOAD],
    ) -> Option<Packet<'a>> {
        if !keyboard_engine::geometry::LIGHTING
            && !matches!(update, Update::Brightness | Update::Sleep)
        {
            return None;
        }
        let (command, len) = match update {
            Update::Brightness => {
                buf[..4].copy_from_slice(&brightness_payload(
                    [self.brightness, self.wireless],
                    both_wired,
                    online && !self.disabled,
                ));
                (BRIGHTNESS, 4)
            }
            Update::Bluetooth => {
                buf[..18].copy_from_slice(&indicator_bytes(self.indicators.as_ref()?, side));
                (dygma_protocol::bluetooth_lights::COMMAND, 18)
            }
            Update::Mode => {
                let mut len = mode_bytes(self, buf)?;
                if self.mode == 0
                    && let Some(map) = &self.indicators
                {
                    let data = &indicator_bytes(map, side);
                    if let Some(range) = dygma_protocol::bluetooth_lights::range(data) {
                        if range != [0; 4] {
                            buf[4..8].copy_from_slice(&range);
                            buf[9] = dygma_protocol::bluetooth_lights::RANGE;
                        }
                    } else {
                        buf[10..].copy_from_slice(data);
                        len = MAX_PAYLOAD;
                    }
                }
                (21, len)
            }
            Update::Sleep => (SLEEP, 0),
            Update::Palette(chunk @ 0..=2) => {
                let start = usize::from(chunk) * 24;
                let end = (start + 24).min(self.palette.len());
                buf[0] = chunk * 6;
                // The half copies size minus one bytes after the offset.
                buf[1..][..end - start].copy_from_slice(&self.palette[start..end]);
                (23, end - start + 1)
            }
            Update::Palette(_) => return None,
            Update::Keys(layer) | Update::Underglow(layer) => {
                let (command, start, count) = match (update, side) {
                    (Update::Keys(_), Side::Left) => (24, 0, 35),
                    (Update::Keys(_), Side::Right) => (24, 35, 35),
                    (_, Side::Left) => (25, 70, 53),
                    (_, Side::Right) => (25, 123, 53),
                };
                buf[0] = layer;
                let first = 178 * usize::from(layer) + start;
                for i in 0..count / 2 {
                    let low = self.colors.get(first + 2 * i)?;
                    let high = self.colors.get(first + 2 * i + 1)?;
                    buf[1 + i] = low | (high << 4);
                }
                buf[1 + count / 2] = self.colors.get(first + count - 1)?;
                (command, 2 + count / 2)
            }
        };
        Some(Packet {
            command,
            device: NEURON,
            more,
            payload: &buf[..len],
        })
    }
}

fn mode_bytes(lighting: &Lighting, buf: &mut [u8; MAX_PAYLOAD]) -> Option<usize> {
    use keyboard_engine::lighting::SOLIDS;
    let layer = if lighting.layer < 10 {
        lighting.layer
    } else {
        0
    };
    let (id, brightness, delay, extra): (u32, u8, u8, &[u8]) = match lighting.mode {
        0 => (0x244792f5, 0, 0, &[layer, 0]),
        1..=3 if !keyboard_engine::geometry::ANIMATIONS => return None,
        1 => (0xe50aa21e, 255, 40, &[]),
        2 => (0x863116bf, 255, 40, &[]),
        // Released halves read Stalker RGBW at payload offsets 10, 12, 14 and 16.
        3 => (0x6c702ae3, 0, 50, &[0, 0, 100, 0, 0, 0, 0, 0, 100]),
        4 => (0x8c245e46, 0, 100, &lighting.solid),
        5..=8 => (0x8c245e46, 0, 100, &SOLIDS[usize::from(lighting.mode - 4)]),
        9 => (0xe7b65707, 0, 255, &[0]),
        // Display only, with no connected or advertising channel.
        10 => (PAIRING, 0, 20, &[0, 5, 6, 0, 0]),
        _ => return None,
    };
    buf[..4].copy_from_slice(&id.to_le_bytes());
    let step = match lighting.mode {
        1..=3 if lighting.timing.speed_percent != 100 => u16::from(lighting.timing.speed_percent),
        _ => 0,
    };
    buf[4..6].copy_from_slice(&step.to_le_bytes());
    buf[6..8].copy_from_slice(&[brightness, delay]);
    buf[8..][..extra.len()].copy_from_slice(extra);
    Some(8 + extra.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_palette_includes_last_white_in_each_chunk() {
        let lights = Lighting {
            palette: core::array::from_fn(|i| i as u8 + 1),
            ..Lighting::default()
        };
        let mut received = [0; 64];
        for (chunk, offset, size) in [(0, 0, 25), (1, 6, 25), (2, 12, 17)] {
            let mut buf = [0xff; MAX_PAYLOAD];
            let packet = lights
                .packet(
                    Side::Left,
                    Update::Palette(chunk),
                    true,
                    true,
                    true,
                    &mut buf,
                )
                .unwrap();
            let mut slot = packet.to_spi_slot().unwrap();
            assert_eq!(slot[..3], [23, 5, 0x80 | size]);
            let envelope = Packet::from_spi_slot(&slot).unwrap();
            let (&first, data) = envelope.payload.split_first().unwrap();
            assert_eq!(first, offset);
            received[usize::from(first) * 4..][..data.len()].copy_from_slice(data);
            slot[3 + usize::from(size)] ^= 1;
            assert!(Packet::from_spi_slot(&slot).is_err());
        }
        assert_eq!(received, lights.palette);
    }

    #[test]
    fn split_maps_exclude_neuron_and_zero_unused_nibble() {
        let mut lights = Lighting::default();
        let indices: [u8; 1780] = core::array::from_fn(|i| (i % 16) as u8);
        lights.colors.write(0, &indices).unwrap();
        for (side, command, offset, count) in [
            (Side::Left, 24, 0, 35),
            (Side::Right, 24, 35, 35),
            (Side::Left, 25, 70, 53),
            (Side::Right, 25, 123, 53),
        ] {
            for layer in 0..10 {
                let update = if command == 24 {
                    Update::Keys(layer)
                } else {
                    Update::Underglow(layer)
                };
                let mut buf = [0xff; MAX_PAYLOAD];
                let packet = lights
                    .packet(side, update, true, true, false, &mut buf)
                    .unwrap();
                assert_eq!(packet.command, command);
                assert_eq!(packet.payload.len(), if command == 24 { 19 } else { 28 });
                assert_eq!(packet.payload[0], layer);
                assert_eq!(packet.payload.last().unwrap() >> 4, 0);
                for i in 0..count {
                    let index = packet.payload[1 + i / 2] >> (4 * (i % 2)) & 15;
                    assert_eq!(index, indices[178 * usize::from(layer) + offset + i]);
                }
            }
        }
    }

    #[test]
    fn brightness_tracks_reset_inputs_and_host() {
        let lights = Lighting {
            brightness: [121, 42],
            wireless: [30, 77],
            ..Lighting::default()
        };
        for (wired, online, expected) in [
            (true, true, [121, 42, 0, 1]),
            (false, true, [30, 77, 0, 1]),
            (true, false, [0, 0, 0, 1]),
            (false, false, [0, 0, 0, 1]),
        ] {
            let mut buf = [0xff; MAX_PAYLOAD];
            let p = lights
                .packet(
                    Side::Left,
                    Update::Brightness,
                    wired,
                    online,
                    false,
                    &mut buf,
                )
                .unwrap();
            assert_eq!(p.command, 20);
            assert_eq!(p.payload, expected);
        }
    }

    #[test]
    fn mode_headers_and_fields_match_effect_order() {
        let mut lights = Lighting {
            layer: 9,
            ..Lighting::default()
        };
        let mut buf = [0xff; MAX_PAYLOAD];
        let vectors: &[&[u8]] = &[
            &[0xf5, 0x92, 0x47, 0x24, 0, 0, 0, 0, 9, 0],
            &[0x1e, 0xa2, 0x0a, 0xe5, 0, 0, 255, 40],
            &[0xbf, 0x16, 0x31, 0x86, 0, 0, 255, 40],
            &[
                0xe3, 0x2a, 0x70, 0x6c, 0, 0, 0, 50, 0, 0, 100, 0, 0, 0, 0, 0, 100,
            ],
            &[0x46, 0x5e, 0x24, 0x8c, 0, 0, 0, 100, 255, 0, 0, 0],
            &[0x46, 0x5e, 0x24, 0x8c, 0, 0, 0, 100, 0, 255, 0, 0],
            &[0x46, 0x5e, 0x24, 0x8c, 0, 0, 0, 100, 0, 0, 255, 0],
            &[0x46, 0x5e, 0x24, 0x8c, 0, 0, 0, 100, 0, 0, 0, 255],
            &[0x46, 0x5e, 0x24, 0x8c, 0, 0, 0, 100, 0, 0, 0, 0],
            &[0x07, 0x57, 0xb6, 0xe7, 0, 0, 0, 255, 0],
            &[0xd4, 0x8e, 0x80, 0x1f, 0, 0, 0, 20, 0, 5, 6, 0, 0],
        ];
        for (mode, &expected) in vectors.iter().enumerate() {
            lights.mode = mode as u8;
            let packet = lights
                .packet(Side::Left, Update::Mode, true, true, false, &mut buf)
                .unwrap();
            assert_eq!(packet.command, 21);
            assert_eq!(packet.payload, expected);
        }
        lights.mode = 0;
        lights.layer = 10;
        assert_eq!(mode_bytes(&lights, &mut buf), Some(10));
        assert_eq!(buf[8], 0);
    }

    #[test]
    fn stalker_covers_all_channels_read_by_the_released_half() {
        let lights = Lighting {
            mode: 3,
            ..Lighting::default()
        };
        let mut buf = [0xff; MAX_PAYLOAD];
        let slot = lights
            .packet(Side::Right, Update::Mode, true, true, false, &mut buf)
            .unwrap()
            .to_spi_slot()
            .unwrap();
        let packet = Packet::from_spi_slot(&slot).unwrap();
        assert_eq!(packet.payload.len(), 17);
        assert_eq!(
            [10, 12, 14, 16].map(|i| packet.payload[i]),
            [100, 0, 0, 100]
        );
    }

    #[test]
    fn bad_indices_cannot_access_unrelated_data() {
        let lights = Lighting {
            mode: 11,
            ..Lighting::default()
        };
        for update in [
            Update::Palette(3),
            Update::Keys(10),
            Update::Underglow(255),
            Update::Mode,
        ] {
            assert!(
                lights
                    .packet(
                        Side::Right,
                        update,
                        true,
                        true,
                        false,
                        &mut [0; MAX_PAYLOAD]
                    )
                    .is_none()
            );
        }
    }
}
