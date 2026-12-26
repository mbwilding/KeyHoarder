use super::*;
use dygma_half_loader::backup::pairing::Pairing;

#[derive(Clone, Copy)]
enum Failure {
    Info(usize),
    Seal,
    Short,
    Timeout,
    Different,
}

struct Survey {
    addresses: [u32; 2],
    occupied: Option<usize>,
    fail: Option<(usize, Failure)>,
    reads: usize,
}

impl survey::Transport for Survey {
    fn transact(&mut self, addr: u8, op: Operation<'_>) -> Result<(), Fault> {
        #[cfg(not(feature = "keyhoarder-survey"))]
        let seal = stock_seal();
        #[cfg(feature = "keyhoarder-survey")]
        let seal = [
            1, 0, 0, 0, 28, 0, 0, 0, 0xea, 0x9c, 0x92, 0x25, 0, 0x60, 0, 0, 0, 0x2e, 0, 0, 0x85,
            0x4c, 0xc8, 0x57, 0, 0, 1, 0,
        ];
        let mut bus = Bus {
            blocks: self.reads / 32 * (SIZE / CHUNK),
            trial: Trial::Success,
            bytes: &seal,
        };
        match (op, self.fail) {
            (Operation::ReadInfo(out), failure) => {
                bus.transact(addr, Operation::ReadInfo(out))?;
                out[12..16].copy_from_slice(&seal[24..28]);
                if let Some((at, Failure::Info(i))) = failure
                    && self.reads == at
                {
                    out[i * 4] ^= 1;
                }
                Ok(())
            }
            (Operation::ReadSeal(out), Some((at, Failure::Seal))) if self.reads == at => {
                bus.transact(addr, Operation::ReadSeal(out))?;
                out[27] ^= 1;
                Ok(())
            }
            (op, _) => bus.transact(addr, op),
        }
    }
}

impl backup::Transport for Survey {
    fn read_block(&mut self, req: Request, out: &mut [u8; CHUNK]) -> Result<(), Fault> {
        let hand = self.reads / 32;
        let offset = self.reads % 32 / 2 * CHUNK;
        assert_eq!(req.address(), 0x5a + hand as u8);
        assert_eq!(req.region()[..4], (0x1ff000 + offset as u32).to_le_bytes());
        assert_eq!(req.region()[4..], 256u32.to_le_bytes());
        let call = self.reads;
        self.reads += 1;
        let mut page = [255; CHUNK];
        if offset == 0 {
            page[..4].copy_from_slice(&self.addresses[hand].to_le_bytes());
        }
        if let Some(at) = self.occupied
            && hand == 1
            && (offset..offset + CHUNK).contains(&at)
        {
            page[at - offset] = 0;
        }
        if let Some((at, failure)) = self.fail
            && call == at
        {
            match failure {
                Failure::Short => {
                    out[..255].copy_from_slice(&page[..255]);
                    return Err(Fault::Transfer);
                }
                Failure::Timeout => return Err(Fault::Timeout),
                Failure::Different => page[255] ^= 1,
                _ => panic!("read after failed preflight"),
            }
        }
        *out = page;
        Ok(())
    }
}

impl Survey {
    fn run(&mut self, pulses: usize) -> Result<[Pairing; 2], Fault> {
        let mut lines = Lines {
            high: true,
            pulses: 0,
            stuck: pulses == 0,
        };
        let result =
            embassy_futures::block_on(capture::inspect_pairing(&mut lines, self, &async |ms| {
                assert!(matches!(ms, 10 | 50));
            }));
        assert!(lines.high);
        assert_eq!(lines.pulses, pulses);
        result
    }
}

#[test]
fn reports_only_presence_agreement_and_unused_space() {
    for addresses in [[0, u32::MAX], [0, 1], [1, 2], [1, 1]] {
        for occupied in [None, Some(4), Some(255), Some(256), Some(4095)] {
            let mut bus = Survey {
                addresses,
                occupied,
                fail: None,
                reads: 0,
            };
            let [left, right] = bus.run(4).unwrap();
            assert_eq!(bus.reads, 64);
            assert_eq!(left.has_address(), addresses[0] == 1);
            assert_eq!(right.has_address(), addresses[1] != u32::MAX);
            assert_eq!(left.matches(&right), addresses == [1, 1]);
            assert!(left.blank_tail);
            assert_eq!(right.blank_tail, occupied.is_none());
        }
    }
}

