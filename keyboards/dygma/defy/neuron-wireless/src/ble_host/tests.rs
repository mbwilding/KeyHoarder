use super::*;
use crate::bluetooth::{
    Input, Protocol,
    gatt::{Characteristic, Handles},
};

const ENCRYPTED: [u8; 10] = [0x1a, 0, 10, 0, 3, 0, 0, 0, 0x21, 16];
const MTU: [u8; 8] = [0x55, 0, 8, 0, 3, 0, 247, 0];
const LEDS: [u8; 19] = [0x50, 0, 19, 0, 3, 0, 2, 1, 0, 0, 0, 0, 2, 0, 0, 0, 1, 0, 7];
const SUBSCRIBE: [u8; 20] = [
    0x50, 0, 20, 0, 3, 0, 5, 1, 0, 0, 0, 0, 1, 0, 0, 0, 2, 0, 1, 0,
];
const CREDIT: [u8; 7] = [0x57, 0, 7, 0, 3, 0, 1];

pub(super) fn service() -> Service {
    let mut base = 500;
    Service::register(|item| {
        base += 4;
        Ok::<_, ()>(match item {
            Characteristic::Leds(Protocol::Report) => Handles {
                value: 258,
                cccd: 0,
            },
            Characteristic::Input(Input::Keyboard) => Handles {
                value: 260,
                cccd: 261,
            },
            _ => Handles {
                value: base,
                cccd: if item.properties().notify {
                    base + 1
                } else {
                    0
                },
            },
        })
    })
    .unwrap()
}

#[test]
fn an_mtu_exchange_before_or_after_encryption_needs_a_successful_reply() {
    let service = service();
    assert!(Link::new(0xffff, 32).is_none());
    assert!(Link::new(0xfffe, 32).is_none());
    for limit in 23..=247 {
        for before in [false, true] {
            let mut link = Link::new(3, limit).unwrap();
            let reply = |handle, mtu| {
                assert_eq!((handle, mtu), (3, limit));
                true
            };
            if before {
                assert_eq!(link.receive(&service, &MTU, reply), Action::Ignore);
            }
            assert_eq!(
                link.receive(&service, &ENCRYPTED, reply),
                Action::Encrypted {
                    payload_limit: if before { payload_limit(limit) } else { 20 }
                }
            );
            if !before {
                assert_eq!(
                    link.receive(&service, &MTU, reply),
                    Action::Deliver(Event::PayloadLimit(payload_limit(limit)))
                );
            }
        }
    }
    let mut link = Link::new(3, 247).unwrap();
    assert_eq!(link.receive(&service, &MTU, |_, _| false), Action::Close);
    assert_eq!(
        link.receive(&service, &ENCRYPTED, |_, _| true),
        Action::Close
    );
}

#[test]
fn only_an_encrypted_link_delivers_accepted_writes_and_credit() {
    let service = service();
    let mut link = Link::new(3, 247).unwrap();
    let mut receive = |bytes: &[u8]| link.receive(&service, bytes, |_, _| unreachable!());
    for message in [&CREDIT[..], &SUBSCRIBE, &LEDS] {
        assert_eq!(receive(message), Action::Ignore);
    }
    assert_eq!(receive(&ENCRYPTED), Action::Encrypted { payload_limit: 20 });
    assert_eq!(receive(&ENCRYPTED), Action::Ignore);
    assert_eq!(
        receive(&SUBSCRIBE),
        Action::Deliver(Event::Subscription(Input::Keyboard, true))
    );
    assert_eq!(
        receive(&LEDS),
        Action::Deliver(Event::Leds(Protocol::Report, 7))
    );
    assert_eq!(receive(&CREDIT), Action::Deliver(Event::Credit));
    for (offset, value) in [(4, 4), (12, 3), (12, 4), (13, 1), (14, 1)] {
        let mut invalid = LEDS;
        invalid[offset] = value;
        assert_eq!(receive(&invalid), Action::Ignore);
    }
    let mut lost = ENCRYPTED;
    lost[8] = 0x11;
    assert_eq!(receive(&lost), Action::Close);
    assert_eq!(receive(&LEDS), Action::Close);
}

