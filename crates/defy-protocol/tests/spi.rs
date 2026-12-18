use defy_protocol::{
    SLOT_SIZE,
    spi::{Link, MAX_TRANSFER},
};

const SEND: &[u8] = &[2, 1];
const READ: &[u8] = &[2, 2];
const POLL: &[u8] = &[0xff, 0xff];
const READY: &[u8] = &[2, 0x82];
const OK: &[u8] = &[2, 0x80];
const ERR: &[u8] = &[2, 0x81];

fn data(slots: &[u8]) -> Vec<u8> {
    let mut message = vec![(2 + SLOT_SIZE * slots.len()) as u8, 3];
    for &byte in slots {
        message.extend([byte; SLOT_SIZE]);
    }
    message
}

#[test]
fn replies_are_prepared_one_transaction_ahead() {
    let mut link = Link::default();
    assert_eq!(link.response(), READY);
    link.queue([1; SLOT_SIZE]).unwrap();
    assert!(!link.can_queue());
    assert_eq!(link.queue([2; SLOT_SIZE]), Err([2; SLOT_SIZE]));
    assert_eq!(link.response(), READY);
    link.transfer(POLL);
    assert_eq!(link.response(), [2, 0x85]);
    link.transfer(READ);
    assert_eq!(link.response(), data(&[1]));
    assert!(link.can_queue());
    link.queue([2; SLOT_SIZE]).unwrap();
    assert_eq!(link.response(), data(&[1]));
    link.transfer(&[0; 34]);
    assert_eq!(link.response(), [2, 0x85]);
    link.transfer(READ);
    assert_eq!(link.response(), data(&[2]));
    link.transfer(&[0; 34]);
    assert_eq!(link.response(), READY);
    link.transfer(READ);
    assert_eq!(link.response(), [2, 3]);
}

#[test]
fn replacing_tx_preserves_armed_response_and_unread_input() {
    let mut link = Link::default();
    link.transfer(SEND);
    link.transfer(&data(&[1]));
    link.queue([2; SLOT_SIZE]).unwrap();
    link.transfer(READ);
    link.queue([3; SLOT_SIZE]).unwrap();
    link.replace_tx(None);
    assert!(link.can_queue());
    assert_eq!(link.response(), data(&[2]));
    assert_eq!(link.pop(), Some([1; SLOT_SIZE]));
    link.transfer(&[0; 34]);
    assert_eq!(link.response(), READY);
}

#[test]
fn polls_preserve_receive_state_and_slot_padding_is_ignored() {
    let mut link = Link::default();
    link.transfer(SEND);
    assert_eq!(link.response(), OK);
    link.transfer(POLL);
    assert_eq!(link.response(), OK);
    let mut padded = data(&[1, 2]);
    padded.resize(MAX_TRANSFER, 0xff);
    link.transfer(&padded);
    assert_eq!(link.response(), OK);
    assert_eq!(link.pop(), Some([1; SLOT_SIZE]));
    assert_eq!(link.pop(), Some([2; SLOT_SIZE]));
    assert_eq!(link.pop(), None);
    link.transfer(&padded);
    assert_eq!(link.response(), ERR);
    assert_eq!(link.pop(), None);
}

#[test]
fn saturation_preserves_two_complete_batches_without_overwriting() {
    let mut link = Link::default();
    link.transfer(SEND);
    link.transfer(&data(&[1, 2, 3, 4]));
    assert_eq!(link.response(), OK);
    link.transfer(SEND);
    link.transfer(&data(&[5, 6, 7, 8]));
    assert_eq!(link.response(), [2, 0x83]);
    link.transfer(SEND);
    assert_eq!(link.response(), [2, 0x84]);
    for i in 1..=4 {
        assert_eq!(link.pop(), Some([i; SLOT_SIZE]));
    }
    link.transfer(&data(&[9]));
    assert_eq!(link.response(), [2, 0x84]);
    link.transfer(POLL);
    assert_eq!(link.response(), READY);
    for i in 5..=8 {
        assert_eq!(link.pop(), Some([i; SLOT_SIZE]));
    }
    assert_eq!(link.pop(), None);
}

#[test]
fn invalid_lengths_cancel_receive_and_recover_on_new_request() {
    let mut link = Link::default();
    for invalid in [
        &[][..],
        &[2],
        &[3, 1, 0],
        &[1, 2],
        &[0, 3],
        &[1, 3],
        &[2, 3],
        &[3, 3, 1],
        &[34, 3],
        &data(&[0; 5]),
    ] {
        link.transfer(SEND);
        assert_eq!(link.response(), OK);
        link.transfer(invalid);
        assert_eq!(link.response(), ERR);
        link.transfer(&data(&[1]));
        assert_eq!(link.response(), ERR);
        assert_eq!(link.pop(), None);
    }
    link.transfer(SEND);
    link.transfer(&data(&[1]));
    assert_eq!(link.pop(), Some([1; SLOT_SIZE]));
}

#[test]
fn startup_busy_is_once_only_and_does_not_override_requests_or_queued_data() {
    for initial in 0..=6 {
        let mut link = Link::default();
        for poll in 0..initial {
            assert_eq!(link.response(), if poll == 3 { &[2, 0x84] } else { READY });
            link.transfer(POLL);
        }
        link.transfer(SEND);
        for _ in 0..8 {
            assert_eq!(link.response(), OK);
            link.transfer(POLL);
        }
        link.transfer(&data(&[1]));
        assert_eq!(link.pop(), Some([1; SLOT_SIZE]));
        for _ in 0..8 {
            link.transfer(POLL);
            assert_eq!(link.response(), READY);
        }
    }
    let mut link = Link::default();
    link.transfer(POLL);
    link.transfer(POLL);
    link.queue([1; SLOT_SIZE]).unwrap();
    link.transfer(POLL);
    assert_eq!(link.response(), [2, 0x85]);
}

#[test]
fn lazy_slot_only_built_on_an_available_read_grant() {
    let mut link = Link::default();
    for rx in [
        POLL,
        &[3, 2],
        &[2],
        &[0; MAX_TRANSFER + 1],
        SEND,
        &data(&[1]),
    ] {
        link.transfer_with(rx, Some(|| panic!("unexpected grant")));
    }
    assert_eq!(link.pop(), Some([1; SLOT_SIZE]));
    link.queue([2; SLOT_SIZE]).unwrap();
    link.transfer_with(READ, Some(|| panic!("queued first")));
    assert_eq!(link.response(), data(&[2]));
    link.transfer_with(POLL, Some(|| panic!("poll")));
    assert_eq!(link.response(), [2, 0x85]);
    link.transfer_with(READ, Some(|| Some([3; SLOT_SIZE])));
    assert_eq!(link.response(), data(&[3]));
}
