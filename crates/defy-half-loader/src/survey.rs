use crate::{SEAL, address, layout_matches};
use dygma_protocol::Side;

pub const INFO: usize = 44;
pub const RECORD: usize = 2 + INFO + SEAL;
pub const SIZE: usize = RECORD * 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Fault {
    Address = 1,
    Data,
    Timeout,
    Transfer,
    Layout,
    ResetLow,
}

pub enum Operation<'a> {
    Begin,
    Info,
    ReadInfo(&'a mut [u8; INFO]),
    Read,
    Region,
    ReadSeal(&'a mut [u8; SEAL]),
}

impl Operation<'_> {
    pub fn command(&self) -> Option<&'static [u8]> {
        const REGION: [u8; 8] = crate::region(crate::BASE, SEAL);
        Some(match self {
            Self::Begin => b"B",
            Self::Info => b"I",
            Self::Read => b"R",
            Self::Region => &REGION,
            Self::ReadInfo(_) | Self::ReadSeal(_) => return None,
        })
    }
}

pub trait Transport {
    fn transact(&mut self, address: u8, op: Operation<'_>) -> Result<(), Fault>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub stage: u8,
    pub fault: Option<Fault>,
    pub info: [u32; 11],
    pub seal: [u8; SEAL],
}

impl Snapshot {
    pub fn encode(&self, out: &mut [u8; RECORD]) {
        out[0] = self.stage;
        out[1] = self.fault.map_or(0, |e| e as u8);
        for (dst, value) in out[2..2 + INFO]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.info)
        {
            *dst = value.to_le_bytes();
        }
        out[2 + INFO..].copy_from_slice(&self.seal);
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let bytes: &[u8; RECORD] = bytes.try_into().ok()?;
        let stage = bytes[0];
        let fault = match bytes[1] {
            0 if stage == 6 => None,
            1 => Some(Fault::Address),
            2 => Some(Fault::Data),
            3 => Some(Fault::Timeout),
            4 => Some(Fault::Transfer),
            5 if stage == 3 => Some(Fault::Layout),
            6 => Some(Fault::ResetLow),
            _ => return None,
        };
        if stage > 6 {
            return None;
        }
        let info = core::array::from_fn(|i| crate::word(bytes, 2 + i * 4));
        let seal = bytes[2 + INFO..].try_into().ok()?;
        Some(Self {
            stage,
            fault,
            info,
            seal,
        })
    }

    pub fn program(&self) -> Option<(u32, u32, u32)> {
        let mut seal = self.seal;
        let expected = crate::word(&seal, 8);
        seal[8..12].fill(0);
        if self.stage != 6
            || self.fault.is_some()
            || crate::word(&seal, 0) != 1
            || crate::word(&seal, 4) != SEAL as u32
            || settings_store::crc32(&seal) != expected
            || crate::word(&seal, 12) != crate::PROGRAM
        {
            return None;
        }
        Some((
            crate::word(&seal, 24),
            crate::word(&seal, 16),
            crate::word(&seal, 20),
        ))
    }

    fn collect(&mut self, transport: &mut impl Transport, side: Side) -> Result<(), Fault> {
        let mut data = [0; INFO];
        let addr = address(side);
        self.stage = 1;
        transport.transact(addr, Operation::Begin)?;
        self.stage = 2;
        transport.transact(addr, Operation::Info)?;
        self.stage = 3;
        transport.transact(addr, Operation::ReadInfo(&mut data))?;
        self.info = core::array::from_fn(|i| crate::word(&data, i * 4));
        if !layout_matches(&data) {
            return Err(Fault::Layout);
        }
        self.stage = 4;
        transport.transact(addr, Operation::Read)?;
        self.stage = 5;
        transport.transact(addr, Operation::Region)?;
        self.stage = 6;
        transport.transact(addr, Operation::ReadSeal(&mut self.seal))?;
        Ok(())
    }
}

pub fn inspect(transport: &mut impl Transport, side: Side) -> Snapshot {
    let mut result = Snapshot::default();
    result.fault = result.collect(transport, side).err();
    result
}

pub fn pair(transport: &mut impl Transport) -> [Snapshot; 2] {
    let left = inspect(transport, Side::Left);
    let right = match left.fault {
        None | Some(Fault::Address | Fault::Layout) => inspect(transport, Side::Right),
        Some(fault) => Snapshot {
            fault: Some(fault),
            ..Snapshot::default()
        },
    };
    [left, right]
}

pub trait ResetLines {
    fn both_high(&self) -> bool;
    fn pull_low(&mut self);
    fn release(&mut self);
}

pub async fn at_boot(
    lines: &mut impl ResetLines,
    wait_ms: impl AsyncFn(u64),
    read: impl FnOnce() -> [Snapshot; 2],
) -> [u8; SIZE] {
    let skipped = || {
        core::array::from_fn(|_| Snapshot {
            fault: Some(Fault::ResetLow),
            ..Snapshot::default()
        })
    };
    let ready = lines.both_high();
    let mut reset = async || {
        lines.pull_low();
        wait_ms(10).await;
        lines.release();
        wait_ms(50).await;
        lines.both_high()
    };
    let mut results = skipped();
    if ready && reset().await {
        results = read();
        if !reset().await {
            for result in &mut results {
                result.fault = Some(Fault::ResetLow);
            }
        }
    }
    let mut out = [0; SIZE];
    for (record, bytes) in results.iter().zip(out.as_chunks_mut::<RECORD>().0) {
        record.encode(bytes);
    }
    out
}
