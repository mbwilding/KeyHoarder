use super::super::{Decoder, Frame, MARKER, MAX_FRAME, OVERHEAD, RESTARTED};
use dygma_protocol::Error;

const QUIET_MS: u32 = 4;
const RESTART: Frame<'static> = Frame {
    command: RESTARTED,
    payload: &[],
};

#[derive(Default)]
pub(super) struct Bursts {
    decoder: Decoder,
    held: usize,
    since: Option<u32>,
}

impl Bursts {
    fn completes_frame(&mut self, suffix: &[u8]) -> bool {
        let start = self.decoder.len;
        let n = suffix.len().min(MAX_FRAME - start);
        self.decoder.bytes[start..start + n].copy_from_slice(&suffix[..n]);
        Frame::parse(&self.decoder.bytes[..start + n]).is_ok()
    }

    pub(super) fn receive(
        &mut self,
        bytes: &[u8],
        mut deliver: impl FnMut(Frame<'_>),
    ) -> Result<(), Error> {
        let wire = MARKER;
        let start = bytes.first() == Some(&b'D');
        if self.held == 0 && (self.decoder.len == 0 || !start) {
            return self.decoder.receive(bytes, deliver);
        }
        let mut held = core::mem::take(&mut self.held);
        self.since = None;
        if start && held < OVERHEAD && self.decoder.len == 0 {
            held = 0;
        }
        if held != 0 && !wire[held..].starts_with(bytes) {
            self.decoder.receive(&wire[..held], &mut deliver)?;
            held = 0;
        }
        // Only a fresh SPI read can begin a restart. A valid enclosing frame wins.
        if self.decoder.len != 0 && wire[held..].starts_with(bytes) {
            let end = held + bytes.len();
            if !self.completes_frame(&wire[..end]) {
                self.held = end;
                return Ok(());
            }
        }
        self.decoder.receive(&wire[..held], &mut deliver)?;
        self.decoder.receive(bytes, deliver)
    }

    #[cfg(any(
        test,
        all(feature = "shared-spi", target_arch = "arm", target_os = "none")
    ))]
    pub(super) fn discard_reply(&mut self, command: u16) {
        let bytes = &self.decoder.bytes;
        if self.decoder.len >= 4
            && bytes[..2] == *b"DS"
            && u16::from_le_bytes([bytes[2], bytes[3]]) == command | 0x8000
        {
            // A separate restart prefix can straddle the battery deadline.
            self.decoder.len = 0;
        }
    }

    pub(super) fn waiting(&self) -> bool {
        self.held == OVERHEAD
    }

    pub(super) fn settle(&mut self, now: u32, deliver: impl FnOnce(Frame<'_>)) -> Option<u32> {
        if !self.waiting() {
            return None;
        }
        let elapsed = now.wrapping_sub(*self.since.get_or_insert(now));
        if elapsed < QUIET_MS {
            return Some(QUIET_MS - elapsed);
        }
        self.held = 0;
        self.since = None;
        self.decoder.len = 0;
        deliver(RESTART);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coprocessor::spi::{Link, Transfer};

    const START: u32 = u32::MAX - 2;

    fn read(link: &mut Link, bytes: &[u8], deliver: impl FnMut(Frame<'_>)) -> Result<(), Error> {
        if link.transfer() == Transfer::Idle {
            link.data_ready();
        }
        for header in [[2, 0x85], [2, 0x85], [bytes.len() as u8 + 2, 3]] {
            link.complete(&header, |_| panic!())?;
        }
        assert_eq!(link.transfer(), Transfer::ReadBody(bytes.len()));
        link.complete(bytes, deliver)
    }

    #[test]
    fn expiry_discards_only_the_matching_battery_reply() {
        for command in [0x8021, 0x8022, 0x4021, 0x4001] {
            let mut buf = [0; MAX_FRAME];
            let frame = Frame {
                command,
                payload: &[],
            };
            let wire = frame.encode(&mut buf).unwrap();
            for cut in 4..wire.len() {
                let mut bursts = Bursts::default();
                bursts.receive(&wire[..cut], |_| panic!()).unwrap();
                bursts.discard_reply(0x21);
                let mut received = None;
                if command == 0x8021 {
                    assert_eq!(bursts.decoder.len, 0);
                    bursts
                        .receive(wire, |f| received = Some(f.command))
                        .unwrap();
                } else {
                    bursts
                        .receive(&wire[cut..], |f| received = Some(f.command))
                        .unwrap();
                }
                assert_eq!(received, Some(command));
            }
        }
    }

    fn check_split(command: u16, partial: &[u8], marker: &[u8], mask: usize, split: usize) {
        let mut bursts = Bursts::default();
        bursts.receive(partial, |_| panic!()).unwrap();
        let mut delivered = 0;
        let mut start = 0;
        for end in 1..=marker.len() {
            if end != marker.len() && mask & (1 << (end - 1)) == 0 {
                continue;
            }
            bursts
                .receive(&marker[start..end], |event| {
                    assert_eq!(event, RESTART);
                    delivered += 1;
                })
                .unwrap();
            start = end;
            if end == split {
                bursts.discard_reply(command);
            }
        }
        assert_eq!(delivered, 1, "{partial:?} split={split} mask={mask}");
        assert_eq!(bursts.settle(START, |_| panic!()), None);
        assert_eq!(bursts.decoder.len, 0);
    }

    #[test]
    fn expiry_preserves_split_restart() {
        let mut marker = [0; OVERHEAD];
        RESTART.encode(&mut marker).unwrap();
        for (command, payload) in [(0x21, &[10, 15][..]), (0x22, &[1]), (0x25, &[2])] {
            let mut buf = [0; MAX_FRAME];
            let reply = Frame {
                command: command | 0x8000,
                payload,
            }
            .encode(&mut buf)
            .unwrap();
            for cut in 4..reply.len() {
                for mask in 1..(1 << (OVERHEAD - 1)) {
                    for split in 1..OVERHEAD {
                        if mask & (1 << (split - 1)) != 0 {
                            check_split(command, &reply[..cut], &marker, mask, split);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn expiry_never_promotes_a_restart_with_a_bad_checksum() {
        let mut restart = [0; OVERHEAD];
        RESTART.encode(&mut restart).unwrap();
        restart[OVERHEAD - 1] ^= 1;
        let mut buf = [0; MAX_FRAME];
        let status = Frame {
            command: 0x8022,
            payload: &[1],
        };
        let wire = status.encode(&mut buf).unwrap();
        for split in 1..OVERHEAD {
            let mut bursts = Bursts::default();
            bursts.receive(&wire[..6], |_| panic!()).unwrap();
            bursts.receive(&restart[..split], |_| panic!()).unwrap();
            bursts.discard_reply(0x22);
            assert_eq!(
                bursts.receive(&restart[split..], |_| panic!()),
                Err(Error::InvalidCrc)
            );
            assert_eq!(bursts.settle(START, |_| panic!()), None);
            let mut received = false;
            bursts
                .receive(wire, |frame| {
                    assert_eq!(frame, status);
                    received = true;
                })
                .unwrap();
            assert!(received);
        }
    }

    #[test]
    fn interrupted_ack_preserves_following_replies_and_split_status_codes() {
        let ack = crate::coprocessor::WRITE_ACK;
        let (frame, rest) = Frame::parse(ack).unwrap();
        assert_eq!(
            (frame.command, frame.payload, rest),
            (0x8002, &[0, 0][..], &[][..])
        );
        for cut in 1..ack.len() {
            for command in [0x8001, 0x8002, 0x801f, 0x8211, 0x8022] {
                let mut buf = [0; MAX_FRAME];
                let next = Frame {
                    command,
                    payload: &[0, 0],
                };
                let wire = next.encode(&mut buf).unwrap();
                for split in 1..=wire.len() {
                    let mut link = Link::default();
                    read(&mut link, &ack[..cut], |_| panic!()).unwrap();
                    let mut count = 0;
                    for part in wire.chunks(split) {
                        read(&mut link, part, |reply| {
                            assert_eq!(reply, next);
                            count += 1;
                        })
                        .unwrap();
                    }
                    assert_eq!(count, 1);
                }
            }
            for status in [0, 1, 2, 0x44, 0x4400, 0x5344, 0x108_u16] {
                let mut buf = [0; MAX_FRAME];
                let reply = Frame {
                    command: 0x8002,
                    payload: &status.to_le_bytes(),
                };
                let bytes = reply.encode(&mut buf).unwrap();
                let mut link = Link::default();
                read(&mut link, &bytes[..cut], |_| panic!()).unwrap();
                let mut delivered = false;
                read(&mut link, &bytes[cut..], |frame| {
                    assert_eq!(frame, reply);
                    delivered = true;
                })
                .unwrap();
                assert!(delivered);
            }
        }
    }

    #[test]
    fn interrupted_marker_and_ack_share_a_read() {
        assert_eq!(Frame::parse(MARKER), Ok((RESTART, &[][..])));
        let ack = Frame {
            command: 0x8002,
            payload: &[0, 0],
        };
        for cut in 1..OVERHEAD {
            let mut bytes = [0; MAX_FRAME];
            bytes[..cut].copy_from_slice(&MARKER[..cut]);
            let len = cut + ack.encode(&mut bytes[cut..]).unwrap().len();
            for split in cut + 1..=len {
                let mut link = Link::default();
                let mut count = 0;
                for part in [&bytes[..split], &bytes[split..len]] {
                    if !part.is_empty() {
                        read(&mut link, part, |frame| {
                            assert_eq!(frame, ack);
                            count += 1;
                        })
                        .unwrap();
                    }
                }
                assert_eq!(count, 1);
                assert_eq!(link.settle(START, |_| panic!()), None);
            }
        }
    }

    #[test]
    fn short_prefix_recovery_still_rejects_damaged_frames() {
        let mut marker = [0; OVERHEAD];
        RESTART.encode(&mut marker).unwrap();
        for n in 1..=3 {
            for bit in 0..16 {
                let mut bad = marker;
                bad[OVERHEAD - 2 + bit / 8] ^= 1 << (bit % 8);
                let mut link = Link::default();
                read(&mut link, &marker[..n], |_| panic!()).unwrap();
                assert_eq!(read(&mut link, &bad, |_| panic!()), Err(Error::InvalidCrc));
                assert_eq!(link.settle(START, |_| panic!()), None);
            }
        }
        for noise in [b"XXDSxx", b"DDxxxx", b"DxxDxx"] {
            let mut link = Link::default();
            assert_eq!(
                read(&mut link, noise, |_| panic!()),
                Err(Error::InvalidDelimiter)
            );
        }
    }

    #[test]
    fn split_command_bytes_can_look_like_a_new_header() {
        for command in [0x5344, 0x4401, 0x8044, 0x8021, 0x801f, 0x8211] {
            let frame = Frame {
                command,
                payload: &[0x44; 60],
            };
            let mut buf = [0; MAX_FRAME];
            let wire = frame.encode(&mut buf).unwrap();
            for cut in 1..=3 {
                for width in 1..=wire.len() - cut {
                    let mut link = Link::default();
                    read(&mut link, &wire[..cut], |_| panic!()).unwrap();
                    let mut count = 0;
                    for part in wire[cut..].chunks(width) {
                        read(&mut link, part, |received| {
                            assert_eq!(received, frame);
                            count += 1;
                        })
                        .unwrap();
                    }
                    assert_eq!(count, 1);
                    assert_eq!(link.settle(START, |_| panic!()), None);
                }
            }
        }
    }

    #[test]
    fn abandoned_restart_preserves_next_frame() {
        let mut marker = [0; OVERHEAD];
        RESTART.encode(&mut marker).unwrap();
        for (command, payload) in [
            (0x8022, &[2][..]),
            (0x801f, &[0; 64]),
            (0x8211, &[0; 64]),
            (RESTARTED, &[]),
        ] {
            let mut buf = [0; MAX_FRAME];
            let frame = Frame { command, payload };
            let wire = frame.encode(&mut buf).unwrap();
            for expired in [true, false] {
                for n in 1..OVERHEAD {
                    for first in 1..=wire.len() {
                        let mut bursts = Bursts::default();
                        if expired {
                            bursts.receive(b"DS\x25\x80\x09\x00", |_| panic!()).unwrap();
                        }
                        bursts.receive(&marker[..n], |_| panic!()).unwrap();
                        bursts.discard_reply(0x25);
                        let mut count = 0;
                        for part in wire.chunks(first) {
                            bursts
                                .receive(part, |received| {
                                    assert_eq!(received, frame);
                                    count += 1;
                                })
                                .unwrap();
                        }
                        if !expired && command == RESTARTED {
                            assert_eq!(bursts.settle(0, |_| panic!()), Some(QUIET_MS));
                            bursts.settle(QUIET_MS, |received| {
                                assert_eq!(received, frame);
                                count += 1;
                            });
                        }
                        assert_eq!(
                            count, 1,
                            "command={command} expired={expired} n={n} first={first}"
                        );
                        assert_eq!(bursts.settle(START, |_| panic!()), None);
                    }
                }
            }
        }
    }

    fn marker(link: &mut Link, split: u8) {
        let mut buf = [0; OVERHEAD];
        let wire = RESTART.encode(&mut buf).unwrap();
        let mut start = 0;
        for i in 0..wire.len() {
            if i + 1 == wire.len() || split & (1 << i) != 0 {
                read(link, &wire[start..=i], |_| panic!()).unwrap();
                if i + 1 != wire.len() {
                    assert_eq!(link.settle(START, |_| panic!()), None);
                }
                start = i + 1;
            }
        }
        assert_eq!(link.settle(START, |_| panic!()), Some(QUIET_MS));
        assert_eq!(link.settle(0, |_| panic!()), Some(1));
        assert!(
            !link
                .send(&Frame::read_pipe(dygma_protocol::Side::Left))
                .unwrap()
        );
    }

    #[test]
    fn every_cut_and_restart_partition_recovers_once_after_silence() {
        let mut buf = [0; MAX_FRAME];
        let ack = Frame {
            command: 0x8002,
            payload: &[0, 0],
        };
        let read_reply = Frame {
            command: 0x801f,
            payload: &[0x42; 64],
        };
        for frame in [ack, read_reply] {
            let bytes = frame.encode(&mut buf).unwrap();
            for cut in 1..bytes.len() {
                for split in 0..128 {
                    let mut link = Link::default();
                    read(&mut link, &bytes[..cut], |_| panic!()).unwrap();
                    marker(&mut link, split);
                    let mut once = false;
                    assert_eq!(
                        link.settle(1, |event| {
                            assert_eq!(event, RESTART);
                            once = true;
                        }),
                        None
                    );
                    assert!(once);
                    assert_eq!(link.settle(2, |_| panic!()), None);
                    read(&mut link, bytes, |reply| {
                        assert_eq!(reply, frame);
                        once = false;
                    })
                    .unwrap();
                    assert!(!once);
                }
            }
        }
    }

    #[test]
    fn a_ready_continuation_at_the_deadline_preserves_the_outer_frame() {
        for pos in 0..=56 {
            let mut payload = [0x44; 64];
            RESTART.encode(&mut payload[pos..]).unwrap();
            let frame = Frame {
                command: 0x8211,
                payload: &payload,
            };
            let mut buf = [0; MAX_FRAME];
            let bytes = frame.encode(&mut buf).unwrap();
            for split in 0..128 {
                let mut link = Link::default();
                read(&mut link, &bytes[..6 + pos], |_| panic!()).unwrap();
                marker(&mut link, split);
                link.data_ready();
                assert_eq!(link.settle(1, |_| panic!()), None);
                let mut delivered = false;
                read(&mut link, &bytes[6 + pos + OVERHEAD..], |reply| {
                    assert_eq!(reply, frame);
                    delivered = true;
                })
                .unwrap();
                assert!(delivered);
                assert_eq!(link.settle(100, |_| panic!()), None);
            }
        }
    }

    #[test]
    fn a_checksum_ending_in_d_completes_without_a_deadline() {
        let frame = Frame {
            command: 0x801f,
            payload: &[0x70, 0x10],
        };
        let mut buf = [0; MAX_FRAME];
        let (last, prefix) = frame.encode(&mut buf).unwrap().split_last().unwrap();
        assert_eq!(*last, b'D');
        let mut link = Link::default();
        read(&mut link, prefix, |_| panic!()).unwrap();
        let mut delivered = false;
        read(&mut link, b"D", |reply| {
            assert_eq!(reply, frame);
            delivered = true;
        })
        .unwrap();
        assert!(delivered);
        assert_eq!(link.settle(START, |_| panic!()), None);
    }

    #[test]
    fn damaged_payloads_and_restart_lookalikes_never_restart_the_radio() {
        let mut payload = [0; 64];
        RESTART.encode(&mut payload[7..]).unwrap();
        let mut buf = [0; MAX_FRAME];
        let frame = Frame {
            command: 0x801f,
            payload: &payload,
        };
        frame.encode(&mut buf).unwrap();
        buf[MAX_FRAME - 1] ^= 1;
        let mut link = Link::default();
        read(&mut link, &buf[..13], |_| panic!()).unwrap();
        marker(&mut link, 0);
        assert_eq!(
            read(&mut link, &buf[21..], |_| panic!()),
            Err(Error::InvalidCrc)
        );
        for i in 0..OVERHEAD {
            let mut link = Link::default();
            read(&mut link, &buf[..13], |_| panic!()).unwrap();
            let mut bad = [0; OVERHEAD];
            RESTART.encode(&mut bad).unwrap();
            bad[i] ^= 1;
            read(&mut link, &bad, |_| panic!()).unwrap();
            assert_eq!(link.settle(100, |_| panic!()), None);
            assert_eq!(link.settle(200, |_| panic!()), None);
        }
    }
}
