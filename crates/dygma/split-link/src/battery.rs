use dygma_protocol::{BATTERY_UNAVAILABLE, Side};
pub use keyboard_links::battery::{Battery, Filter, Policy};

pub fn level(payload: &[u8]) -> Result<(u8, u16), dygma_protocol::Error> {
    match *payload {
        [level, lo, hi] => Ok((level, u16::from_le_bytes([lo, hi]))),
        [level] => Ok((level, 0)),
        _ => Err(dygma_protocol::Error::InvalidLength),
    }
}

pub fn reading(value: u8) -> Option<u8> {
    (value != BATTERY_UNAVAILABLE).then_some(value)
}

pub fn policy(side: Side) -> Policy {
    Policy {
        count_first: side == Side::Right,
        status_samples: 4,
        refresh: side == Side::Left,
        grace_ms: 3000,
        request_ms: 1500,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_sample_counts_immediately_only_on_right() {
        for (side, required) in [(Side::Left, 5), (Side::Right, 4)] {
            let mut battery = Battery::default();
            for value in [0, 1, 2, 0] {
                for _ in 1..required {
                    battery.status_sample(policy(side), Some(value));
                    assert_ne!(battery.status, Some(value));
                }
                battery.status_sample(policy(side), Some(value));
                assert_eq!(battery.status, Some(value));
            }
        }
    }

    #[test]
    fn repeated_reads_postpone_only_the_left_broadcast() {
        for side in [Side::Left, Side::Right] {
            let mut b = Battery::default();
            b.request_status(0);
            b.request_status(1499);
            assert!(!b.tick(policy(side), 1500));
            assert!(!b.tick(policy(side), 2998));
            assert_eq!(b.tick(policy(side), 2999), side == Side::Left);
            assert!(!b.tick(policy(side), 4499));
            b.request_status(4500);
            b.status_sample(policy(side), Some(0));
            assert!(!b.tick(policy(side), 6000));
        }
    }

    #[test]
    fn a_level_sample_cancels_grace_but_not_a_refresh() {
        let mut b = Battery::default();
        for _ in 0..5 {
            b.status_sample(policy(Side::Left), Some(1));
        }
        b.disconnected(100);
        assert_eq!((b.level, b.status), (100, Some(1)));
        b.request_status(200);
        b.level_sample(72, 3925);
        assert!(b.tick(policy(Side::Left), 1700));
        assert!(!b.tick(policy(Side::Left), 3100));
        assert_eq!((b.level, b.status), (72, Some(1)));
        b.request_status(3200);
        b.disconnected(3201);
        assert!(b.tick(policy(Side::Left), 3201));
        assert!(!b.tick(policy(Side::Left), 6200));
        assert_eq!(b.status, Some(1));
        assert!(!b.tick(policy(Side::Left), 6201));
        assert_eq!(b.status, Some(4));
    }
}
