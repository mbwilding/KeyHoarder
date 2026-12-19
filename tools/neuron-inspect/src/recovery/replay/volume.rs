use super::*;
use embassy_futures::block_on;
use embedded_storage_async::nor_flash::{
    ErrorType, NorFlash, NorFlashErrorKind as Fault, ReadNorFlash,
};
use image::volume::{
    MountError, Provision, Ram, Runtime, Volume, fingerprint, provision, read_profile,
};

pub(super) fn check_restore(
    initial: &[u8; image::SIZE],
    commands: &[Entry<'_>],
    readbacks: &[Entry<'_>],
    expected: &[u8; image::SIZE],
) -> Result<()> {
    first_save(expected, readbacks)?;
    let mut media = Ram::seeded(initial);
    {
        let mut runtime = Runtime::default();
        let (focus, mut volume) = block_on(Volume::open(&mut media, &mut runtime))
            .map_err(|_| "cannot mount initial RAM volume")?;
        for entry in commands {
            write(focus, entry)?;
            if !matches!(
                volume.poll(&mut Input::Live(focus), 0),
                Progress::Wait(_) | Progress::Idle
            ) {
                return Err("unexpected storage request during upload".into());
            }
        }
        command(focus, "led.mode 0")?;
        check(focus, readbacks, "volume live readback", false)?;
        let mut requests = 0;
        for _ in 0..1024 {
            match volume.poll(&mut Input::Live(focus), 1001) {
                Progress::More => (),
                Progress::Submitted(id) => {
                    block_on(volume.service(id, || 1001))
                        .map_err(|_| "RAM volume operation failed")?;
                    requests += 1;
                }
                Progress::Idle => break,
                _ => return Err("RAM volume did not finish saving".into()),
            }
        }
        if volume.poll(&mut Input::Live(focus), 1001) != Progress::Idle
            || requests != if initial == expected { 0 } else { 34 }
        {
            return Err("unexpected RAM volume save sequence".into());
        }
    }
    if &media.0 != expected {
        return Err("RAM volume differs from the expected saved image".into());
    }
    let mut runtime = Runtime::default();
    let (cold, _) = block_on(Volume::open(&mut media, &mut runtime))
        .map_err(|_| "cannot remount saved RAM volume")?;
    check(cold, readbacks, "volume cold readback", true)
}

struct Slot<'a> {
    pages: &'a mut [u8; image::SIZE],
    target: &'a [u8; image::SIZE],
    writes: usize,
    repaired_differently: usize,
}

impl ErrorType for Slot<'_> {
    type Error = Fault;
}

impl ReadNorFlash for Slot<'_> {
    const READ_SIZE: usize = 1;
    fn capacity(&self) -> usize {
        self.pages.len()
    }
    async fn read(&mut self, offset: u32, data: &mut [u8]) -> std::result::Result<(), Fault> {
        let from = self
            .pages
            .get(offset as usize..)
            .and_then(|s| s.get(..data.len()))
            .ok_or(Fault::OutOfBounds)?;
        data.copy_from_slice(from);
        Ok(())
    }
}

impl NorFlash for Slot<'_> {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = crate::layout::PAGE;
    async fn erase(&mut self, _: u32, _: u32) -> std::result::Result<(), Fault> {
        Err(Fault::Other)
    }
    async fn write(&mut self, offset: u32, data: &[u8]) -> std::result::Result<(), Fault> {
        if data.len() != 4 || !offset.is_multiple_of(4) {
            return Err(Fault::NotAligned);
        }
        let start = offset as usize;
        let dest = self
            .pages
            .get_mut(start..)
            .and_then(|s| s.get_mut(..4))
            .ok_or(Fault::OutOfBounds)?;
        if dest != [255; 4] || data == [255; 4] || data != &self.target[start..start + 4] {
            return Err(Fault::Other);
        }
        dest.copy_from_slice(data);
        self.writes += 1;
        if offset == 0 {
            if self.pages != self.target {
                return Err(Fault::Other);
            }
        } else {
            if self.pages[..4] != [255; 4] || image::restore(self.pages).is_ok() {
                return Err(Fault::Other);
            }
            let mut cut = *self.pages;
            image::seal(&mut cut).map_err(|_| Fault::Other)?;
            if let Ok(boot) = image::boot::replay(&cut)
                && &boot.buffer != self.target
            {
                self.repaired_differently += 1;
            }
        }
        Ok(())
    }
}

fn first_save(target: &[u8; image::SIZE], readbacks: &[Entry<'_>]) -> Result<()> {
    let pin = fingerprint(target);
    let mut chip = vec![0xa5; crate::FLASH_SIZE];
    let end = crate::layout::resolve(0x77000, None)?.ok_or("missing model loader")?;
    let start = end - image::SIZE;
    if start != 0x75000 {
        return Err("unexpected stock EEPROM model".into());
    }
    let pages: &mut [u8; image::SIZE] = (&mut chip[start..end]).try_into()?;
    pages.fill(255);
    let mut slot = Slot {
        pages,
        target,
        writes: 0,
        repaired_differently: 0,
    };
    let Provision::Written { words } =
        block_on(provision(&mut slot, target)).map_err(|_| "initial two page save failed")?
    else {
        return Err("initial save did not program the blank volume".into());
    };
    if block_on(provision(&mut slot, target)) != Ok(Provision::Unchanged) || slot.writes != words {
        return Err("repeated save changed the simulated EEPROM".into());
    }
    let repaired = slot.repaired_differently;
    let mut buffer = [0; image::SIZE];
    let mut cold = block_on(read_profile(&mut slot, &mut buffer, &pin))
        .map_err(|_| "initial save did not cold mount")?;
    check(&mut cold, readbacks, "first save cold readback", true)?;
    if chip[..start].iter().chain(&chip[end..]).any(|&b| b != 0xa5) {
        return Err("initial save escaped the simulated EEPROM".into());
    }
    let mut accepted = 0;
    let mut torn = Ram::seeded(target);
    for flags in 0..=u8::MAX {
        if flags == target[0] || flags & target[0] != target[0] {
            continue;
        }
        torn.0[0] = flags;
        if image::restore(&torn.0).is_ok() {
            accepted += 1;
        }
        if !matches!(
            block_on(read_profile(&mut torn, &mut buffer, &pin)),
            Err(MountError::Fingerprint)
        ) {
            return Err("partial header accepted by pinned mount".into());
        }
    }
    println!(
        "Stock startup model returned a different image at {repaired} preheader cuts. Strict restore accepted {accepted} alternate flags under simulated partial header programming. The pinned mount rejected all alternatives."
    );
    println!(
        "First save to blank model {start:#x}..{end:#x} verified {words} word boundaries, zero erases, unchanged neighbours and unchanged repeat."
    );
    Ok(())
}
