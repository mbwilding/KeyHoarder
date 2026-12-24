use dygma_protocol::{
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

#[test]
fn immediate_replies_match_normal_processing_across_headers_and_lengths() {
    for setup in [0, 1, 2, 3, 4, 5] {
        for command in [0xff, 1, 2, 3, 4] {
            for length in 0..=255 {
                for clocks in [0, 1, 2, 33, 34, 35, 66, 98, 130, 131] {
                    let mut link = Link::default();
                    if setup >= 1 {
                        link.transfer(&[2, 0]);
                    }
                    if setup >= 2 {
                        link.transfer(SEND);
                    }
                    if setup >= 3 {
                        link.transfer(&data(&[1]));
                        link.transfer(SEND);
                    }
                    if setup >= 4 {
                        link.transfer(&data(&[2]));
                    }
                    if setup == 5 {
                        link.pop();
                        link.pop();
                    }
                    let mut bytes = [0xff; MAX_TRANSFER + 1];
                    bytes[..2].copy_from_slice(&[length, command]);
                    let rx = &bytes[..clocks];
                    let plan = link.rearm();
                    let reply = plan.reply(rx, true);
                    link.transfer(rx);
                    if let Some(reply) = reply {
                        assert_eq!(reply, link.response());
                    }
                }
            }
        }
    }
}

#[test]
fn early_rearming_respects_startup_pending_output_and_saturation() {
    let mut link = Link::default();
    assert_eq!(link.rearm().reply(POLL, true), None);
    link.transfer(&[2, 0]);
    assert_eq!(link.rearm().reply(POLL, true), Some([2, 0x82]));
    link.queue([7; SLOT_SIZE]).unwrap();
    assert_eq!(link.rearm().reply(POLL, false), None);
    assert_eq!(link.rearm().reply(READ, true), None);
    assert_eq!(link.rearm().reply(SEND, false), Some([2, 0x80]));
    link.transfer(SEND);
    for count in 1..=4 {
        assert_eq!(
            link.rearm().reply(&data(&vec![1; count]), false),
            Some([2, 0x80])
        );
    }
    link.transfer(&data(&[1]));
    link.transfer(SEND);
    assert_eq!(link.rearm().reply(&data(&[2]), true), None);
    link.transfer(&data(&[2]));
    assert_eq!(link.rearm().reply(SEND, true), None);
    assert_eq!(link.rearm().reply(POLL, true), None);
}

#[test]
fn chained_headers_preserve_pending_input_and_defer_busy_decisions() {
    for backlog in [false, true] {
        let mut link = Link::default();
        link.transfer(&[2, 0]);
        if backlog {
            link.transfer(SEND);
            link.transfer(&data(&[1]));
        }
        let mut plan = link.rearm();
        for header in [SEND, POLL] {
            assert_eq!(plan.reply(header, false), Some([2, 0x80]));
            plan = plan.after_header(header.try_into().unwrap()).unwrap();
            link.transfer(header);
            assert_eq!(link.response(), OK);
        }
        let batch = data(&[2, 3, 4, 5]);
        assert_eq!(plan.reply(&batch, true), (!backlog).then_some([2, 0x80]));
        link.transfer(&batch);
        if backlog {
            assert_eq!(link.response(), [2, 0x83]);
            assert!(link.rearm().after_header([2, 1]).is_none());
            assert_eq!(link.pop(), Some([1; SLOT_SIZE]));
        } else {
            assert_eq!(link.response(), OK);
        }
        for key in 2..=5 {
            assert_eq!(link.pop(), Some([key; SLOT_SIZE]));
        }
        assert_eq!(link.pop(), None);
    }
}

#[test]
fn consecutive_polls_recheck_idle_before_granting_a_write() {
    let mut link = Link::default();
    link.transfer(&[2, 0]);
    let plan = link.rearm().after_header([0xff; 2]).unwrap();
    assert_eq!(plan.reply(POLL, true), Some([2, 0x82]));
    assert_eq!(plan.reply(POLL, false), None);
    assert_eq!(plan.reply(READ, true), None);
    assert_eq!(plan.reply(SEND, false), Some([2, 0x80]));
}

#[test]
fn rejected_input_preserves_backpressure_and_outbound_data() {
    let mut link = Link::default();
    link.transfer(SEND);
    link.transfer(&data(&[1]));
    link.reject_received();
    assert_eq!(link.response(), ERR);
    link.transfer(SEND);
    link.transfer(&data(&[2]));
    assert_eq!(link.response(), [2, 0x83]);
    link.reject_received();
    assert_eq!(link.response(), ERR);
    link.transfer(SEND);
    link.reject_received();
    assert_eq!(link.response(), [2, 0x84]);
    assert_eq!(link.pop(), Some([1; SLOT_SIZE]));
    assert_eq!(link.pop(), Some([2; SLOT_SIZE]));
    link.transfer(POLL);
    link.queue([3; SLOT_SIZE]).unwrap();
    link.transfer(READ);
    link.reject_received();
    assert_eq!(link.response(), data(&[3]));
}
