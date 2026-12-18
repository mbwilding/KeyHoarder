use super::{Link, PAGE, Plan, program};
use neuron_inspect::Result;
use std::{
    io::{self, Read, Write},
    time::Duration,
};

const GUARD: u8 = 0x5a;
const INVALID: io::ErrorKind = io::ErrorKind::InvalidData;

struct Peer<'a> {
    plan: &'a Plan<'a>,
    memory: Vec<u8>,
    pending: Vec<u8>,
    cursor: usize,
    upload: usize,
    reply: &'static [u8],
    started: bool,
}

fn field(bytes: &[u8]) -> io::Result<usize> {
    if bytes.len() != 8 || !bytes.iter().all(u8::is_ascii_hexdigit) {
        return Err(INVALID.into());
    }
    usize::from_str_radix(std::str::from_utf8(bytes).map_err(|_| INVALID)?, 16)
        .map_err(|_| INVALID.into())
}

fn region(args: &[u8]) -> io::Result<(usize, usize)> {
    if args.len() != 17 || args[8] != b',' {
        return Err(INVALID.into());
    }
    Ok((field(&args[..8])?, field(&args[9..])?))
}

impl<'a> Peer<'a> {
    fn new(plan: &'a Plan<'a>) -> Self {
        Self {
            plan,
            memory: vec![GUARD; plan.data.len().next_multiple_of(PAGE) + 2],
            pending: Vec::new(),
            cursor: 0,
            upload: 0,
            reply: &[],
            started: false,
        }
    }

    fn verify(&self) -> Result<()> {
        let end = self.memory.len() - 1;
        let data_end = 1 + self.plan.data.len();
        if !self.started
            || !self.reply.is_empty()
            || !self.pending.is_empty()
            || self.memory[0] != GUARD
            || self.memory[end] != GUARD
            || self.memory[1..data_end] != *self.plan.data
            || self.memory[data_end..end].iter().any(|&b| b != 0xff)
        {
            return Err("incomplete or incorrect simulated flash contents".into());
        }
        Ok(())
    }
}

impl Write for Peer<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.started
            || !self.reply.is_empty()
            || data.len() > self.upload + 19 - self.pending.len()
        {
            return Err(INVALID.into());
        }
        self.pending.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let (payload, cmd) = self.pending.split_at_checked(self.upload).ok_or(INVALID)?;
        let end = self.plan.start + self.plan.data.len();
        match cmd {
            [b'E', args @ .., b'#']
                if self.cursor == 0
                    && region(args)? == (self.plan.start, self.memory.len() - 2) =>
            {
                let guard = self.memory.len() - 1;
                self.memory[1..guard].fill(0xff);
                self.cursor = self.plan.start;
            }
            [b'U', size @ .., b'#']
                if self.cursor != 0 && self.cursor < end && self.upload == 0 =>
            {
                let len = field(size)?;
                if len != PAGE.min(end - self.cursor) {
                    return Err(INVALID.into());
                }
                self.upload = len;
            }
            [b'W', args @ .., b'#']
                if self.upload != 0 && region(args)? == (self.cursor, self.upload) =>
            {
                let offset = 1 + self.cursor - self.plan.start;
                self.memory[offset..offset + self.upload].copy_from_slice(payload);
                self.cursor += self.upload;
                self.upload = 0;
            }
            b"S#" if self.cursor == end => self.started = true,
            _ => return Err(INVALID.into()),
        }
        self.pending.clear();
        self.reply = b"ACK\r\n";
        Ok(())
    }
}

impl Read for Peer<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.reply.is_empty() || buf.is_empty() {
            return Err(INVALID.into());
        }
        self.reply.read(&mut buf[..1])
    }
}

impl Link for Peer<'_> {
    fn ensure_idle(&self) -> Result<()> {
        if !self.reply.is_empty() {
            return Err("unconsumed response".into());
        }
        Ok(())
    }

    fn timeout(&mut self, _: Duration) -> Result<()> {
        Ok(())
    }
}

pub(super) fn rehearse(plan: &Plan<'_>) -> Result<()> {
    let mut peer = Peer::new(plan);
    program(&mut peer, plan)?;
    peer.verify()
}

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_inspect::APP;

    #[test]
    fn binary_payload_and_partial_last_page() -> Result<()> {
        let plan = Plan::new(APP, &[b'#'; PAGE + 4])?;
        let mut peer = Peer::new(&plan);
        program(&mut peer, &plan)?;
        peer.verify()?;
        for i in [0, 1, PAGE + 5, peer.memory.len() - 1] {
            peer.memory[i] ^= 1;
            assert!(peer.verify().is_err());
            peer.memory[i] ^= 1;
        }
        Ok(())
    }

    #[test]
    fn rejects_wrong_erase_or_early_start() -> Result<()> {
        let plan = Plan::new(APP, b"test")?;
        for bad in [b"E0002e000,00002000#".as_slice(), b"E0002e000#", b"S#"] {
            let mut peer = Peer::new(&plan);
            peer.write_all(bad)?;
            assert!(peer.flush().is_err());
        }
        Ok(())
    }
}
