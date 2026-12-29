use super::{ScannerBus, receive_exact};
use crate::capture::{bounded, reset};
use dygma_half_loader::{rescue::Side, survey::ResetLines, update::*};
use embassy_futures::yield_now;
use embassy_usb::{class::cdc_acm::CdcAcmClass, driver::Driver};

/// Choosing the port in a browser takes a while.
const OPEN_MS: u64 = 120_000;
const IDLE_MS: u64 = 30_000;

async fn send<'d>(
    port: &mut CdcAcmClass<'d, impl Driver<'d>>,
    delay: &impl AsyncFn(u64),
    bytes: [u8; 8],
) -> Result<(), ()> {
    bounded(delay, 3000, async {
        port.write_packet(&bytes).await.map_err(|_| ())
    })
    .await
}

async fn read(
    bus: &mut impl ScannerBus,
    header: &Header,
    mut reader: Reader,
) -> Result<Reader, ()> {
    while reader.step(bus, header).map_err(|_| ())? {
        yield_now().await;
    }
    Ok(reader)
}

async fn install<'d>(
    port: &mut CdcAcmClass<'d, impl Driver<'d>>,
    lines: &impl ResetLines,
    bus: &mut impl ScannerBus,
    header: Header,
    delay: &impl AsyncFn(u64),
) -> Result<(), ()> {
    let side: Side = header.side;
    let mut install = Install::begin(bus, header).map_err(|_| ())?;
    let installed = read(bus, &header, install.installed()).await?;
    if installed.matches(&header) && validate(bus, side).is_ok() {
        send(port, delay, tag(side, SAME)).await?;
        return launch(bus, side).map_err(|_| ());
    }
    send(port, delay, tag(side, WRITE)).await?;
    bus.authorise(side, header.span());
    let mut page = [0; PAGE_SIZE];
    while let Some((index, len)) = install.next() {
        send(port, delay, page_tag(side, index)).await?;
        bounded(delay, 5000, receive_exact(port, &mut page[..len])).await?;
        if !lines.both_high() {
            return Err(());
        }
        install.push(bus, &page[..len]).map_err(|_| ())?;
    }
    let readback = read(bus, &header, install.written()).await?;
    install.seal(bus, readback).map_err(|_| ())?;
    launch(bus, side).map_err(|_| ())
}

pub(super) async fn session<'d>(
    port: &mut CdcAcmClass<'d, impl Driver<'d>>,
    lines: &mut impl ResetLines,
    bus: &mut impl ScannerBus,
    delay: &impl AsyncFn(u64),
) -> Result<(), ()> {
    let mut hello = [0; 8];
    bounded(delay, OPEN_MS, async {
        port.wait_connection().await;
        receive_exact(port, &mut hello).await
    })
    .await?;
    if hello != HELLO {
        return Err(());
    }
    send(port, delay, READY).await?;
    let mut request = [0; Header::LEN];
    loop {
        bounded(delay, IDLE_MS, receive_exact(port, &mut request)).await?;
        if request == FINISH {
            return Ok(());
        }
        let header = Header::decode(&request).ok_or(())?;
        bus.select_side(header.side);
        reset(lines, delay).await?;
        let result = install(port, lines, bus, header, delay).await;
        bus.select_side(header.side);
        reset(lines, delay).await?;
        send(
            port,
            delay,
            tag(header.side, if result.is_ok() { DONE } else { FAILED }),
        )
        .await?;
    }
}
