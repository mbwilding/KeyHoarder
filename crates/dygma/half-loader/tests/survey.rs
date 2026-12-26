use dygma_half_loader::survey::{Fault, Operation, RECORD, Snapshot, Transport, pair};
use settings_store::crc32;

#[derive(Default)]
struct Sim {
    count: usize,
    fail: Option<(usize, Fault)>,
    bad_layout: bool,
    published: bool,
}

impl Transport for Sim {
    fn transact(&mut self, address: u8, op: Operation<'_>) -> Result<(), Fault> {
        self.count += 1;
        assert!(matches!(address, 0x5a | 0x5b));
        if let Some((at, error)) = self.fail
            && at == self.count
        {
            return Err(error);
        }
        match op {
            Operation::ReadInfo(out) => {
                let values = if self.published {
                    PUBLISHED
                } else {
                    [
                        u32::from(address),
                        2,
                        3,
                        4,
                        0x5000,
                        0x5000,
                        0x6000,
                        0x40000,
                        4096,
                        256,
                        256,
                    ]
                };
                for (dst, v) in out.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    *dst = v.to_le_bytes();
                }
                if self.bad_layout {
                    out[20] = 1;
                }
            }
            Operation::ReadSeal(out) => {
                out[0] = 1;
                out[4] = 28;
                out[13] = 0x60;
                out[17] = 4;
                let sum = crc32(out);
                out[8..12].copy_from_slice(&sum.to_le_bytes());
            }
            _ => assert!(matches!(
                op.command().unwrap(),
                b"B" | b"I" | b"R" | [0, 0x50, 0, 0, 28, 0, 0, 0]
            )),
        }
        Ok(())
    }
}

#[test]
fn both_seals_round_trip_and_damage_is_visible() {
    let mut sim = Sim::default();
    for (mut record, device) in pair(&mut sim).into_iter().zip([0x5a, 0x5b]) {
        assert_eq!(record.info[0], device);
        assert_eq!(record.program(), Some((0, 1024, 0)));
        let mut bytes = [0; RECORD];
        record.encode(&mut bytes);
        assert_eq!(Snapshot::decode(&bytes), Some(record.clone()));
        assert!(Snapshot::decode(&bytes[1..]).is_none());
        bytes[1] = 0xfe;
        assert!(Snapshot::decode(&bytes).is_none());
        record.seal[16] ^= 1;
        assert!(record.program().is_none());
    }
    assert_eq!(sim.count, 12);
}

#[test]
fn no_more_bus_access_after_any_timeout() {
    for stop in 1..=12 {
        let mut sim = Sim {
            fail: Some((stop, Fault::Timeout)),
            ..Sim::default()
        };
        let results = pair(&mut sim);
        assert_eq!(sim.count, stop);
        let failed = &results[(stop - 1) / 6];
        assert_eq!(failed.fault, Some(Fault::Timeout));
        assert_eq!(usize::from(failed.stage), (stop - 1) % 6 + 1);
        assert!(failed.program().is_none());
        if stop <= 6 {
            assert_eq!(results[1].stage, 0);
        }
    }
}

#[test]
fn a_missing_half_does_not_hide_its_peer() {
    let mut sim = Sim {
        fail: Some((1, Fault::Address)),
        ..Sim::default()
    };
    let [left, right] = pair(&mut sim);
    assert_eq!(left.fault, Some(Fault::Address));
    assert_eq!(right.info[0], 0x5b);
    assert_eq!(sim.count, 7);
}

const PUBLISHED: [u32; 11] = [
    0x4b534352, 1, 1, 0x01000000, 0x5000, 0x5000, 0x5100, 0x1fb000, 4096, 256, 1024,
];

#[test]
fn published_loader_reads_the_seal_at_the_validation_address() {
    let mut sim = Sim {
        published: true,
        ..Sim::default()
    };
    for record in pair(&mut sim) {
        assert_eq!(record.info, PUBLISHED);
        assert_eq!(record.fault, None);
        assert!(record.program().is_some());
    }
    assert_eq!(sim.count, 12);
}

#[test]
fn unexpected_geometry_keeps_the_info_and_skips_the_read() {
    let mut sim = Sim {
        bad_layout: true,
        ..Sim::default()
    };
    for record in pair(&mut sim) {
        assert_eq!(record.fault, Some(Fault::Layout));
        assert_eq!(record.info[5], 0x5001);
        assert_eq!(record.seal, [0; 28]);
    }
    assert_eq!(sim.count, 6);
}

#[test]
fn resets_only_when_ready_and_releases_after_errors() {
    use dygma_half_loader::survey::{ResetLines, at_boot};
    use std::cell::RefCell;
    struct Pins<'a> {
        trace: &'a RefCell<Vec<u64>>,
        fail_at: usize,
        released: usize,
    }
    impl ResetLines for Pins<'_> {
        fn both_high(&self) -> bool {
            self.released != self.fail_at
        }
        fn pull_low(&mut self) {
            self.trace.borrow_mut().push(0);
        }
        fn release(&mut self) {
            self.released += 1;
            self.trace.borrow_mut().push(1);
        }
    }
    for fail_at in 0..=3 {
        let trace = RefCell::new(Vec::new());
        let mut lines = Pins {
            trace: &trace,
            fail_at,
            released: 0,
        };
        let mut sim = Sim {
            fail: Some((2, Fault::Timeout)),
            ..Sim::default()
        };
        let report = embassy_futures::block_on(at_boot(
            &mut lines,
            async |ms| trace.borrow_mut().push(ms),
            || {
                trace.borrow_mut().push(2);
                pair(&mut sim)
            },
        ));
        let record = Snapshot::decode(&report[..RECORD]).unwrap();
        assert_eq!(
            record.fault,
            Some(if fail_at <= 2 {
                Fault::ResetLow
            } else {
                Fault::Timeout
            })
        );
        let expected: &[u64] = match fail_at {
            0 => &[],
            1 => &[0, 10, 1, 50],
            _ => &[0, 10, 1, 50, 2, 0, 10, 1, 50],
        };
        assert_eq!(trace.into_inner(), expected);
    }
}
