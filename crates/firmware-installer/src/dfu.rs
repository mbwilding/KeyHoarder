//! DfuSe page programming for STM32F303 keyboards.

use crate::{Driver, Target};

mod descriptors;
#[cfg(not(target_arch = "wasm32"))]
pub mod native;
#[cfg(target_arch = "wasm32")]
pub mod web;

const PAGE: usize = 2048;
const SETTINGS: u32 = 0x0801c000;
const END: u32 = 0x08040000;
const DOWNLOAD: u8 = 1;
const UPLOAD: u8 = 2;
const STATUS: u8 = 3;
const ABORT: u8 = 6;
const ADDRESS: u8 = 0x21;
const ERASE: u8 = 0x41;

#[derive(Clone, Copy)]
pub struct Layout {
    loader: (u16, u16),
    start: u32,
}

impl Layout {
    pub fn for_target(target: Target) -> Result<Self, String> {
        let features = target.firmware.features;
        if target.profile.driver != Driver::Stm32Dfu || target.firmware.board != "stm32f303" {
            return Err("This controller does not use STM32F303 DFU.".into());
        }
        let start = match (
            features.contains(&"ignition"),
            features.contains(&"rom-dfu"),
        ) {
            (true, false) => 0x08002000,
            (false, true) => 0x08000000,
            _ => return Err("Unknown DFU layout.".into()),
        };
        Ok(Self {
            loader: target.loader(),
            start,
        })
    }
    fn size(self) -> usize {
        (END - self.start) as usize
    }
    pub fn matches(self, usb: (u16, u16), map: &str) -> bool {
        self.loader == usb
            && map
                .trim_end_matches('\0')
                .split_ascii_whitespace()
                .collect::<String>()
                == format!(
                    "@InternalFlash/0x{:08x}/{}*0002Kg",
                    self.start,
                    self.size() / PAGE
                )
    }
}

fn contains(data: &[u8], id: &[u8]) -> bool {
    !id.is_empty() && data.windows(id.len()).any(|b| b == id)
}

pub fn validate(target: Target, image: &[u8]) -> Result<(), String> {
    let layout = Layout::for_target(target)?;
    if !(393..=(SETTINGS - layout.start) as usize).contains(&image.len())
        || image[..4] != 0x20008000u32.to_le_bytes()
        || image[4..8] != (layout.start + 393).to_le_bytes()
        || !contains(image, target.keyboard.name.as_bytes())
        || !contains(image, target.keyboard.usb_manufacturer.as_bytes())
    {
        return Err(
            "The firmware image does not match the keyboard or its application area.".into(),
        );
    }
    Ok(())
}

pub struct Backup {
    target: Target,
    bytes: Vec<u8>,
    update: bool,
}

impl Backup {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn target(&self) -> Target {
        self.target
    }
    pub fn is_update(&self) -> bool {
        self.update
    }
    pub fn check(target: Target, bytes: Vec<u8>) -> Result<Self, String> {
        let layout = Layout::for_target(target)?;
        if bytes.len() != layout.size() {
            return Err("Incomplete internal flash backup.".into());
        }
        let app = &bytes[..(SETTINGS - layout.start) as usize];
        let (vendor, product) = target.usb();
        let usb = [vendor.to_le_bytes(), product.to_le_bytes()].concat();
        let label: Vec<u8> = target
            .profile
            .hardware
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let update = validate(target, app).is_ok();
        if !update && !(contains(app, &usb) && contains(app, &label)) {
            return Err("The installed firmware does not identify the expected keyboard revision. Nothing was written.".into());
        }
        Ok(Self {
            target,
            bytes,
            update,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Backup,
    Compare,
    Erase,
    Write,
    Verify,
    Restart,
}

#[allow(async_fn_in_trait)]
pub trait Bus {
    async fn read(&mut self, request: u8, value: u16, len: u16) -> Result<Vec<u8>, String>;
    async fn write(&mut self, request: u8, value: u16, data: &[u8]) -> Result<(), String>;
    async fn wait(&self, ms: u32);
    fn progress(&mut self, step: Step, done: usize, total: usize);

    async fn status(&mut self) -> Result<(u8, u32), String> {
        let result = self.read(STATUS, 0, 6).await?;
        let [0, lo, mid, hi, state, _] = result[..] else {
            return Err("DFU status check failed.".into());
        };
        Ok((state, u32::from_le_bytes([lo, mid, hi, 0])))
    }
    async fn idle(&mut self) -> Result<(), String> {
        match self.status().await?.0 {
            2 => Ok(()),
            5 | 9 => {
                self.write(ABORT, 0, &[]).await?;
                if self.status().await?.0 == 2 {
                    Ok(())
                } else {
                    Err("DFU did not return to idle.".into())
                }
            }
            _ => Err("DFU is busy. Reconnect in bootloader mode.".into()),
        }
    }
    async fn download(&mut self, block: u16, data: &[u8]) -> Result<(), String> {
        self.write(DOWNLOAD, block, data).await?;
        let mut remaining = 10_000;
        loop {
            let (state, ms) = self.status().await?;
            match state {
                5 => return Ok(()),
                3 | 4 if ms.max(1) <= remaining => {
                    remaining -= ms.max(1);
                    self.wait(ms.max(1)).await;
                }
                _ => return Err("DFU did not confirm the operation.".into()),
            }
        }
    }
    async fn command(&mut self, cmd: u8, address: u32) -> Result<(), String> {
        let mut data = [cmd; 5];
        data[1..].copy_from_slice(&address.to_le_bytes());
        self.download(0, &data).await
    }
    async fn snapshot(&mut self, layout: Layout, step: Step) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::with_capacity(layout.size());
        self.idle().await?;
        self.command(ADDRESS, layout.start).await?;
        self.idle().await?;
        while bytes.len() < layout.size() {
            self.progress(step, bytes.len(), layout.size());
            let data = self
                .read(UPLOAD, 2 + (bytes.len() / PAGE) as u16, PAGE as u16)
                .await?;
            if data.len() != PAGE {
                return Err("Incomplete DFU read.".into());
            }
            bytes.extend(data);
        }
        self.idle().await?;
        Ok(bytes)
    }
}

pub async fn program(bus: &mut impl Bus, backup: &Backup, image: &[u8]) -> Result<(), String> {
    validate(backup.target, image)?;
    let layout = Layout::for_target(backup.target)?;
    let mut expected = bus.snapshot(layout, Step::Compare).await?;
    if expected != backup.bytes {
        return Err("Flash contents changed since the backup. Nothing was written.".into());
    }
    let end = image.len().next_multiple_of(PAGE);
    expected[..image.len()].copy_from_slice(image);
    expected[image.len()..end].fill(0xff);
    for offset in (0..end).step_by(PAGE) {
        bus.progress(Step::Erase, offset, end);
        bus.command(ERASE, layout.start + offset as u32).await?;
    }
    for offset in (0..end).step_by(PAGE) {
        bus.progress(Step::Write, offset, end);
        bus.command(ADDRESS, layout.start + offset as u32).await?;
        bus.download(2, &expected[offset..offset + PAGE]).await?;
    }
    if bus.snapshot(layout, Step::Verify).await? != expected {
        return Err("Internal flash differs after writing. The keyboard is still in DFU.".into());
    }
    bus.progress(Step::Restart, end, end);
    bus.command(ADDRESS, layout.start).await?;
    bus.write(DOWNLOAD, 2, &[]).await?;
    match bus.status().await {
        Ok((6..=8, _)) => Ok(()),
        _ => Err("Flash verified. Restart was not confirmed. Check the USB connection.".into()),
    }
}

#[cfg(test)]
mod tests;
