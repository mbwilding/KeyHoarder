use dygma_protocol::{
    Error, MAX_PAYLOAD, MAX_RF_SIZE, Packet, Side,
    rf::{Receive::*, receive},
};

const KEYS: &[u8] = &[0x44, 0x50, 10, 4, 5, 0x12, 1, 2, 0, 0, 128];

#[test]
fn only_an_exact_queued_handover_can_skip_a_report() {
    use dygma_protocol::rf::{Handover, KeyReport};
    let rows = [1, 2, 0, 0, 128];
    let held = KeyReport::new(rows, [1, 0, 0, 0, 128]);
    let mut buffer = [0; 14];
    assert_eq!(Handover::decode(Handover::OFFER), Some(Handover::default()));
    assert_eq!(Handover::default().encode(&mut buffer), Handover::OFFER);
    for queued in [false, true] {
        let handover = Handover { held, queued };
        let bytes = handover.encode(&mut buffer);
        assert_eq!(&bytes[..4], if queued { b"DFK6" } else { b"DFK5" });
        assert_eq!(Handover::decode(bytes), Some(handover));
        assert_eq!(
            handover.reply(Some(held), Default::default()),
            if queued {
                Handover::SEEN
            } else {
                Handover::ACCEPT
            }
        );
        assert_eq!(handover.reply(None, Default::default()), Handover::ACCEPT);
        assert_eq!(
            handover.reply(Some(KeyReport::new(rows, [0; 5])), Default::default()),
            Handover::ACCEPT
        );
        for i in 0..rows.len() {
            let mut other = rows;
            other[i] ^= 1;
            assert_eq!(
                handover.reply(Some(KeyReport::new(other, [255; 5])), Default::default()),
                Handover::ACCEPT
            );
        }
        for end in 0..bytes.len() {
            assert_eq!(Handover::decode(&bytes[..end]), None);
        }
        assert_eq!(Handover::decode(&[bytes, &[0]].concat()), None);
        buffer[9] |= 2;
        assert_eq!(Handover::decode(&buffer), None);
    }
    assert_eq!(Handover::decode(b"DFH3abcde"), None);
}

#[test]
fn alternate_presses_only_tag_occupied_rows_and_never_retrigger_a_hold() {
    use dygma_protocol::rf::KeyReport;
    let mut out = [0; 10];
    for occupied in 0..32 {
        let rows = core::array::from_fn(|i| if occupied & (1 << i) != 0 { 0x81 } else { 0 });
        let first = KeyReport::new(rows, [0; 5]);
        let base = if occupied == 0 { &[][..] } else { &rows };
        assert_eq!(first.encode(&mut out), base);
        for toggles in 0..32 {
            let bits = core::array::from_fn(|i| {
                if toggles & (1 << i) != 0 {
                    rows[i] & 1
                } else {
                    0
                }
            });
            let next = KeyReport::new(rows, bits);
            let bytes = next.encode(&mut out);
            let extra = if bits == [0; 5] {
                0
            } else {
                rows.iter().filter(|&&r| r != 0).count()
            };
            assert_eq!(bytes.len(), base.len() + extra);
            assert_eq!(KeyReport::decode(bytes), Ok(next));
            assert_eq!(first.repeated(next), bits);
            assert_eq!(next.repeated(first), bits);
            assert_eq!(next.repeated(next), [0; 5]);
            assert_eq!(next.repeated(KeyReport::default()), [0; 5]);
        }
    }
    for invalid in [
        &[0; 4][..],
        &[0; 6],
        &[1, 0, 0, 0, 0, 0],
        &[1, 0, 0, 0, 0, 2],
        &[1, 0, 0, 0, 1, 1],
        &[1, 0, 0, 0, 0, 1, 1],
    ] {
        assert_eq!(KeyReport::decode(invalid), Err(Error::InvalidLength));
    }
}

