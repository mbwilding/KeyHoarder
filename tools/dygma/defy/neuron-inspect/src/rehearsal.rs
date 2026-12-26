use super::{Link, PAGE, Plan, program};
use neuron_inspect::{APP, RF, Result, crc32};
use std::{
    io::{self, Read, Write},
    time::Duration,
};

const MAX_COMMAND: usize = b"C00000000,00000000,00000000#".len();
const GUARD: u8 = 0x5a;
const INVALID: io::ErrorKind = io::ErrorKind::InvalidData;

struct Peer<'a> {
    plan: &'a Plan<'a>,
    memory: Vec<u8>,
    pending: Vec<u8>,
    cursor: usize,
    upload: usize,
    reply: &'static [u8],
    verified: bool,
    started: bool,
    cut: Option<usize>,
    changes: usize,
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
    fn new(plan: &'a Plan<'a>, memory: Vec<u8>) -> Self {
        Self {
            plan,
            memory,
            pending: Vec::new(),
            cursor: 0,
            upload: 0,
            reply: &[],
            verified: false,
            started: false,
            cut: None,
            changes: 0,
        }
    }

    fn verify(&self, initial: &[u8]) -> Result<()> {
        let start = self.plan.start;
        let end = self.plan.erase_end;
        let data_end = start + self.plan.data.len();
        if !self.started
            || !self.reply.is_empty()
            || !self.pending.is_empty()
            || self.memory[..start] != initial[..start]
            || self.memory[end..] != initial[end..]
            || self.memory[start..data_end] != *self.plan.data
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
            || data.len() > self.upload + MAX_COMMAND - self.pending.len()
        {
            return Err(INVALID.into());
        }
        self.pending.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let (payload, cmd) = self.pending.split_at_checked(self.upload).ok_or(INVALID)?;
        let end = self.plan.start + self.plan.data.len();
        let mut reply = &b"ACK\r\n"[..];
        match cmd {
            [b'E', args @ .., b'#']
                if self.cursor == 0
                    && region(args)?
                        == (self.plan.start, self.plan.erase_end - self.plan.start) =>
            {
                for page in self.memory[self.plan.start..self.plan.erase_end]
                    .as_chunks_mut::<PAGE>()
                    .0
                {
                    page.fill(0xff);
                    self.changes += 1;
                    if self.cut == Some(self.changes) {
                        return Err(io::ErrorKind::ConnectionReset.into());
                    }
                }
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
                let dest = &mut self.memory[self.cursor..self.cursor + self.upload];
                if dest.iter().any(|&b| b != 255) {
                    return Err(INVALID.into());
                }
                dest.copy_from_slice(payload);
                let trailing = self.cursor + self.upload;
                if trailing + 4 > self.plan.erase_end
                    || self.memory[trailing..trailing + 4] != [0xff; 4]
                {
                    return Err(INVALID.into());
                }
                self.changes += 1;
                if self.cut == Some(self.changes) {
                    return Err(io::ErrorKind::ConnectionReset.into());
                }
                self.cursor += self.upload;
                self.upload = 0;
            }
            [b'C', args @ .., b'#']
                if self.cursor == end && !self.verified && args.len() == 26 && args[17] == b',' =>
            {
                if region(&args[..17])? != (self.plan.start, self.plan.data.len()) {
                    return Err(INVALID.into());
                }
                self.verified =
                    field(&args[18..])? == crc32(&self.memory[self.plan.start..end]) as usize;
                if !self.verified {
                    reply = b"ERR\r\n";
                }
            }
            b"S#" if self.verified => self.started = true,
            _ => return Err(INVALID.into()),
        }
        self.pending.clear();
        self.reply = reply;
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
    fn settle(&self) {}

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
    let initial = vec![GUARD; plan.erase_end + 1];
    run(plan, &initial, None)?;
    Ok(())
}

fn run(plan: &Plan<'_>, initial: &[u8], cut: Option<usize>) -> Result<Vec<u8>> {
    let mut peer = Peer::new(plan, initial.to_vec());
    peer.cut = cut;
    let result = program(&mut peer, plan);
    if let Some(stop) = cut {
        let reason = result
            .as_ref()
            .err()
            .and_then(|error| error.downcast_ref::<io::Error>())
            .map(io::Error::kind);
        if peer.changes != stop || peer.started || reason != Some(io::ErrorKind::ConnectionReset) {
            return Err("simulation missed the selected interruption".into());
        }
        let pages = (plan.erase_end - plan.start) / PAGE;
        let erased = plan.start + stop.min(pages) * PAGE;
        let written = (stop.saturating_sub(pages) * PAGE).min(plan.data.len());
        if peer.memory[..plan.start] != initial[..plan.start]
            || peer.memory[plan.start..plan.start + written] != plan.data[..written]
            || peer.memory[plan.start + written..erased]
                .iter()
                .any(|&b| b != 255)
            || peer.memory[erased..] != initial[erased..]
        {
            return Err("unexpected bytes at simulated interruption".into());
        }
    } else {
        result?;
        peer.verify(initial)?;
    }
    Ok(peer.memory)
}

