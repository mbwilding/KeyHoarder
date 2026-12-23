//! Host simulation only. The device keeps the four page recovery boundary.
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

pub fn page_tag(side: Side, index: u8) -> [u8; 8] {
    let mut command = tag(side, *b"PAGE-0-R");
    command[5] = index;
    command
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
        expect(port, hello(side)).await?;
        let mut buf = [0; 64];
        let n = port.read_packet(&mut buf).await.map_err(|_| ())?;
        let approval = Approval::select(catalogue, side, &buf[..n]).map_err(|_| ())?;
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
            let mut buf = [0; 64];
            let n = port.read_packet(&mut buf).await.map_err(|_| ())?;
            (buf[..n] == approval.confirm(side)).then_some(()).ok_or(())
        })
        .await?;
        if !lines.both_high() {
            return Err(());
        }
        #[cfg(not(target_os = "none"))]
        bus.authorise(side, approval).map_err(|_| ())?;
        let mut tx = approval.begin(bus, side).map_err(|_| ())?;
        let mut page = [0; PAGE_SIZE];
        for offset in (0..approval.length()).step_by(page.len()) {
            let cmd = page_tag(side, (offset / page.len()) as u8);
            let len = page.len().min(approval.length() - offset);
            bounded(delay, 3000, async {
                port.write_packet(&cmd).await.map_err(|_| ())?;
                expect(port, cmd).await?;
                let mut received = 0;
                let mut packet = [0; 64];
                while received < len {
                    let n = port.read_packet(&mut packet).await.map_err(|_| ())?;
                    if n == 0 || received + n > len {
                        return Err(());
                    }
                    page[received..received + n].copy_from_slice(&packet[..n]);
                    received += n;
                }
                Ok(())
            })
            .await?;
            if !lines.both_high() {
                return Err(());
            }
            tx = tx.push(offset, &page[..len]).map_err(|_| ())?;
        }
        tx.finish().map_err(|_| ())?;
        bounded(delay, 90000, audit(port, bus, side, approval, true)).await?;
        bounded(delay, 3000, expect(port, tag(side, *b"ACCEPT-R"))).await?;
        launch(bus, side).map_err(|_| ())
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
    bus: &mut impl ScannerBus,
    side: Side,
    catalogue: &[Approval],
    delay: impl AsyncFn(u64),
) {
    let (mut device, mut port) = interface(buffers, driver, product(side));
    select(
        device.run(),
        session(&mut port, lines, bus, side, catalogue, &delay),
    )
    .await;
    device.disable().await;
}
