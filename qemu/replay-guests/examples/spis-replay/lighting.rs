use dygma_protocol::Packet;

#[derive(Clone, Copy)]
pub enum Phase {
    Status,
    Grant,
    Data,
    Send,
    Wait,
    Retry,
    Confirm,
}

impl Phase {
    pub fn next(self, reply: &[u8], seen: &mut u32) -> Self {
        match (self, reply) {
            (Self::Status, [2, 0x85]) => Self::Grant,
            (Self::Status, [2, 0x82]) => Self::Send,
            (Self::Grant, [2, 0x85]) => Self::Data,
            (Self::Data, [34, 3, slot @ ..]) => {
                let p = Packet::from_spi_slot(slot.try_into().unwrap()).unwrap();
                assert_eq!(p.device, 5);
                assert_eq!(p.more, p.command != 21);
                match p.command {
                    20 => assert_eq!(p.payload, [255, 255, 0, 1]),
                    21 => assert_eq!(p.payload, [0xf5, 0x92, 0x47, 0x24, 0, 0, 0, 0, 0, 0]),
                    23 => {
                        assert!(matches!(
                            (p.payload[0], p.payload.len()),
                            (0 | 6, 25) | (12, 17)
                        ));
                        assert!(p.payload[1..].iter().all(|&b| b == 0));
                    }
                    24 | 25 => {
                        let layer = p.payload[0];
                        assert!(layer < 10);
                        let len = if p.command == 24 { 19 } else { 28 };
                        assert_eq!(p.payload.len(), len);
                        let pair = p.payload[1];
                        assert!(matches!(pair, 0 | 255));
                        assert!(p.payload[1..len - 1].iter().all(|&b| b == pair));
                        assert_eq!(p.payload[len - 1], pair & 15);
                        if pair == 255 {
                            *seen |= 1 << (layer + 10 * (p.command - 24));
                        }
                    }
                    _ => panic!(),
                }
                Self::Status
            }
            (Self::Send, [2, 0x82 | 0x85]) => Self::Wait,
            (Self::Wait, [2, 0x80]) => Self::Retry,
            (Self::Retry, [2, 0x80]) => Self::Confirm,
            (Self::Confirm, [2, 0x80]) => Self::Status,
            _ => panic!(),
        }
    }

    pub fn mosi(self, retry: &[u8]) -> &[u8] {
        match self {
            Self::Grant => &[2, 2],
            Self::Data => &[0xff; 34],
            Self::Send => &[2, 1],
            Self::Retry => &retry[..34],
            _ => &[0xff; 2],
        }
    }
}