#[test]
fn only_the_negotiated_format_accepts_an_empty_key_payload() {
    use dygma_protocol::rf::KeyReport;
    let mut out = [0; MAX_RF_SIZE];
    let empty = KeyReport::default();
    let mut buffer = [0; 10];
    let packet = Packet {
        command: 10,
        device: 3,
        more: false,
        payload: empty.encode(&mut buffer),
    };
    let mut frame = packet.write_rf(&mut out).unwrap().to_vec();
    assert_eq!(frame.len(), 6);
    assert_eq!(Packet::from_rf(&frame), Ok((packet, &[][..])));
    assert_eq!(packet.key_state(), Err(Error::InvalidLength));
    assert_eq!(KeyReport::decode(packet.payload), Ok(empty));
    assert_eq!(KeyReport::decode(&[0; 5]), Ok(empty));
    for len in 1..5 {
        assert_eq!(KeyReport::decode(&[0; 5][..len]), Err(Error::InvalidLength));
    }
    frame[5] ^= 1;
    assert!(Packet::from_rf(&frame).is_err());
}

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

#[test]
fn transmit_pressure_wrap_and_disconnect_preserve_stock_order() {
    use dygma_protocol::rf::{QUEUE_CAPACITY, Transmit::*, Transmitter};
    let mut tx = Transmitter::default();
    let (packet, _) = Packet::from_rf(KEYS).unwrap();
    assert_eq!(tx.enqueue(packet), Ok(false));
    tx.set_connected(true);
    assert_eq!(
        tx.enqueue(Packet {
            payload: &[0; MAX_PAYLOAD + 1],
            ..packet
        }),
        Err(Error::InvalidLength)
    );
    for cycle in 0..3 {
        for i in 0..QUEUE_CAPACITY {
            assert_eq!(
                tx.enqueue(Packet {
                    command: i as u8,
                    ..packet
                }),
                Ok(true)
            );
        }
        assert_eq!(tx.enqueue(packet), Ok(false));
        for i in 0..QUEUE_CAPACITY {
            assert_eq!(tx.transmit(KEYS.len() - 1, |_| panic!()), Blocked);
            assert_eq!(tx.queued(), QUEUE_CAPACITY - i);
            assert_eq!(
                tx.transmit(KEYS.len(), |bytes| {
                    let (sent, rest) = Packet::from_rf(bytes).unwrap();
                    assert!(rest.is_empty());
                    assert_eq!(
                        sent,
                        Packet {
                            command: i as u8,
                            ..packet
                        }
                    );
                    cycle
                }),
                Submitted(cycle)
            );
        }
        assert_eq!(tx.transmit(MAX_RF_SIZE, |_| panic!()), Idle);
    }
    tx.enqueue(packet).unwrap();
    tx.set_connected(false);
    tx.set_connected(true);
    assert_eq!(tx.transmit(MAX_RF_SIZE, |_| panic!()), Idle);
}

#[test]
fn side_routing_rewrites_each_broadcast_copy_without_changing_the_original() {
    use dygma_protocol::rf::{Incoming, incoming, outgoing};
    let (packet, _) = Packet::from_rf(KEYS).unwrap();
    let broadcast = Packet {
        device: 0,
        ..packet
    };
    assert_eq!(incoming(Side::Right, packet), Incoming::Deliver(packet));
    assert_eq!(incoming(Side::Left, packet), Incoming::Reconnect);
    assert_eq!(outgoing(Side::Left, packet), Err(Error::UnexpectedDevice));
    for side in [Side::Left, Side::Right] {
        let routed = outgoing(side, broadcast).unwrap();
        assert_eq!(routed.device, 6);
        assert_eq!(incoming(side, routed), Incoming::Reconnect);
    }
    assert_eq!(broadcast.device, 0);
}

#[test]
fn confirmed_rejection_retains_only_the_unsent_head_until_retry_or_disconnect() {
    use dygma_protocol::rf::{Transmit::*, Transmitter};
    let mut tx = Transmitter::default();
    let (packet, _) = Packet::from_rf(KEYS).unwrap();
    tx.set_connected(true);
    for command in [10, 11] {
        assert_eq!(tx.enqueue(Packet { command, ..packet }), Ok(true));
    }
    for _ in 0..2 {
        assert_eq!(
            tx.try_transmit(KEYS.len(), |bytes| {
                assert_eq!(bytes, KEYS);
                Err::<(), _>("rejected")
            }),
            Err("rejected")
        );
        assert_eq!(tx.queued(), 2);
    }
    assert_eq!(
        tx.try_transmit(KEYS.len(), |bytes| {
            assert_eq!(bytes, KEYS);
            Ok::<_, ()>(())
        }),
        Ok(Submitted(()))
    );
    assert_eq!(tx.queued(), 1);
    assert_eq!(
        tx.try_transmit(KEYS.len(), |bytes| {
            assert_eq!(Packet::from_rf(bytes).unwrap().0.command, 11);
            Err::<(), _>(())
        }),
        Err(())
    );
    tx.set_connected(false);
    tx.set_connected(true);
    assert_eq!(tx.queued(), 0);
}

