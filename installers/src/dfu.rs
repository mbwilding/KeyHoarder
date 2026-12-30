//! DfuSe page programming for STM32F303 keyboards.

use crate::{Driver, Target};
use keyboards::zsa_stm32f303::{self as flash, END, SETTINGS};
use sha2::{Digest, Sha256};

#[cfg(not(target_os = "android"))]
mod descriptors;
#[cfg(not(target_arch = "wasm32"))]
pub mod native;
#[cfg(target_arch = "wasm32")]
pub mod web;

const PAGE: usize = flash::PAGE as usize;
const DOWNLOAD: u8 = 1;
const UPLOAD: u8 = 2;
const STATUS: u8 = 3;
const CLEAR_STATUS: u8 = 4;
const DFU_ERROR: u8 = 10;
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
        if target.profile.driver != Driver::Stm32Dfu {
            return Err("This controller does not use STM32F303 DFU.".into());
        }
        let start =
            flash::application(target.firmware.controller.loader()).ok_or("Unknown DFU layout.")?;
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

pub struct Inspection {
    target: Target,
    pages: Vec<[u8; 32]>,
    update: bool,
}

impl Inspection {
    pub fn is_update(&self) -> bool {
        self.update
    }

    async fn read(bus: &mut impl Bus, target: Target) -> Result<Self, String> {
        let layout = Layout::for_target(target)?;
        let mut app = Vec::with_capacity((SETTINGS - layout.start) as usize);
        let pages = bus
            .scan(layout, Step::Identify, |offset, page| {
                if layout.start + (offset as u32) < SETTINGS {
                    app.extend_from_slice(page);
                }
            })
            .await?;
        let (vendor, product) = target.usb();
        let usb = [vendor.to_le_bytes(), product.to_le_bytes()].concat();
        let label: Vec<u8> = target
            .profile
            .hardware
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let update = validate(target, &app).is_ok();
        if !update && !(contains(&app, &usb) && contains(&app, &label)) {
            return Err("The installed firmware does not identify the expected keyboard revision. Nothing was written.".into());
        }
        Ok(Self {
            target,
            pages,
            update,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Identify,
    Compare,
    Erase,
    Write,
    Verify,
    Restart,
}

fn parse_status(reply: &[u8]) -> Result<(u8, u32), String> {
    let [code, lo, mid, hi, state, _] = *reply else {
        return Err(format!(
            "Expected 6 DFU status bytes, received {}.",
            reply.len()
        ));
    };
    if code != 0 || state == DFU_ERROR {
        return Err(format!(
            "The bootloader reported DFU error 0x{code:02X} in state {state}."
        ));
    }
    Ok((state, u32::from_le_bytes([lo, mid, hi, 0])))
}

#[allow(async_fn_in_trait)]
pub trait Bus {
    async fn read(&mut self, request: u8, value: u16, len: u16) -> Result<Vec<u8>, String>;
    async fn write(&mut self, request: u8, value: u16, data: &[u8]) -> Result<(), String>;
    async fn wait(&self, ms: u32);
    fn progress(&mut self, step: Step, done: usize, total: usize);

    async fn status(&mut self) -> Result<(u8, u32), String> {
        parse_status(&self.read(STATUS, 0, 6).await?)
    }
    async fn idle(&mut self, on_open: bool) -> Result<(), String> {
        let reply = self.read(STATUS, 0, 6).await?;
        if on_open && matches!(reply.as_slice(), [1..=15, _, _, _, DFU_ERROR, _]) {
            self.write(CLEAR_STATUS, 0, &[]).await?;
        } else {
            match parse_status(&reply)?.0 {
                2 => return Ok(()),
                5 | 9 => self.write(ABORT, 0, &[]).await?,
                _ => return Err("DFU is busy. Reconnect in bootloader mode.".into()),
            }
        }
        if self.status().await?.0 != 2 {
            return Err("DFU did not return to idle.".into());
        }
        Ok(())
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
    async fn scan(
        &mut self,
        layout: Layout,
        step: Step,
        mut visit: impl FnMut(usize, &[u8]),
    ) -> Result<Vec<[u8; 32]>, String> {
        let mut pages = Vec::with_capacity(layout.size() / PAGE);
        self.idle(matches!(step, Step::Identify | Step::Compare))
            .await?;
        self.command(ADDRESS, layout.start).await?;
        self.idle(false).await?;
        for offset in (0..layout.size()).step_by(PAGE) {
            self.progress(step, offset, layout.size());
            let data = self
                .read(UPLOAD, 2 + (offset / PAGE) as u16, PAGE as u16)
                .await?;
            if data.len() != PAGE {
                return Err("Incomplete DFU read.".into());
            }
            visit(offset, &data);
            pages.push(Sha256::digest(data).into());
        }
        self.idle(false).await?;
        Ok(pages)
    }
}

pub async fn program(
    bus: &mut impl Bus,
    inspection: &Inspection,
    image: &[u8],
) -> Result<(), String> {
    validate(inspection.target, image)?;
    let layout = Layout::for_target(inspection.target)?;
    let mut expected = bus.scan(layout, Step::Compare, |_, _| {}).await?;
    if expected != inspection.pages {
        return Err("Flash changed after the keyboard check. Nothing was written.".into());
    }
    let end = image.len().next_multiple_of(PAGE);
    for offset in (0..end).step_by(PAGE) {
        bus.progress(Step::Erase, offset, end);
        bus.command(ERASE, layout.start + offset as u32).await?;
    }
    for (index, chunk) in image.chunks(PAGE).enumerate() {
        let offset = index * PAGE;
        bus.progress(Step::Write, offset, end);
        bus.command(ADDRESS, layout.start + offset as u32).await?;
        let mut page = [0xff; PAGE];
        page[..chunk.len()].copy_from_slice(chunk);
        bus.download(2, &page).await?;
        expected[index] = Sha256::digest(page).into();
    }
    if bus.scan(layout, Step::Verify, |_, _| {}).await? != expected {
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

pub fn image(package: &crate::Package, target: Target) -> Result<&[u8], String> {
    match package.payload(target)? {
        crate::Payload::Dfu(bytes) => Ok(bytes),
        _ => Err("Wrong DFU firmware package.".into()),
    }
}

pub(crate) fn plan() -> crate::workflow::Plan {
    use crate::workflow::{FilePrompt, Instruction::*, Plan};
    Plan {
        steps: &[Check, Install, Connect],
        inspect: true,
        manual: None,
        live_update: None,
        restore: false,
        imports: &[],
        files: &[FilePrompt::Standard],
    }
}

pub(crate) mod install;
