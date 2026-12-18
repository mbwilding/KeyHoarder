//! One receive turn on a stable view of the RF gateway ring.
use super::{DELIMITER, Error, HEADER, MAX_RF_SIZE, MORE, Packet};

pub const QUEUE_CAPACITY: usize = 127;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receive {
    Incomplete,
    Blocked,
    Discard(Error),
    Accepted(usize),
}

impl Receive {
    pub fn consumed(self) -> usize {
        match self {
            Self::Incomplete | Self::Blocked => 0,
            Self::Discard(_) => 1,
            Self::Accepted(len) => len,
        }
    }
}

/// The gateway reports a maximum load one byte smaller than its ring.
/// Return false from accept to retain the current frame for the next turn.
pub fn receive(
    first: &[u8],
    second: &[u8],
    max_load: usize,
    accept: impl FnOnce(Packet<'_>) -> bool,
) -> Receive {
    let mut joined = [0; MAX_RF_SIZE];
    let data = if second.is_empty() || first.len() >= MAX_RF_SIZE {
        first
    } else {
        let take = second.len().min(MAX_RF_SIZE - first.len());
        joined[..first.len()].copy_from_slice(first);
        joined[first.len()..first.len() + take].copy_from_slice(&second[..take]);
        &joined[..first.len() + take]
    };
    const PREFIX: usize = DELIMITER.len() + HEADER;
    if let [_, _, _, _, flags, _, ..] = data
        && data.starts_with(&DELIMITER)
        && PREFIX + usize::from(flags & !MORE) >= max_load
    {
        return Receive::Discard(Error::InvalidLength);
    }
    match Packet::from_rf(data) {
        Ok((packet, rest)) => {
            if accept(packet) {
                Receive::Accepted(data.len() - rest.len())
            } else {
                Receive::Blocked
            }
        }
        Err(Error::Truncated) => Receive::Incomplete,
        Err(error) => Receive::Discard(error),
    }
}
