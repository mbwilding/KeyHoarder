use keyboard_links::{Info, Link};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Battery {
    pub mv: u16,
    pub usb: bool,
}

impl Battery {
    pub fn encode(self) -> [u8; 2] {
        (self.mv | (u16::from(self.usb) << 15)).to_le_bytes()
    }

    pub fn decode(data: [u8; 2]) -> Self {
        let word = u16::from_le_bytes(data);
        Self {
            mv: word & 0x7fff,
            usb: word & 0x8000 != 0,
        }
    }

    pub fn info(self, link: Link) -> Info {
        Info {
            connected: true,
            link,
            level: percent(self.mv),
            status: (!self.usb && self.mv != 0).then_some(0),
            millivolts: self.mv,
            version: None,
        }
    }
}

fn percent(mv: u16) -> Option<u8> {
    if !(2500..=4350).contains(&mv) {
        return None;
    }
    let curve = [
        (3300u16, 0u16),
        (3500, 5),
        (3650, 15),
        (3750, 35),
        (3850, 60),
        (4000, 80),
        (4200, 100),
    ];
    let mv = mv.clamp(3300, 4200);
    for &[(low, start), (high, end)] in curve.array_windows() {
        if mv <= high {
            return Some((start + (mv - low) * (end - start) / (high - low)) as u8);
        }
    }
    None
}

#[test]
fn voltage_is_bounded_and_usb_does_not_imply_charging() {
    assert_eq!(percent(0), None);
    assert_eq!(percent(3300), Some(0));
    assert_eq!(percent(4200), Some(100));
    assert!((3000..4300).all(|v| percent(v) <= percent(v + 1)));
    let charging_unknown = Battery {
        mv: 3800,
        usb: true,
    };
    assert_eq!(charging_unknown.info(Link::Cable).status, None);
    assert_eq!(Battery::decode(charging_unknown.encode()), charging_unknown);
}