#[test]
fn fails_closed_on_each_half_and_releases_after_the_last_read() {
    let mut bus = Survey {
        addresses: [1, 1],
        occupied: None,
        fail: None,
        reads: 0,
    };
    assert_eq!(bus.run(0).err(), Some(Fault::ResetLow));
    for at in [0, 32] {
        for failure in (0..11).map(Failure::Info).chain([Failure::Seal]) {
            bus.reads = 0;
            bus.fail = Some((at, failure));
            assert_eq!(bus.run(2 + at / 16).err(), Some(Fault::Layout));
            assert_eq!(bus.reads, at);
        }
    }
    for at in 0..64 {
        for (failure, expected) in [
            (Failure::Short, Fault::Transfer),
            (Failure::Timeout, Fault::Timeout),
            (Failure::Different, Fault::Data),
        ] {
            bus.reads = 0;
            bus.fail = Some((at, failure));
            assert_eq!(bus.run(if at < 32 { 2 } else { 4 }).err(), Some(expected));
            assert_eq!(
                bus.reads,
                at + 1 + usize::from(matches!(failure, Failure::Different) && at % 2 == 0)
            );
        }
    }
}

#[test]
fn desktop_survey_over_usb_returns_only_a_checked_summary() {
    use backup::pairing::Report;
    for failure in [
        None,
        Some((63, Failure::Different)),
        Some((0, Failure::Short)),
    ] {
        let mut bus = Survey {
            addresses: [0x12345678; 2],
            occupied: Some(4095),
            fail: failure,
            reads: 0,
        };
        let mut lines = Lines {
            high: true,
            pulses: 0,
            stuck: false,
        };
        let driver = MockDriver::default();
        let io = driver.io();
        {
            let mut buffers = Default::default();
            let mut task = pin!(capture::run(
                &mut buffers,
                driver,
                &mut lines,
                &mut bus,
                #[cfg(feature = "keyhoarder-survey")]
                0x12345678,
                async |ms| {
                    if ms > 50 {
                        core::future::pending::<()>().await;
                    }
                }
            ));
            let mut pump = || {
                for _ in 0..8 {
                    if task
                        .as_mut()
                        .poll(&mut Context::from_waker(Waker::noop()))
                        .is_ready()
                    {
                        return true;
                    }
                }
                false
            };
            io.set_vbus(true);
            assert!(!pump());
            io.event(Event::Reset);
            io.setup([0, 5, 1, 0, 0, 0, 0, 0], &[]);
            io.setup([0, 9, 1, 0, 0, 0, 0, 0], &[]);
            assert!(!pump());
            let mut port = Cdc {
                io: &io,
                pump: &mut pump,
                pending: Vec::new(),
            };
            let result = receiver::survey(|op| match op {
                Transfer::Write(bytes) => port.write_all(bytes),
                Transfer::Read(bytes) => port.read_exact(bytes),
            });
            assert!(port.pending.is_empty());
            if failure.is_none() {
                assert_eq!(
                    result.unwrap(),
                    Report {
                        present: [true, true],
                        blank_tail: [true, false],
                        same_address: true,
                        gateway_matches: cfg!(feature = "keyhoarder-survey").then_some([true; 2]),
                    }
                );
                assert!(pump());
            } else {
                assert!(result.is_err());
            }
            assert!(!io.pullup());
        }
        assert!(lines.high);
        assert_eq!(
            (lines.pulses, bus.reads),
            if matches!(failure, Some((0, _))) {
                (2, 1)
            } else {
                (4, 64)
            }
        );
    }
}

#[test]
fn reject_damaged_and_contradictory_summaries() {
    use backup::pairing::Report;
    let frame = *b"DFYRF\x01\x1f\xe0";
    assert!(Report::decode(frame).is_some());
    for bit in 0..64 {
        let mut damaged = frame;
        damaged[bit / 8] ^= 1 << (bit % 8);
        assert!(Report::decode(damaged).is_none());
    }
    for flags in [16, 17, 18, 32, 255] {
        let mut invalid = frame;
        invalid[6..].copy_from_slice(&[flags, !flags]);
        assert!(Report::decode(invalid).is_none());
    }
}
