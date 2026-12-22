use crate::capture::{Buffers, bounded, expect, interface, reset};
use defy_half_loader::{
    Bus,
    backup::{CHUNK, SIZE},
    rescue::*,
    survey::ResetLines,
};
use embassy_futures::select::select;
use embassy_usb::{class::cdc_acm::CdcAcmClass, driver::Driver};

#[derive(Default)]
pub struct HalfRestart(Option<u32>);

impl HalfRestart {
    pub fn tick(&mut self, lines: &mut impl ResetLines, now: u32, requested: bool) -> bool {
        match self.0 {
            None if requested && lines.both_high() => {
                lines.pull_low();
                self.0 = Some(now);
                return true;
            }
            Some(start) if now.wrapping_sub(start) >= 10 => {
                lines.release();
                self.0 = None;
            }
            _ => {}
        }
        false
    }
}

async fn receive<'d>(
    port: &mut CdcAcmClass<'d, impl Driver<'d>>,
    side: Side,
    window: &mut [u8; WINDOW],
) -> Result<Mode, ()> {
    port.wait_connection().await;
    expect(port, hello(side)).await?;
    port.write_packet(&ready(side)).await.map_err(|_| ())?;
    let mut packet = [0; 64];
    let n = port.read_packet(&mut packet).await.map_err(|_| ())?;
    let mode = Mode::ALL
        .into_iter()
        .find(|m| m.request(side) == packet[..n])
        .ok_or(())?;
    port.write_packet(&mode.request(side))
        .await
        .map_err(|_| ())?;
    if mode != Mode::Check {
        let mut offset = 0;
        while offset < WINDOW {
            let n = port.read_packet(&mut packet).await.map_err(|_| ())?;
            if n == 0 || offset + n > WINDOW {
                return Err(());
            }
            window[offset..offset + n].copy_from_slice(&packet[..n]);
            offset += n;
        }
        if !mode.accepts(window) {
            return Err(());
        }
    }
    Ok(mode)
}

async fn audit<'d>(
    port: &mut CdcAcmClass<'d, impl Driver<'d>>,
    reader: &mut Scanner<'_, impl Bus>,
    tag: [u8; 8],
) -> Result<(), ()> {
    let mut block = [0; CHUNK];
    for _ in 0..SIZE / CHUNK {
        reader.read(&mut block).map_err(|_| ())?;
        for packet in block.as_chunks::<64>().0 {
            port.write_packet(packet).await.map_err(|_| ())?;
        }
    }
    port.write_packet(&tag).await.map_err(|_| ())
}

async fn session<'d>(
    port: &mut CdcAcmClass<'d, impl Driver<'d>>,
    lines: &mut impl ResetLines,
    bus: &mut impl Bus,
    side: Side,
    delay: &impl AsyncFn(u64),
) -> Result<(), ()> {
    let mut window = [0; WINDOW];
    let mode = bounded(delay, 10000, receive(port, side, &mut window)).await?;
    if !lines.both_high() {
        return Err(());
    }
    reset(lines, delay).await?;
    let result = async {
        let mut scanner = Scanner::begin(bus, side).map_err(|_| ())?;
        bounded(delay, 90000, audit(port, &mut scanner, tag(side, BEFORE))).await?;
        bounded(delay, 3000, expect(port, mode.confirm(side))).await?;
        if mode != Mode::Check {
            if !lines.both_high() {
                return Err(());
            }
            scanner = scanner.rewrite(mode, &window).map_err(|_| ())?;
            bounded(delay, 90000, audit(port, &mut scanner, tag(side, AFTER))).await?;
        }
        scanner.finish(mode).map_err(|_| ())
    }
    .await;
    reset(lines, delay).await?;
    result?;
    bounded(delay, 2000, async {
        port.write_packet(&tag(side, DONE)).await.map_err(|_| ())?;
        expect(port, tag(side, STOP)).await
    })
    .await
}

pub async fn run<'d, D: Driver<'d>>(
    buffers: &'d mut Buffers<'d>,
    driver: D,
    lines: &mut impl ResetLines,
    bus: &mut impl Bus,
    side: Side,
    delay: impl AsyncFn(u64),
) {
    let (mut device, mut port) = interface(buffers, driver, product(side));
    let _ = select(device.run(), session(&mut port, lines, bus, side, &delay)).await;
    device.disable().await;
}
