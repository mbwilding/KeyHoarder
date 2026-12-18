use defy_protocol::{
    Error, MAX_PAYLOAD, MAX_RF_SIZE, Packet, Side,
    rf::{Receive::*, receive},
};

const KEYS: &[u8] = &[0x44, 0x50, 10, 4, 5, 0x12, 1, 2, 0, 0, 128];

#[test]
fn split_reads_leave_the_next_frame_untouched_and_retry_without_reordering() {
    let left = Packet {
        command: 10,
        device: 3,
        more: true,
        payload: &[1, 0, 0, 0, 0],
    };
    let mut bytes = [0; MAX_RF_SIZE];
    let first = left.write_rf(&mut bytes).unwrap();
    let frames = [first, KEYS].concat();
    for split in 0..=frames.len() {
        let (a, b) = frames.split_at(split);
        for ready in [false, true] {
            let result = receive(a, b, 64, |packet| {
                assert_eq!(packet, left);
                ready
            });
            assert_eq!(
                result,
                if ready {
                    Accepted(first.len())
                } else {
                    Blocked
                }
            );
            assert_eq!(result.consumed(), if ready { first.len() } else { 0 });
        }
        let rest = &frames[first.len()..];
        let (a, b) = rest.split_at(split.saturating_sub(first.len()));
        assert_eq!(
            receive(a, b, 64, |p| {
                assert_eq!(p.key_state(), Ok((Side::Right, [1, 2, 0, 0, 128])));
                true
            }),
            Accepted(KEYS.len())
        );
    }
}

#[test]
fn skip_one_byte_per_error_and_wait_for_incomplete_payloads() {
    let mut bad = KEYS.to_vec();
    bad[5] ^= 1;
    let stream = [&[0x44][..], &bad, KEYS].concat();
    for offset in 0..=bad.len() {
        let status = receive(&stream[offset..], &[], 64, |_| panic!());
        assert_eq!(
            status,
            Discard(if offset == 1 {
                Error::InvalidCrc
            } else {
                Error::InvalidDelimiter
            })
        );
        assert_eq!(status.consumed(), 1);
    }
    for end in 0..KEYS.len() {
        assert_eq!(receive(&KEYS[..end], &[], 64, |_| panic!()), Incomplete);
    }
    assert_eq!(
        receive(&stream[1 + bad.len()..], &[], 64, |_| true),
        Accepted(KEYS.len())
    );
}

#[test]
fn header_length_is_checked_before_waiting_for_the_body() {
    for flags in 0..=255 {
        let header = [0x44, 0x50, 10, 4, flags, 0];
        let len = usize::from(flags & 127);
        for max_load in 6..=MAX_RF_SIZE + 1 {
            let result = receive(&header[..3], &header[3..], max_load, |_| true);
            if len > MAX_PAYLOAD || len + 6 >= max_load {
                assert_eq!(result, Discard(Error::InvalidLength));
            } else if len > 0 {
                assert_eq!(result, Incomplete);
            } else {
                assert_eq!(result, Discard(Error::InvalidCrc));
            }
        }
    }
}
