#![cfg(feature = "half-capture")]
#[path = "capture/pairing.rs"]
mod pairing;
#[cfg(feature = "half-recovery")]
#[path = "capture/recovery.rs"]
mod recovery;
use defy_half_loader::{
    backup::{self, CHUNK, Request, SIZE, protocol::*},
    receiver::{self, Transfer},
    survey::{self, Fault, Operation, ResetLines},
};
use dygma_neuron_wireless::capture;
use embassy_usb::driver::Event;
use std::{
    cell::Cell,
    future::poll_fn,
    io::{self, Read, Write},
    pin::pin,
    task::{Context, Poll, Waker},
};
use usb_sim::{Io, MockDriver};

struct Cdc<'a> {
    io: &'a Io,
    pump: &'a mut dyn FnMut() -> bool,
    pending: Vec<u8>,
}

impl Write for Cdc<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if !self.io.pullup() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let n = data.len().min(64);
        self.io.send(1, &data[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Read for Cdc<'_> {
    fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
        if self.pending.is_empty() {
            // Reading a scanner takes one poll per block.
            for _ in 0..200 {
                if (self.pump)() {
                    return Ok(0);
                }
                if let Some(packet) = self.io.recv(0x82) {
                    self.pending = packet;
                    break;
                }
            }
            assert!(!self.pending.is_empty(), "missing capture packet");
        }
        let n = self.pending.len().min(data.len()).min(17);
        data[..n].copy_from_slice(&self.pending[..n]);
        self.pending.drain(..n);
        Ok(n)
    }
}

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
    trial: Trial,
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
            Operation::ReadSeal(out) => {
                out.copy_from_slice(&self.bytes[..28]);
                if self.trial == Trial::BadRightSeal && addr == 0x5b {
                    out[0] ^= 1;
                }
            }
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
        if self.trial == Trial::Transfer
            || (self.trial == Trial::LastRead && self.blocks + 1 == 2 * SIZE / CHUNK)
        {
            return Err(Fault::Timeout);
        }
        let at = self.blocks * CHUNK % SIZE;
        assert_eq!(req.address(), 0x5a + (self.blocks * CHUNK / SIZE) as u8);
        assert_eq!(req.region()[..4], (0x5000 + at as u32).to_le_bytes());
        out.copy_from_slice(&self.bytes[at..at + CHUNK]);
        if (self.trial == Trial::CorruptLeft && self.blocks == 1)
            || (self.trial == Trial::CorruptRight && self.blocks + 1 == 2 * SIZE / CHUNK)
        {
            out[CHUNK - 1] ^= 1;
        }
        self.blocks += 1;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Trial {
    Success,
    BadRightSeal,
    CorruptLeft,
    CorruptRight,
    LastRead,
    BadHello,
    BadSurvey,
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
        trial,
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
            #[cfg(feature = "keyhoarder-survey")]
            0x12345678,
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
        if matches!(
            trial,
            Trial::Success
                | Trial::BadRightSeal
                | Trial::CorruptLeft
                | Trial::CorruptRight
                | Trial::LastRead
        ) {
            io.limit_in(0x82, 1);
            let mut port = Cdc {
                io: &io,
                pump: &mut pump,
                pending: Vec::new(),
            };
            let mut buffers = [vec![0; SIZE], vec![0; SIZE]];
            let result = receiver::receive(
                &bytes[..SIZE - CHUNK],
                buffers.each_mut().map(Vec::as_mut_slice),
                |op| match op {
                    Transfer::Write(bytes) => port.write_all(bytes),
                    Transfer::Read(bytes) => port.read_exact(bytes),
                },
            );
            if trial == Trial::Success {
                result.unwrap();
                let [left, right] = buffers;
                assert_eq!(left, bytes);
                assert_eq!(right, bytes);
            } else {
                let expected = match trial {
                    Trial::BadRightSeal => "Right loader",
                    Trial::CorruptLeft => "Left capture",
                    Trial::CorruptRight => "Right capture",
                    Trial::LastRead => "Right block 863",
                    _ => unreachable!(),
                };
                let message = result.unwrap_err().to_string();
                assert!(message.contains(expected), "{message}");
            }
        } else if trial == Trial::Idle {
            expired.set(10000);
        } else if trial == Trial::BadSurvey {
            io.send(1, &HELLO);
            assert!(!pump());
            assert_eq!(io.recv(0x82).unwrap(), READY);
            io.send(1, &SURVEY[..7]);
        } else if trial == Trial::BadHello {
            io.send(1, b"nonsense");
        } else {
            io.send(1, &HELLO);
            assert!(!pump());
            assert_eq!(io.recv(0x82).unwrap(), READY);
            io.send(1, &START[0]);
            if trial != Trial::Stuck {
                assert!(!pump());
                assert_eq!(io.recv(0x82).unwrap(), START[0]);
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
                    _ => unreachable!(),
                }
            }
        }
        if io.pullup() {
            assert!(pump());
        }
        assert!(!io.pullup());
    }
    assert!(lines.high);
    let (resets, blocks) = match trial {
        Trial::Success | Trial::CorruptRight => (4, 2 * SIZE / CHUNK),
        Trial::LastRead => (4, 2 * SIZE / CHUNK - 1),
        Trial::BadRightSeal => (4, SIZE / CHUNK),
        Trial::CorruptLeft => (2, SIZE / CHUNK),
        Trial::Idle | Trial::BadHello | Trial::BadSurvey | Trial::Stuck => (0, 0),
        Trial::Backpressure => (2, 1),
        _ => (2, 0),
    };
    assert_eq!((lines.pulses, bus.blocks), (resets, blocks));
}

fn stock_seal() -> [u8; 28] {
    let mut seal = [0; 28];
    for (dst, word) in seal
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip([1u32, 28, 0xac961a9c, 0x6000, 216804, 0x16736873, 0x01000000])
    {
        dst.copy_from_slice(&word.to_le_bytes());
    }
    seal
}

#[test]
fn abort_invalid_frames_and_timeouts_release_the_loaders() {
    let mut data = vec![0; SIZE];
    data[..28].copy_from_slice(&stock_seal());
    for trial in [
        Trial::Idle,
        Trial::BadHello,
        Trial::BadSurvey,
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
    for trial in [
        Trial::Success,
        Trial::BadRightSeal,
        Trial::CorruptLeft,
        Trial::CorruptRight,
        Trial::LastRead,
    ] {
        run(trial, &data);
    }
}