#[test]
fn timeouts_bad_lengths_and_link_loss_are_terminal() {
    let service = service();
    for id in [0x11, 0x3b, 0x56] {
        let mut link = Link::new(3, 32).unwrap();
        let mut receive = |bytes: &[u8]| link.receive(&service, bytes, |_, _| unreachable!());
        assert_eq!(receive(&[id, 0, 7, 0, 4, 0, 0]), Action::Ignore);
        assert_eq!(receive(&[id, 0, 7, 0, 3, 0, 0]), Action::Close);
        assert_eq!(receive(&ENCRYPTED), Action::Close);
    }
    for packet in [&ENCRYPTED[..], &CREDIT, &MTU, &LEDS, &SUBSCRIBE] {
        for end in 0..packet.len() {
            let mut link = Link::new(3, 32).unwrap();
            let mut receive = |bytes: &[u8]| link.receive(&service, bytes, |_, _| unreachable!());
            assert_eq!(receive(&ENCRYPTED), Action::Encrypted { payload_limit: 20 });
            assert_eq!(receive(&packet[..end]), Action::Close);
        }
    }
    for mode in 0..=255 {
        let mut packet = ENCRYPTED;
        packet[8] = mode;
        let action = Link::new(3, 32)
            .unwrap()
            .receive(&service, &packet, |_, _| unreachable!());
        assert_eq!(
            matches!(action, Action::Encrypted { .. }),
            matches!(mode, 0x21 | 0x31 | 0x41)
        );
    }
}

#[test]
fn a_session_retries_on_credit_and_cannot_send_after_losing_encryption() {
    use core::{cell::Cell, pin::pin, task::Poll};
    use embassy_futures::poll_once;
    let mut events = crate::Events::new();
    assert!(Link::new(3, 32).unwrap().bind(&mut events).is_none());
    let service = service();
    let mut link = Link::new(3, 32).unwrap();
    assert_eq!(
        link.receive(&service, &ENCRYPTED, |_, _| unreachable!()),
        Action::Encrypted { payload_limit: 20 }
    );
    let session = link.bind(&mut events).unwrap();
    let producer = session.events();
    let mut lost = ENCRYPTED;
    lost[8] = 0x11;
    let next = Cell::new(None::<&[u8]>);
    let sends = Cell::new(0);
    let mut task = pin!(session.run(
        &service,
        async || {
            core::future::poll_fn(|_| {
                next.take()
                    .map_or(Poll::Pending, |data| Poll::Ready(Some(data)))
            })
            .await
        },
        |conn, mtu| (conn, mtu) == (3, 32),
        |conn, handle, value| {
            assert_eq!((conn, handle), (3, 260));
            assert_eq!(value, [0; 29]);
            sends.set(sends.get() + 1);
            Err(NotifyError::Busy)
        },
    ));
    for packet in [&SUBSCRIBE[..], &LEDS] {
        next.set(Some(packet));
        assert!(poll_once(task.as_mut()).is_pending());
    }
    assert_eq!(producer.leds(), 7);
    assert_eq!(sends.get(), 0);
    next.set(Some(&MTU));
    assert!(poll_once(task.as_mut()).is_pending());
    assert_eq!(sends.get(), 1);
    assert!(poll_once(task.as_mut()).is_pending());
    assert_eq!(sends.get(), 1);
    next.set(Some(&CREDIT));
    assert!(poll_once(task.as_mut()).is_pending());
    assert_eq!(sends.get(), 2);
    next.set(Some(&lost));
    assert_eq!(poll_once(task.as_mut()), Poll::Ready(Ok(())));
    assert_eq!(sends.get(), 2);
    assert!(!producer.online());
    assert_eq!(producer.leds(), 0);
}
