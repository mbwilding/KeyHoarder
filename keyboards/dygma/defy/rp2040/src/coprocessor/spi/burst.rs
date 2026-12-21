use super::super::{Decoder, Frame, MAX_FRAME, OVERHEAD, RESTARTED};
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
        if self.decoder.len == 0
            || (self.held == 0 && (bytes.len() > OVERHEAD || bytes.first() != Some(&b'D')))
        {
            return self.decoder.receive(bytes, deliver);
        }
        let mut wire = [0; OVERHEAD];
        RESTART.encode(&mut wire)?;
        let mut held = core::mem::take(&mut self.held);
        self.since = None;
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