#[test]
fn cancelling_a_blocked_head_never_skips_or_reorders_a_wrapped_tail() {
    use dygma_protocol::rf::{QUEUE_CAPACITY, Transmit, Transmitter};
    let mut tx = Transmitter::default();
    tx.set_connected(true);
    let (packet, _) = Packet::from_rf(KEYS).unwrap();
    for _ in 0..QUEUE_CAPACITY {
        assert!(!tx.cancel_front_if(|_| panic!()));
        for command in 0..QUEUE_CAPACITY as u8 {
            assert_eq!(tx.enqueue(Packet { command, ..packet }), Ok(true));
        }
        assert_eq!(tx.transmit(0, |_| panic!()), Transmit::Blocked);
        assert!(!tx.cancel_front_if(|p| p.command == 1));
        assert!(tx.cancel_front_if(|p| p.command == 0));
        assert_eq!(
            tx.enqueue(Packet {
                command: 255,
                ..packet
            }),
            Ok(true)
        );
        for command in (1..QUEUE_CAPACITY as u8).chain([255]) {
            assert_eq!(
                tx.transmit(MAX_RF_SIZE, |bytes| Packet::from_rf(bytes)
                    .unwrap()
                    .0
                    .command),
                Transmit::Submitted(command)
            );
        }
    }
}

#[test]
fn queued_decoded_frames_preserve_all_lengths_flags_and_wire_checksums() {
    use dygma_protocol::{OwnedPacket, SLOT_SIZE};
    assert_eq!(size_of::<OwnedPacket>(), SLOT_SIZE - 1);
    let payload = core::array::from_fn::<_, { MAX_PAYLOAD + 1 }, _>(|i| i as u8);
    for len in 0..=MAX_PAYLOAD + 1 {
        for more in [false, true] {
            for device in [3, 4] {
                let p = Packet {
                    device,
                    command: 10,
                    more,
                    payload: &payload[..len],
                };
                if len > MAX_PAYLOAD {
                    assert_eq!(OwnedPacket::try_from(p), Err(Error::InvalidLength));
                    continue;
                }
                let mut buf = [0; MAX_RF_SIZE];
                let bytes = p.write_rf(&mut buf).unwrap();
                for split in 0..=bytes.len() {
                    let (a, b) = bytes.split_at(split);
                    let mut pending = None;
                    assert_eq!(
                        receive(a, b, 127, |decoded| {
                            pending = Some(OwnedPacket::try_from(decoded).unwrap());
                            true
                        }),
                        Accepted(bytes.len())
                    );
                    let stored = pending.unwrap();
                    assert_eq!(stored.packet(), p);
                    assert_eq!(
                        stored.packet().write_rf(&mut [0; MAX_RF_SIZE]).unwrap(),
                        bytes
                    );
                }
                let mut corrupted = bytes.to_vec();
                corrupted[5] ^= 1;
                assert_eq!(
                    receive(&corrupted, &[], 127, |_| panic!()),
                    Discard(Error::InvalidCrc)
                );
            }
        }
    }
}

#[test]
fn idle_status_requires_a_matching_version_and_session() {
    use dygma_protocol::rf::{Handover, Session};
    let mut session = Session::default();
    for old in [b"DFK1", b"DFK2", b"DFK3"] {
        assert!(Handover::decode(old).is_none());
    }
    for old in [&[][..], &[2], &[3], &[64, 0], &[128]] {
        assert!(Session::confirmation(old).is_none());
    }
    for _ in 0..32 {
        let ack = Handover::default().reply(None, session);
        assert_eq!(Session::confirmation(&ack), Some((session, false)));
        for status in 0..=255 {
            let encoded = session.idle_status(status);
            assert_eq!(encoded.is_some(), matches!(status, 0..=3 | 255));
            if let Some(bytes) = encoded {
                assert_eq!(session.read_idle(&bytes), Some(status));
                assert_eq!(session.next().read_idle(&bytes), None);
                assert_eq!(session.read_idle(&[bytes[0] | 7]), None);
                assert_eq!(session.read_idle(&[bytes[0], 0]), None);
            }
        }
        session = session.next();
    }
    assert_eq!(session, Session::default());
}