pub(super) fn rollback(stock: &[u8], candidate: &Plan<'_>) -> Result<()> {
    check_return(stock, candidate, false)
}

pub(super) fn check_return(stock: &[u8], candidate: &Plan<'_>, extended: bool) -> Result<()> {
    let restore = Plan::new(
        candidate.start,
        stock
            .get(candidate.start - RF..)
            .ok_or("missing stock bytes")?,
    )?;
    let restore = if extended {
        restore.restoring_from(candidate)?
    } else {
        restore
    };
    check_restore(stock, candidate, restore)
}
pub(super) fn check_ble_return(stock: &[u8], candidate: &Plan<'_>, end: usize) -> Result<()> {
    let mut restore = Plan::new(APP, stock.get(APP - RF..).ok_or("missing stock bytes")?)?;
    if candidate.erase_end != end || restore.erase_end > end || end > neuron_inspect::LIMIT {
        return Err("Invalid Bluetooth recovery extent".into());
    }
    restore.erase_end = end;
    check_restore(stock, candidate, restore)
}
fn check_restore(stock: &[u8], candidate: &Plan<'_>, restore: Plan<'_>) -> Result<()> {
    if candidate.erase_end > restore.erase_end {
        return Err("stock rollback would leave candidate pages behind".into());
    }
    let mut initial = vec![GUARD; neuron_inspect::FLASH_SIZE];
    initial[RF..RF + stock.len()].copy_from_slice(stock);
    initial[RF + stock.len()..restore.erase_end].fill(255);
    let installed = run(candidate, &initial, None)?;
    let check = |state: &[u8]| -> Result<()> {
        if run(&restore, state, None)? != initial {
            return Err("simulated rollback did not restore stock memory".into());
        }
        Ok(())
    };
    check(&installed)?;
    let mut cuts = 0;
    for (plan, source) in [(candidate, &initial), (&restore, &installed)] {
        for stop in 1..=(plan.erase_end - plan.start) / PAGE + plan.data.len().div_ceil(PAGE) {
            check(&run(plan, source, Some(stop))?)?;
            cuts += 1;
        }
    }
    println!(
        "RAM rollback matched stock after a complete install and {cuts} interrupted installs or restores. Assumes bootloader re-entry and exact sized erase. Stock SHA256 {}",
        restore.digest()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use neuron_inspect::APP;

    #[test]
    fn binary_payload_and_partial_last_page() -> Result<()> {
        let plan = Plan::new(APP, &[b'#'; PAGE + 4])?;
        let initial = vec![GUARD; plan.erase_end + 1];
        let mut peer = Peer::new(&plan, initial.clone());
        program(&mut peer, &plan)?;
        peer.verify(&initial)?;
        for i in [APP - 1, APP, APP + PAGE + 4, peer.memory.len() - 1] {
            peer.memory[i] ^= 1;
            assert!(peer.verify(&initial).is_err());
            peer.memory[i] ^= 1;
        }
        Ok(())
    }

    #[test]
    fn crc_mismatch_stops_after_the_last_write() -> Result<()> {
        let mut plan = Plan::new(APP, b"test")?;
        plan.crc ^= 1;
        let mut peer = Peer::new(&plan, vec![GUARD; plan.erase_end + 1]);
        let error = program(&mut peer, &plan).unwrap_err().to_string();
        assert!(error.contains("bootloader rejected C"));
        assert_eq!(&peer.memory[APP..APP + 4], plan.data);
        assert!(!peer.started && !peer.verified);
        peer.write_all(b"S#")?;
        assert!(peer.flush().is_err());
        Ok(())
    }

    #[test]
    fn rollback_checks_both_offsets_and_rejects_excess_pages() -> Result<()> {
        let stock = vec![0x43; APP - RF + PAGE + 4];
        let candidate = vec![0x77; APP - RF + PAGE - 4];
        for base in [RF, APP] {
            rollback(&stock, &Plan::new(base, &candidate[base - RF..])?)?;
            let larger = Plan::new(base, &[0; 9 * PAGE + 4])?;
            check_return(&stock, &larger, true)?;
            let target = Plan::new(base, &stock[base - RF..])?;
            let expected = (target.digest(), target.crc);
            let restore = target.restoring_from(&larger)?;
            assert_eq!((restore.digest(), restore.crc), expected);
            assert_eq!(restore.erase_end, larger.erase_end);
            assert!(
                Plan::new(if base == APP { RF } else { APP }, &stock)?
                    .restoring_from(&larger)
                    .is_err()
            );
        }
        assert!(rollback(&stock, &Plan::new(APP, &[0; 2 * PAGE + 4])?).is_err());
        Ok(())
    }

    #[test]
    fn rejects_wrong_erase_or_early_start() -> Result<()> {
        let plan = Plan::new(APP, b"test")?;
        for bad in [b"E0002e000,00002000#".as_slice(), b"E0002e000#", b"S#"] {
            let initial = vec![GUARD; plan.erase_end + 1];
            let mut peer = Peer::new(&plan, initial.clone());
            peer.write_all(bad)?;
            assert!(peer.flush().is_err());
        }
        Ok(())
    }
}
