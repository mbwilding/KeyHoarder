#![cfg(feature = "half-capture")]
use defy_half_loader::{
    backup::{self, CHUNK, Request, SIZE, protocol::*},
    survey::{self, Fault, Operation, ResetLines},
};
use dygma_neuron_wireless::capture;
use embassy_usb::driver::Event;
use std::{
    cell::Cell,
    future::poll_fn,
    pin::pin,
    task::{Context, Poll, Waker},
};
use usb_sim::MockDriver;

struct Lines {
    pulses: usize,
    high: bool,
    stuck: bool,
}

impl ResetLines for Lines {
    fn both_high(&self) -> bool {
        self.high && !self.stuck
    }
    fn pull_low(&mut self) {
        assert!(self.high);
        self.high = false;
    }
    fn release(&mut self) {
        self.high = true;
        self.pulses += 1;
    }
}

struct Bus<'a> {
    blocks: usize,
    failure: bool,
    bytes: &'a [u8],
}
impl survey::Transport for Bus<'_> {
    fn transact(&mut self, addr: u8, op: Operation<'_>) -> Result<(), Fault> {
        assert_eq!(addr, 0x5a + (self.blocks / (SIZE / CHUNK)) as u8);
        match op {
            Operation::ReadInfo(out) => {
                let fields = [
                    0x4b534352u32,
                    1,
                    1,
                    0x01000000,
                    0x5000,
                    0x5000,
                    0x5100,
                    0x1fb000,
                    4096,
                    256,
                    1024,
                ];
                for (dst, value) in out.as_chunks_mut::<4>().0.iter_mut().zip(fields) {
                    dst.copy_from_slice(&value.to_le_bytes());
                }
            }
            Operation::ReadSeal(out) => out.copy_from_slice(&self.bytes[..28]),
            _ => assert!(matches!(
                op.command().unwrap(),
                b"B" | b"I" | b"R" | [0, 80, 0, 0, 28, 0, 0, 0]
            )),
        }
        Ok(())
    }
}

impl backup::Transport for Bus<'_> {
    fn read_block(&mut self, req: Request, out: &mut [u8; CHUNK]) -> Result<(), Fault> {
        if self.failure {
            return Err(Fault::Timeout);
        }
        let at = self.blocks * CHUNK % SIZE;
        assert_eq!(req.address(), 0x5a + (self.blocks * CHUNK / SIZE) as u8);
        assert_eq!(req.region()[..4], (0x5000 + at as u32).to_le_bytes());
        out.copy_from_slice(&self.bytes[at..at + CHUNK]);
        self.blocks += 1;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Trial {
    Success,
    BadHello,
    Abort,
    Short,
    WrongIndex,
    WrongSide,
    Timeout,
    Reset,
    Transfer,
    Idle,
    Stuck,
    Backpressure,
}

fn run(trial: Trial, bytes: &[u8]) {
    let mut lines = Lines {
        pulses: 0,
        high: true,
        stuck: trial == Trial::Stuck,
    };
    let mut bus = Bus {
        blocks: 0,
        failure: trial == Trial::Transfer,
        bytes,
    };
    let expired = Cell::new(0u64);
    let sleep = async |ms| {
        if ms > 50 {
            poll_fn(|_| {
                if expired.get() == ms {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            })
            .await
        }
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
            sleep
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
        assert_eq!(io.control(), Some(Ok(vec![])));
        assert_eq!(io.control(), Some(Ok(vec![])));
        if trial == Trial::Idle {
            expired.set(10000);
        } else if trial == Trial::BadHello {
            io.send(1, b"nonsense");
        } else {
            io.send(1, &HELLO);
            assert!(!pump());
            assert_eq!(io.recv(0x82).unwrap(), READY);
            for (side, start) in START.into_iter().enumerate() {
                io.send(1, &start);
                if trial == Trial::Stuck {
                    break;
                }
                assert!(!pump());
                assert_eq!(io.recv(0x82).unwrap(), start);
                match trial {
                    Trial::Abort => io.send(1, &STOP),
                    Trial::Short => io.send(1, &block(0, 0)[..7]),
                    Trial::WrongIndex => io.send(1, &block(0, 1)),
                    Trial::WrongSide => io.send(1, &block(1, 0)),
                    Trial::Timeout => expired.set(2000),
                    Trial::Reset => io.event(Event::Reset),
                    Trial::Transfer => io.send(1, &block(0, 0)),
                    Trial::Backpressure => {
                        io.limit_in(0x82, 0);
                        io.send(1, &block(0, 0));
                        assert!(!pump());
                        expired.set(90000);
                    }
                    Trial::Success => {
                        let mut result = Vec::new();
                        for index in 0..SIZE / CHUNK {
                            let command = block(side, index);
                            io.send(1, &command);
                            assert!(!pump());
                            for _ in 0..4 {
                                result.extend(io.recv(0x82).unwrap());
                            }
                            assert_eq!(io.recv(0x82).unwrap(), command);
                        }
                        assert_eq!(result, bytes);
                        continue;
                    }
                    _ => unreachable!(),
                }
                break;
            }
            if trial == Trial::Success {
                assert_eq!(io.recv(0x82).unwrap(), END);
                io.send(1, &STOP);
            }
        }
        assert!(pump());
        assert!(!io.pullup());
    }
    assert!(lines.high);
    let (resets, blocks) = match trial {
        Trial::Success => (4, 2 * SIZE / CHUNK),
        Trial::Idle | Trial::BadHello | Trial::Stuck => (0, 0),
        Trial::Backpressure => (2, 1),
        _ => (2, 0),
    };
    assert_eq!((lines.pulses, bus.blocks), (resets, blocks));
}

#[test]
fn abort_invalid_frames_and_timeouts_release_the_loaders() {
    let mut data = vec![0; SIZE];
    for (dst, word) in data[..28]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip([1u32, 28, 0xac961a9c, 0x6000, 216804, 0x16736873, 0x01000000])
    {
        dst.copy_from_slice(&word.to_le_bytes());
    }
    for trial in [
        Trial::Idle,
        Trial::BadHello,
        Trial::Stuck,
        Trial::Abort,
        Trial::Short,
        Trial::WrongIndex,
        Trial::WrongSide,
        Trial::Timeout,
        Trial::Reset,
        Trial::Transfer,
        Trial::Backpressure,
    ] {
        run(trial, &data);
    }
}

#[test]
#[ignore = "requires the stock 2.6.0 package"]
fn both_stock_applications_over_cdc() {
    let mut data = std::fs::read(
        "../../../../official/Firmware-release/Defy/Wireless Neuron/2.6.0/keyscanner.bin",
    )
    .unwrap();
    data.resize(SIZE, 255);
    run(Trial::Success, &data)
}
