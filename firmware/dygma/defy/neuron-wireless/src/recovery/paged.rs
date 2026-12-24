//! The caller supplies the fixed catalogue for this recovery session.
use super::*;
use defy_half_loader::paged::{Approval, PAGE_SIZE, launch};

async fn audit<'d>(
    port: &mut CdcAcmClass<'d, impl Driver<'d>>,
    bus: &mut impl Bus,
    side: Side,
    approval: &Approval,
    after: bool,
) -> Result<usize, ()> {
    let mut reader = Scanner::begin(bus, side).map_err(|_| ())?;
    let mut check = approval.audit(after);
    let mut block = [0; CHUNK];
    for _ in 0..SIZE / CHUNK {
        reader.read(&mut block).map_err(|_| ())?;
        check.block(&block);
        for packet in block.as_chunks::<64>().0 {
            port.write_packet(packet).await.map_err(|_| ())?;
        }
    }
    let changed = check.finish().map_err(|_| ())?;
    port.write_packet(&tag(side, if after { AFTER } else { BEFORE }))
        .await
        .map_err(|_| ())?;
    Ok(changed)
}

pub use defy_half_loader::paged::page_tag;

async fn receive_exact<'d>(
    port: &mut CdcAcmClass<'d, impl Driver<'d>>,
    mut out: &mut [u8],
) -> Result<(), ()> {
    let mut packet = [0; 64];
    while !out.is_empty() {
        let n = port.read_packet(&mut packet).await.map_err(|_| ())?;
        if n == 0 || n > out.len() {
            return Err(());
        }
        out[..n].copy_from_slice(&packet[..n]);
        out = &mut out[n..];
    }
    Ok(())
}

async fn expect<'d>(port: &mut CdcAcmClass<'d, impl Driver<'d>>, tag: [u8; 8]) -> Result<(), ()> {
    let mut buf = [0; 8];
    receive_exact(port, &mut buf).await?;
    (buf == tag).then_some(()).ok_or(())
}

async fn session<'d>(
    port: &mut CdcAcmClass<'d, impl Driver<'d>>,
    lines: &mut impl ResetLines,
    bus: &mut impl ScannerBus,
    side: Side,
    catalogue: &[Approval],
    delay: &impl AsyncFn(u64),
) -> Result<(), ()> {
    let approval = bounded(delay, 10000, async {
        port.wait_connection().await;
        let mut buf = [0; 48];
        receive_exact(port, &mut buf).await?;
        if buf[..8] != hello(side) {
            return Err(());
        }
        let approval = Approval::select(catalogue, side, &buf[8..]).map_err(|_| ())?;
        port.write_packet(&approval.request(side))
            .await
            .map_err(|_| ())?;
        Ok(approval)
    })
    .await?;
    if !lines.both_high() {
        return Err(());
    }
    bus.select_side(side);
    reset(lines, delay).await?;
    let result = async {
        let changed = bounded(delay, 90000, audit(port, bus, side, approval, false)).await?;
        let approval = approval.narrow(catalogue, changed).map_err(|_| ())?;
        bounded(delay, 3000, async {
            port.write_packet(&approval.request(side))
                .await
                .map_err(|_| ())?;
            let mut buf = [0; 40];
            receive_exact(port, &mut buf).await?;
            (buf == approval.confirm(side)).then_some(()).ok_or(())
        })
        .await?;
        if !lines.both_high() {
            return Err(());
        }
        bus.authorise(side, approval).map_err(|_| ())?;
        let mut tx = approval.begin(bus, side).map_err(|_| ())?;
        let mut page = [0; PAGE_SIZE + 8];
        for offset in (0..approval.length()).step_by(PAGE_SIZE) {
            let cmd = page_tag(side, (offset / PAGE_SIZE) as u8);
            let end = 8 + PAGE_SIZE.min(approval.length() - offset);
            bounded(delay, 3000, async {
                port.write_packet(&cmd).await.map_err(|_| ())?;
                receive_exact(port, &mut page[..end]).await
            })
            .await?;
            if page[..8] != cmd || !lines.both_high() {
                return Err(());
            }
            tx = tx.push(offset, &page[8..end]).map_err(|_| ())?;
        }
        tx.finish().map_err(|_| ())?;
        bounded(delay, 90000, audit(port, bus, side, approval, true)).await?;
        bounded(delay, 3000, expect(port, tag(side, *b"ACCEPT-R"))).await?;
        launch(bus, side).map_err(|_| ())
    }
    .await;
    bus.select_side(side);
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
    bus: &mut impl ScannerBus,
    side: Side,
    catalogue: &[Approval],
    delay: impl AsyncFn(u64),
) {
    let (mut device, mut port) = interface(buffers, driver, defy_half_loader::paged::product(side));
    select(
        device.run(),
        session(&mut port, lines, bus, side, catalogue, &delay),
    )
    .await;
    device.disable().await;
}
