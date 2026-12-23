use crate::Half;
use dygma_protocol::Error;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Battery {
    Level(u8),
    Charging,
    Full,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum BluetoothSlot {
    One,
    Two,
    Three,
    Four,
    Five,
    Inactive,
}

impl BluetoothSlot {
    fn from_index(index: u8) -> Self {
        match index {
            0 => Self::One,
            1 => Self::Two,
            2 => Self::Three,
            3 => Self::Four,
            4 => Self::Five,
            _ => Self::Inactive,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Battery,
    Pairing {
        paired: u8,
        connected: BluetoothSlot,
        advertising: BluetoothSlot,
        erased: bool,
    },
}

impl Half {
    pub fn set_battery(&mut self, battery: Option<Battery>) {
        if self.lights.battery != battery {
            let saving = self.lights.saving_on_battery();
            self.lights.battery = battery;
            self.repaint |= saving != self.lights.saving_on_battery();
            self.repaint |= self.lights.status() == Some(Status::Battery);
        }
    }

    pub fn set_status(&mut self, status: Option<Status>) {
        self.repaint |= self.lights.override_status(status);
    }
}

const GREEN: [u8; 4] = [0, 255, 0, 0];
const NUMBER_PAD: u8 = 0x80;
const BLUE: [u8; 4] = [0, 0, 255, 0];
const OFF: [u8; 4] = [0; 4];

fn pulse(t: u32) -> u8 {
    80 + (t as u8).abs_diff(128)
}

impl Status {
    pub(super) fn pairing(data: &[u8]) -> Result<Self, Error> {
        let &[
            paired @ 0..=31,
            connected @ 0..=5,
            advertising @ (0..=4 | 6),
            entry,
            erased @ 0..=1,
        ] = data
        else {
            return Err(Error::InvalidLength);
        };
        Ok(Self::Pairing {
            paired: paired | ((entry & 1) * NUMBER_PAD),
            connected: BluetoothSlot::from_index(connected),
            advertising: BluetoothSlot::from_index(advertising),
            erased: erased != 0,
        })
    }

    pub(super) fn animated(self, battery: Option<Battery>, ms: u32) -> bool {
        match self {
            Self::Battery => matches!(battery, Some(Battery::Charging | Battery::Level(0..=20))),
            Self::Pairing {
                advertising,
                erased,
                ..
            } => advertising != BluetoothSlot::Inactive || (erased && ms < 2000),
        }
    }

    pub(super) fn colour(
        self,
        index: usize,
        right: bool,
        battery: Option<Battery>,
        ms: u32,
    ) -> [u8; 4] {
        match self {
            Self::Battery => {
                let cell = match index {
                    20 => 1,
                    13 => 2,
                    6 => 3,
                    _ => return OFF,
                };
                let cells = match battery {
                    Some(Battery::Charging) => (ms / 160) % 4,
                    Some(Battery::Full | Battery::Level(71..=100)) => 3,
                    Some(Battery::Level(41..=70)) => 2,
                    Some(Battery::Level(21..=40)) => 1,
                    Some(Battery::Level(0..=20)) if cell == 1 => return [pulse(ms / 16), 0, 0, 0],
                    _ => 0,
                };
                if cell <= cells { GREEN } else { OFF }
            }
            Self::Pairing {
                paired,
                connected,
                advertising,
                erased,
            } => {
                if erased && ms < 2000 {
                    return if ms < 1000 { BLUE } else { OFF };
                }
                if index >= 35 && advertising != BluetoothSlot::Inactive {
                    let head = (ms / 40 % 53) as usize;
                    return if index - 35 == head || index - 35 == (head + 1) % 53 {
                        BLUE
                    } else {
                        OFF
                    };
                }
                if right && paired & NUMBER_PAD != 0 {
                    const DIGITS: u32 = (7 << 9) | (15 << 15) | (7 << 23);
                    return if index < 27 && DIGITS & (1 << index) != 0 {
                        BLUE
                    } else {
                        OFF
                    };
                }
                let column = index % 7;
                if index == if right { 6 } else { 0 } {
                    return [150, 150, 0, 0];
                }
                if index >= 14 || !(1..=5).contains(&column) {
                    return OFF;
                }
                let channel = (if right { 5 - column } else { column - 1 }) as u8;
                let saved = paired & (1 << channel) != 0;
                let slot = BluetoothSlot::from_index(channel);
                let active = connected == slot;
                if index >= 7 {
                    if saved || active { [255, 0, 0, 0] } else { OFF }
                } else if advertising == slot {
                    [0, 0, pulse(ms / 8), 0]
                } else if active {
                    GREEN
                } else if saved {
                    [0, 0, 0, 255]
                } else {
                    BLUE
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dygma_protocol::{Packet, Side};

    #[test]
    fn pairing_preserves_all_slots_and_both_inactive_codes() {
        use BluetoothSlot::*;
        let slots = [One, Two, Three, Four, Five];
        for index in 0..=u8::MAX {
            let connected = Status::pairing(&[0, index, 6, 0, 0]);
            let advertising = Status::pairing(&[0, 5, index, 0, 0]);
            assert_eq!(connected.is_ok(), index <= 5);
            assert_eq!(advertising.is_ok(), index < 5 || index == 6);
            let slot = slots.get(usize::from(index)).copied().unwrap_or(Inactive);
            if let Ok(status) = connected {
                assert!(
                    matches!(status, Status::Pairing { connected, advertising: Inactive, .. } if connected == slot)
                );
                assert!(!status.animated(None, 0));
            }
            if let Ok(status) = advertising {
                assert!(
                    matches!(status, Status::Pairing { advertising, connected: Inactive, .. } if advertising == slot)
                );
                assert_eq!(status.animated(None, 0), index < 5);
            }
        }
    }

    #[test]
    fn battery_cells_and_charging_across_wrap() {
        let mut h = Half::new(Side::Left);
        h.lights
            .accept(Packet {
                command: 20,
                device: 5,
                more: false,
                payload: &[255; 4],
            })
            .unwrap();
        let start = u32::MAX - 100;
        h.lights.tick(start, Side::Left, [0; 5]);
        h.set_status(Some(Status::Battery));
        if !crate::LIGHTING {
            h.set_battery(Some(Battery::Charging));
            assert!(!h.lights.tick(160, Side::Left, [0; 5]));
            assert_eq!(h.lights.key_buffer(), [0; 198]);
            assert_eq!(h.lights.strip_buffer(255), [0; 53]);
            return;
        }
        for (level, count) in [
            (0, 0),
            (20, 0),
            (21, 1),
            (40, 1),
            (41, 2),
            (70, 2),
            (71, 3),
            (100, 3),
            (101, 0),
        ] {
            h.set_battery(Some(Battery::Level(level)));
            assert_eq!(
                (0..88).filter(|&i| h.lights.rgbw(i) == GREEN).count(),
                count
            );
            assert_eq!(h.lights.rgbw(20)[0] > 0, level <= 20);
        }
        h.set_battery(Some(Battery::Full));
        assert_eq!(h.lights.rgbw(6), GREEN);
        h.set_battery(Some(Battery::Charging));
        for i in 1..=4 {
            assert!(
                h.lights
                    .tick(start.wrapping_add(i * 160), Side::Left, [0; 5])
            );
            assert_eq!(
                (0..88).filter(|&j| h.lights.rgbw(j) == GREEN).count(),
                (i % 4) as usize
            );
        }
        h.set_battery(None);
        assert_eq!(h.lights.key_buffer(), [0; 198]);
    }

    #[test]
    fn only_the_right_keycaps_change_when_the_host_requests_a_code() {
        let waiting = Status::pairing(&[1, 5, 1, 0, 0]).unwrap();
        let entry = Status::pairing(&[1, 5, 1, 1, 0]).unwrap();
        assert_eq!(waiting.colour(12, true, None, 0), [255, 0, 0, 0]);
        for index in 0..88 {
            assert_eq!(
                entry.colour(index, false, None, 80),
                waiting.colour(index, false, None, 80)
            );
            let expected = if index >= 35 {
                waiting.colour(index, true, None, 80)
            } else if [11, 10, 9, 18, 17, 16, 15, 25, 24, 23].contains(&index) {
                BLUE
            } else {
                OFF
            };
            assert_eq!(entry.colour(index, true, None, 80), expected);
        }
    }

    #[test]
    fn pairing_channels_advertising_erase_and_sleep() {
        for side in [Side::Left, Side::Right] {
            let mut h = Half::new(side);
            let packet = |command, payload| Packet {
                command,
                device: 5,
                more: false,
                payload,
            };
            h.lights.accept(packet(20, &[255, 127, 0, 0])).unwrap();
            h.lights.tick(0, side, [0; 5]);
            let data = [0xd4, 0x8e, 0x80, 0x1f, 0, 0, 0, 20, 1, 1, 2, 0, 1];
            h.lights.accept(packet(21, &data)).unwrap();
            if !crate::LIGHTING {
                assert!(h.lights.status().is_none());
                assert!(!h.lights.tick(1000, side, [0; 5]));
                assert_eq!(h.lights.key_buffer(), [0; 198]);
                assert_eq!(h.lights.strip_buffer(255), [0; 53]);
                continue;
            }
            assert_eq!(h.lights.rgbw(30), BLUE);
            assert!(h.lights.tick(1000, side, [0; 5]));
            assert_eq!(h.lights.key_buffer(), [0; 198]);
            assert!(h.lights.tick(2000, side, [0; 5]));
            let slot = |n: usize| if side == Side::Right { 5 - n } else { 1 + n };
            assert_eq!(h.lights.rgbw(slot(0)), [0, 0, 0, 255]);
            assert_eq!(h.lights.rgbw(slot(1)), GREEN);
            assert_eq!(h.lights.rgbw(slot(1) + 7), [255, 0, 0, 0]);
            assert_eq!(h.lights.rgbw(slot(4)), BLUE);
            let pulse = h.lights.rgbw(slot(2));
            assert!(h.lights.tick(2080, side, [0; 5]));
            assert_ne!(pulse, h.lights.rgbw(slot(2)));
            assert_eq!(h.lights.rgbw(35), [0, 0, 127, 0]);
            assert_eq!(h.lights.rgbw(87), [0, 0, 127, 0]);
            let mut data = data;
            data[10] = 5;
            assert!(
                h.lights
                    .accept(Packet {
                        command: 21,
                        device: 5,
                        more: false,
                        payload: &data
                    })
                    .is_err()
            );
            assert_eq!(h.lights.rgbw(slot(1)), GREEN);
            h.lights.accept(packet(4, &[])).unwrap();
            assert_eq!(h.lights.key_buffer(), [0; 198]);
            assert_eq!(h.lights.strip_buffer(255), [0; 53]);
        }
    }
}
