use dygma_protocol::{MAX_PAYLOAD, Packet, Side};

const NEURON: u8 = 5;
pub(crate) const EFFECT_BOUNDARY: u8 = 11 - 3;
pub const RETRY_LAYERS: u8 = 28;
pub const SLEEP: u8 = 4;
pub const BRIGHTNESS: u8 = 20;
pub const DEFAULT_LEVELS: [[u8; 2]; 2] = [[255; 2], [125; 2]];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Update {
    Palette(u8),
    Keys(u8),
    Underglow(u8),
    Brightness,
    Mode,
    Sleep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Next,
    Previous,
}

impl Direction {
    pub(crate) fn select(self, mode: u8) -> u8 {
        match self {
            Self::Next if mode >= EFFECT_BOUNDARY - 1 => 0,
            Self::Next => mode + 1,
            Self::Previous if mode == 0 => EFFECT_BOUNDARY,
            Self::Previous => mode - 1,
        }
    }
}

#[repr(C, align(4))]
pub struct Lighting {
    pub palette: [u8; 64],
    pub colors: [u8; 1780],
    pub brightness: [u8; 2],
    pub wireless: [u8; 2],
    pub mode: u8,
    pub layer: u8,
    pub fade: bool,
    pub disabled: bool,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            palette: [0; 64],
            colors: [0; 1780],
            brightness: DEFAULT_LEVELS[0],
            wireless: DEFAULT_LEVELS[1],
            mode: 0,
            layer: 0,
            fade: false,
            disabled: false,
        }
    }
}

impl Lighting {
    pub fn brightness_payload(
        [wired, wireless]: [[u8; 2]; 2],
        both_wired: bool,
        enabled: bool,
    ) -> [u8; 4] {
        let [keys, glow] = if !enabled {
            [0, 0]
        } else if both_wired {
            wired
        } else {
            wireless
        };
        [keys, glow, 0, 1]
    }

    pub(crate) fn mode_available(&self) -> bool {
        !self.disabled || self.mode >= EFFECT_BOUNDARY
    }

    pub fn packet<'a>(
        &self,
        side: Side,
        update: Update,
        both_wired: bool,
        online: bool,
        more: bool,
        buf: &'a mut [u8; MAX_PAYLOAD],
    ) -> Option<Packet<'a>> {
        let (command, len) = match update {
            Update::Brightness => {
                buf[..4].copy_from_slice(&Self::brightness_payload(
                    [self.brightness, self.wireless],
                    both_wired,
                    online && !self.disabled,
                ));
                (BRIGHTNESS, 4)
            }
            Update::Mode => (21, self.mode_bytes(buf)?),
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
                let row = self.colors.as_chunks::<178>().0.get(usize::from(layer))?;
                let (command, start, count) = match (update, side) {
                    (Update::Keys(_), Side::Left) => (24, 0, 35),
                    (Update::Keys(_), Side::Right) => (24, 35, 35),
                    (_, Side::Left) => (25, 70, 53),
                    (_, Side::Right) => (25, 123, 53),
                };
                buf[0] = layer;
                let (pairs, last) = row[start..start + count].as_chunks::<2>();
                for (out, &[low, high]) in buf[1..].iter_mut().zip(pairs) {
                    *out = (low & 15) | (high << 4);
                }
                buf[1 + pairs.len()] = last[0] & 15;
                (command, 2 + pairs.len())
            }
        };
        Some(Packet {
            command,
            device: NEURON,
            more,
            payload: &buf[..len],
        })
    }

    fn mode_bytes(&self, buf: &mut [u8; MAX_PAYLOAD]) -> Option<usize> {
        const SOLIDS: [[u8; 4]; 5] = [
            [255, 0, 0, 0],
            [0, 255, 0, 0],
            [0, 0, 255, 0],
            [0, 0, 0, 255],
            [0; 4],
        ];
        let layer = if self.layer < 10 { self.layer } else { 0 };
        let (id, brightness, delay, extra): (u32, u8, u8, &[u8]) = match self.mode {
            0 => (0x244792f5, 0, 0, &[layer, self.fade as u8]),
            1 => (0xe50aa21e, 255, 40, &[]),
            2 => (0x863116bf, 255, 40, &[]),
            // Released halves read Stalker RGBW at payload offsets 10, 12, 14 and 16.
            3 => (0x6c702ae3, 0, 50, &[0, 0, 100, 0, 0, 0, 0, 0, 100]),
            4..=8 => (0x8c245e46, 0, 100, &SOLIDS[usize::from(self.mode - 4)]),
            9 => (0xe7b65707, 0, 255, &[0]),
            // Display only, with no connected or advertising channel.
            10 => (0x1f808ed4, 0, 20, &[0, 5, 6, 0, 0]),
            _ => return None,
        };
        buf[..4].copy_from_slice(&id.to_le_bytes());
        buf[4..8].copy_from_slice(&[0, 0, brightness, delay]);
        buf[8..][..extra.len()].copy_from_slice(extra);
        Some(8 + extra.len())
    }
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
        let lights = Lighting {
            colors: core::array::from_fn(|i| (i % 16) as u8),
            ..Lighting::default()
        };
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
                    assert_eq!(index, lights.colors[178 * usize::from(layer) + offset + i]);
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
            fade: true,
            ..Lighting::default()
        };
        let mut buf = [0xff; MAX_PAYLOAD];
        let vectors: &[&[u8]] = &[
            &[0xf5, 0x92, 0x47, 0x24, 0, 0, 0, 0, 9, 1],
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
        assert_eq!(lights.mode_bytes(&mut buf), Some(10));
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
