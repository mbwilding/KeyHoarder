extern crate std;

use super::*;
use crate::rescue::{AFTER, BEFORE, DONE, STOP, hello, tag};
use std::{
    io::{self, Read, Write},
    vec,
};

fn read_stage(port: &mut impl Read, stage: &str, buf: &mut [u8]) -> io::Result<()> {
    let total = buf.len() as u64;
    let mut input = port.take(total);
    input.read_exact(buf).map_err(|error| {
        let received = total - input.limit();
        io::Error::new(
            error.kind(),
            std::format!("{stage}: {received}/{total} bytes received: {error}"),
        )
    })
}

fn expect<const N: usize>(port: &mut impl Read, stage: &str, expected: [u8; N]) -> io::Result<()> {
    let mut buf = [0; N];
    read_stage(port, stage, &mut buf)?;
    if buf != expected {
        return Err(io::Error::other(std::format!(
            "{stage}: unexpected scanner recovery reply"
        )));
    }
    Ok(())
}

pub fn preview_from_stock(
    install: &Approval,
    restore: &Approval,
    stock: &[u8],
    target: &[u8],
) -> Result<Approval, Error> {
    if restore.operation != Operation::Stock
        || restore.package != install.package
        || restore.span() != install.span()
    {
        return Err(Error::Image);
    }
    install.restore(stock, restore.after)?;
    if target.len() != backup::SIZE
        || Sha256::digest(target)[..] != install.after
        || target[install.span()..] != stock[install.span()..]
        || target[install.length()..install.span()]
            .iter()
            .any(|&b| b != 255)
    {
        return Err(Error::Readback);
    }
    Approval::install(
        &Image::parse(&target[..install.length()])?,
        restore.after,
        install.after,
        install.package,
    )
}

pub fn transfer(
    port: &mut (impl Read + Write),
    side: Side,
    catalogue: &[Approval],
    request: [u8; 40],
    target: &[u8],
) -> io::Result<usize> {
    let plan = Approval::select(catalogue, side, &request)
        .map_err(|_| io::Error::other("Unknown or ambiguous scanner request"))?;
    if target.len() != backup::SIZE || Sha256::digest(target)[..] != plan.after {
        return Err(io::Error::other("Unexpected target scanner image"));
    }
    let (plan, mut readback) = inspect_source(port, side, catalogue, plan)?;
    if readback[plan.span()..] != target[plan.span()..] {
        return Err(io::Error::other("Unexpected data outside scanner update"));
    }
    port.write_all(&plan.confirm(side))?;
    let mut frame = [0; PAGE_SIZE + 8];
    for (index, page) in target[..plan.length()].chunks(PAGE_SIZE).enumerate() {
        let id = page_tag(side, index as u8);
        expect(port, "page request", id)?;
        frame[..8].copy_from_slice(&id);
        frame[8..8 + page.len()].copy_from_slice(page);
        port.write_all(&frame[..8 + page.len()])?;
    }
    read_stage(port, "written scanner image", &mut readback)?;
    expect(port, "verification marker", tag(side, AFTER))?;
    if readback != target {
        return Err(io::Error::other("Scanner readback differs from target"));
    }
    port.write_all(&tag(side, *b"ACCEPT-R"))?;
    expect(port, "launch confirmation", tag(side, DONE))?;
    port.write_all(&tag(side, STOP))?;
    Ok(plan.span())
}

fn inspect_source<'a>(
    port: &mut (impl Read + Write),
    side: Side,
    catalogue: &'a [Approval],
    plan: &'a Approval,
) -> io::Result<(&'a Approval, std::vec::Vec<u8>)> {
    let request = plan.request(side);
    let mut readback = vec![0; backup::SIZE];
    let mut header = [0; 48];
    header[..8].copy_from_slice(&hello(side));
    header[8..].copy_from_slice(&request);
    port.write_all(&header).map_err(|error| {
        io::Error::new(
            error.kind(),
            std::format!("sending initial request: {error}"),
        )
    })?;
    expect(port, "initial request acknowledgement", request)?;
    read_stage(port, "source scanner image", &mut readback)?;
    expect(port, "source marker", tag(side, BEFORE))?;
    let mut audit = plan.audit(false);
    for block in readback.as_chunks::<BLOCK>().0 {
        audit.block(block);
    }
    let plan = audit
        .finish()
        .and_then(|changed| plan.narrow(catalogue, changed))
        .map_err(|_| io::Error::other("Scanner does not match the requested operation"))?;
    expect(port, "selected plan", plan.request(side))?;
    Ok((plan, readback))
}

pub fn matches_source(install: &Approval, expected: &[u8]) -> bool {
    install.operation == Operation::Install
        && expected.len() == backup::SIZE
        && Sha256::digest(expected)[..] == install.before
}

pub fn check_source(
    port: &mut (impl Read + Write),
    side: Side,
    install: &Approval,
    expected: &[u8],
) -> io::Result<()> {
    if !matches_source(install, expected) {
        return Err(io::Error::other("Unexpected scanner reference"));
    }
    let (_, readback) = inspect_source(port, side, core::slice::from_ref(install), install)?;
    port.write_all(&[0; 40]).map_err(|error| {
        io::Error::new(
            error.kind(),
            std::format!("cancelling after source read: {error}"),
        )
    })?;
    if readback != expected {
        return Err(io::Error::other("Scanner differs from reference"));
    }
    Ok(())
}

pub fn catalogue_matches(plans: &[Approval], expected: &[u8]) -> bool {
    let (hashes, extra) = expected.as_chunks::<32>();
    extra.is_empty()
        && !plans.is_empty()
        && plans
            .iter()
            .flat_map(|p| {
                p.plan.pages[..p.span() / PAGE_SIZE].iter().copied().chain([
                    p.plan.body,
                    p.before,
                    p.after,
                    p.package,
                ])
            })
            .eq(hashes.iter().copied())
}
