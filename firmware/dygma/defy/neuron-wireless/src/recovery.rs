use crate::capture::{Buffers, bounded, expect, interface, reset};
use defy_half_loader::{
    Bus,
    backup::{CHUNK, SIZE},
    rescue::*,
    survey::ResetLines,
};
use embassy_futures::select::{Either, select};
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
    update: bool,
    window: &mut [u8; WINDOW],
) -> Result<Mode, ()> {
    port.wait_connection().await;
    expect(port, hello(side)).await?;
    let response = if update {
        tag(side, WINDOW_CHECK)
    } else {
        ready(side)
    };
    port.write_packet(&response).await.map_err(|_| ())?;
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
    allow_skip: bool,
) -> Result<(), ()> {
    let mut block = [0; CHUNK];
    for _ in 0..SIZE / CHUNK {
        reader.read(&mut block).map_err(|_| ())?;
        for packet in block.as_chunks::<64>().0 {
            port.write_packet(packet).await.map_err(|_| ())?;
        }
        if allow_skip && reader.matches_update() {
            break;
        }
    }
    port.write_packet(&tag).await.map_err(|_| ())
}

pub trait ScannerBus: Bus {
    fn select_side(&mut self, side: Side);

    #[cfg(any(not(target_os = "none"), feature = "paged-recovery"))]
    fn authorise(
        &mut self,
        _side: Side,
        _plan: &defy_half_loader::paged::Approval,
    ) -> Result<(), defy_half_loader::Error> {
        Err(defy_half_loader::Error::Layout)
    }
}

async fn session<'d>(
    port: &mut CdcAcmClass<'d, impl Driver<'d>>,
    lines: &mut impl ResetLines,
    bus: &mut impl ScannerBus,
    target: Recovery,
    delay: &impl AsyncFn(u64),
) -> Result<bool, ()> {
    let mut side = match target {
        Recovery::Half(side) => side,
        Recovery::Update => Side::Right,
    };
    loop {
        bus.select_side(side);
        let mut window = [0; WINDOW];
        let update = target == Recovery::Update;
        let timeout = if update { 30000 } else { 10000 };
        let mode = bounded(delay, timeout, receive(port, side, update, &mut window)).await?;
        if update && mode != Mode::Bright {
            return Err(());
        }
        if !lines.both_high() {
            return Err(());
        }
        reset(lines, delay).await?;
        let result = async {
            let mut scanner = Scanner::begin(bus, side).map_err(|_| ())?;
            bounded(
                delay,
                90000,
                audit(port, &mut scanner, tag(side, BEFORE), update),
            )
            .await?;
            if update && scanner.matches_update() {
                bounded(delay, 3000, expect(port, tag(side, SKIP))).await?;
                return scanner.finish_unchanged().map_err(|_| ());
            }
            bounded(delay, 3000, expect(port, mode.confirm(side))).await?;
            if mode != Mode::Check {
                if !lines.both_high() {
                    return Err(());
                }
                scanner = scanner.rewrite(mode, &window).map_err(|_| ())?;
                bounded(
                    delay,
                    90000,
                    audit(port, &mut scanner, tag(side, AFTER), false),
                )
                .await?;
            }
            scanner.finish(mode).map_err(|_| ())
        }
        .await;
        reset(lines, delay).await?;
        result?;
        let install = bounded(delay, 2000, async {
            port.write_packet(&tag(side, DONE)).await.map_err(|_| ())?;
            if target == Recovery::Update && side == Side::Right {
                return Ok(false);
            }
            let mut buf = [0; 64];
            let n = port.read_packet(&mut buf).await.map_err(|_| ())?;
            if buf[..n] == tag(side, STOP) {
                Ok(false)
            } else if target == Recovery::Update && side == Side::Left && buf[..n] == INSTALL {
                Ok(true)
            } else {
                Err(())
            }
        })
        .await?;
        if target != Recovery::Update || side == Side::Left {
            return Ok(install);
        }
        side = Side::Left;
    }
}

pub async fn run<'d, D: Driver<'d>>(
    buffers: &'d mut Buffers<'d>,
    driver: D,
    lines: &mut impl ResetLines,
    bus: &mut impl ScannerBus,
    target: Recovery,
    delay: impl AsyncFn(u64),
    enter_loader: impl Future<Output = ()>,
) {
    let name = match target {
        Recovery::Half(side) => product(side),
        Recovery::Update => UPDATE_PRODUCT,
    };
    let (mut device, mut port) = interface(buffers, driver, name);
    let result = select(device.run(), session(&mut port, lines, bus, target, &delay)).await;
    if matches!(result, Either::Second(Ok(true))) {
        enter_loader.await;
    }
    device.disable().await;
}

#[cfg(any(not(target_os = "none"), feature = "paged-recovery"))]
pub mod paged;
