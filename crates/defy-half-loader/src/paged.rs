//! Page transfers for scanner applications larger than the Neuron staging buffer.
use crate::{
    BASE, BLOCK, Bus, Error, Image, PAGE, Side, address, backup, compare_block, inspect, region,
    write_block,
};
use sha2::{Digest, Sha256};

#[cfg(all(feature = "host", not(target_os = "none")))]
pub mod client;

pub const PAGE_SIZE: usize = PAGE;
pub fn product(side: Side) -> &'static str {
    match side {
        Side::Left => "Defy left paged",
        Side::Right => "Defy right paged",
    }
}

pub fn page_tag(side: Side, index: u8) -> [u8; 8] {
    let mut command = crate::rescue::tag(side, *b"PAGE-0-R");
    command[5] = index;
    command
}

#[cfg(target_os = "none")]
const MAX_SPAN: usize = 10 * PAGE;
#[cfg(not(target_os = "none"))]
const MAX_SPAN: usize = 13 * PAGE;
const CAPACITY: usize = if cfg!(target_os = "none") {
    MAX_SPAN
} else {
    backup::SIZE
};

pub fn launch(bus: &mut impl Bus, side: Side) -> Result<(), Error> {
    bus.write(address(side), b"F")
}

pub struct Plan {
    pages: [[u8; 32]; CAPACITY / PAGE],
    length: usize,
    body: [u8; 32],
}

impl Plan {
    pub fn from_image(image: &Image<'_>) -> Result<Self, Error> {
        Self::for_bytes(image.0)
    }

    fn for_bytes(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > CAPACITY {
            return Err(Error::Layout);
        }
        let mut pages = [[0; 32]; CAPACITY / PAGE];
        for (dst, page) in pages.iter_mut().zip(bytes.chunks(PAGE)) {
            *dst = Sha256::digest(page).into();
        }
        let mut hash = Sha256::new();
        hash.update(&bytes[BLOCK..]);
        for _ in (bytes.len()..bytes.len().next_multiple_of(PAGE)).step_by(BLOCK) {
            hash.update([255; BLOCK]);
        }
        Ok(Self {
            pages,
            length: bytes.len(),
            body: hash.finalize().into(),
        })
    }

    pub fn begin<'a, B: Bus>(
        &'a self,
        bus: &'a mut B,
        side: Side,
    ) -> Result<Transfer<'a, B>, Error> {
        let mut snapshot = inspect(bus, side);
        snapshot.info[3] = backup::LOADER[3];
        if snapshot.fault.is_some() || snapshot.info != backup::LOADER {
            return Err(Error::Layout);
        }
        Ok(Transfer {
            plan: self,
            bus,
            addr: address(side),
            offset: 0,
            seal: [0; BLOCK],
        })
    }
}

pub struct Transfer<'a, B> {
    plan: &'a Plan,
    bus: &'a mut B,
    addr: u8,
    offset: usize,
    seal: [u8; BLOCK],
}

impl<B: Bus> Transfer<'_, B> {
    pub fn push(mut self, offset: usize, page: &[u8]) -> Result<Self, Error> {
        if offset != self.offset
            || offset >= self.plan.length
            || page.len() != PAGE.min(self.plan.length - offset)
            || Sha256::digest(page)[..] != self.plan.pages[offset / PAGE]
        {
            return Err(Error::Image);
        }
        let start = BASE + offset as u32;
        self.bus.write(self.addr, b"E")?;
        self.bus.write(self.addr, &region(start, PAGE))?;
        let mut done = [0];
        self.bus.read_exact(self.addr, &mut done)?;
        if done != [1] {
            return Err(Error::Erase);
        }
        for block in page.as_chunks::<BLOCK>().0 {
            if self.offset == 0 {
                self.seal = *block;
                compare_block(self.bus, self.addr, 0, &[255; BLOCK])?;
            } else {
                write_block(self.bus, self.addr, BASE + self.offset as u32, block)?;
            }
            self.offset += BLOCK;
        }
        Ok(self)
    }

    pub fn finish(self) -> Result<(), Error> {
        if self.offset != self.plan.length {
            return Err(Error::Image);
        }
        let mut hash = Sha256::new();
        let mut block = [0; BLOCK];
        for offset in (BLOCK..self.offset.next_multiple_of(PAGE)).step_by(BLOCK) {
            self.bus.write(self.addr, b"R")?;
            self.bus
                .write(self.addr, &region(BASE + offset as u32, BLOCK))?;
            self.bus.read_exact(self.addr, &mut block)?;
            hash.update(block);
        }
        if hash.finalize()[..] != self.plan.body {
            return Err(Error::Readback);
        }
        write_block(self.bus, self.addr, BASE, &self.seal)?;
        compare_block(self.bus, self.addr, 0, &self.seal)?;
        self.bus.write(self.addr, b"V")?;
        let mut done = [0];
        self.bus.read_exact(self.addr, &mut done)?;
        if done != [1] {
            return Err(Error::Validate);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Install,
    Stock,
    Wired,
}

pub struct Approval {
    plan: Plan,
    package: [u8; 32],
    before: [u8; 32],
    after: [u8; 32],
    operation: Operation,
}

impl Approval {
    pub fn install(
        image: &Image<'_>,
        before: [u8; 32],
        after: [u8; 32],
        package: [u8; 32],
    ) -> Result<Self, Error> {
        if image.0.len() <= crate::rescue::WINDOW
            || image.0.len() > MAX_SPAN
            || Sha256::digest(image.0)[..] != package
        {
            return Err(Error::Image);
        }
        Ok(Self {
            plan: Plan::from_image(image)?,
            package,
            before,
            after,
            operation: Operation::Install,
        })
    }

    #[cfg(all(feature = "host", not(target_os = "none")))]
    pub fn wired_return(&self, saved: &[u8], interrupted: &[u8]) -> Result<Plan, Error> {
        let approval = self.wired(saved)?;
        if interrupted.get(self.span()..) != Some(&saved[self.span()..]) {
            return Err(Error::Readback);
        }
        Ok(approval.plan)
    }

    pub fn wired(&self, saved: &[u8]) -> Result<Self, Error> {
        if self.operation != Operation::Install
            || saved.len() != backup::SIZE
            || Sha256::digest(saved)[..] != self.before
        {
            return Err(Error::Image);
        }
        let span = self.span();
        let window = &saved[..crate::rescue::WINDOW];
        let length = crate::word(window, 16) as usize;
        if length > window.len() - PAGE {
            return Err(Error::Image);
        }
        let end = (PAGE + length).next_multiple_of(BLOCK);
        Image::parse(&window[..end])?;
        if window[end..].iter().any(|&b| b != 255) {
            return Err(Error::Image);
        }
        Ok(Self {
            plan: Plan::for_bytes(&saved[..span])?,
            package: self.package,
            before: Sha256::digest(&saved[span..]).into(),
            after: self.before,
            operation: Operation::Wired,
        })
    }

    pub fn restore(&self, stock: &[u8], digest: [u8; 32]) -> Result<Self, Error> {
        if self.operation != Operation::Install
            || stock.len() != backup::SIZE
            || Sha256::digest(stock)[..] != digest
        {
            return Err(Error::Image);
        }
        backup::verify(stock, &stock[..backup::PACKAGE])?;
        let span = self.span();
        Ok(Self {
            plan: Plan::for_bytes(&stock[..span])?,
            package: self.package,
            before: Sha256::digest(&stock[span..]).into(),
            after: digest,
            operation: Operation::Stock,
        })
    }

    pub fn span(&self) -> usize {
        self.plan.length.next_multiple_of(PAGE)
    }

    pub fn length(&self) -> usize {
        self.plan.length
    }

    fn command(&self, side: Side, op: [u8; 8]) -> [u8; 40] {
        let mut request = [0; 40];
        request[..8].copy_from_slice(&crate::rescue::tag(side, op));
        request[8..].copy_from_slice(&self.package);
        request
    }

    pub fn request(&self, side: Side) -> [u8; 40] {
        self.command(
            side,
            match self.operation {
                Operation::Install => *b"PAGING-R",
                Operation::Stock => *b"RESTOR-R",
                Operation::Wired => *b"REWIRE-R",
            },
        )
    }

    pub fn confirm(&self, side: Side) -> [u8; 40] {
        self.command(
            side,
            match self.operation {
                Operation::Install => *b"WRITEP-R",
                Operation::Stock => *b"STOCKP-R",
                Operation::Wired => *b"WIREDP-R",
            },
        )
    }

    pub fn select<'a>(
        catalogue: &'a [Self],
        side: Side,
        request: &[u8],
    ) -> Result<&'a Self, Error> {
        let mut matches = catalogue
            .iter()
            .filter(|entry| entry.request(side) == request);
        let selected = matches.next().ok_or(Error::Image)?;
        if matches.next().is_some() {
            return Err(Error::Image);
        }
        Ok(selected)
    }

    pub fn narrow<'a>(&'a self, catalogue: &'a [Self], changed: usize) -> Result<&'a Self, Error> {
        if self.operation == Operation::Install {
            return Ok(self);
        }
        if changed == 0 {
            return Err(Error::Image);
        }
        let plan = catalogue
            .iter()
            .filter(|p| {
                p.operation == self.operation
                    && p.after == self.after
                    && (changed..=self.span()).contains(&p.span())
                    && p.plan.pages[..p.span() / PAGE] == self.plan.pages[..p.span() / PAGE]
            })
            .min_by_key(|p| p.span())
            .ok_or(Error::Image)?;
        if catalogue
            .iter()
            .filter(|p| {
                p.operation == self.operation && p.after == self.after && p.span() == plan.span()
            })
            .count()
            != 1
        {
            return Err(Error::Image);
        }
        Ok(plan)
    }

    pub fn audit(&self, after: bool) -> Audit<'_> {
        Audit {
            hash: Sha256::new(),
            pages: &self.plan.pages,
            changed: 0,
            skip: if !after && self.operation != Operation::Install {
                self.span()
            } else {
                0
            },
            offset: 0,
            expected: if after { self.after } else { self.before },
        }
    }

    pub fn begin<'a, B: Bus>(
        &'a self,
        bus: &'a mut B,
        side: Side,
    ) -> Result<Transfer<'a, B>, Error> {
        self.plan.begin(bus, side)
    }
}

pub struct Audit<'a> {
    pages: &'a [[u8; 32]],
    changed: usize,
    hash: Sha256,
    skip: usize,
    offset: usize,
    expected: [u8; 32],
}

impl Audit<'_> {
    pub fn block(&mut self, block: &[u8; BLOCK]) {
        self.hash.update(block);
        self.offset += BLOCK;
        if self.offset <= self.skip && self.offset.is_multiple_of(PAGE) {
            let page = core::mem::take(&mut self.hash).finalize();
            if page[..] != self.pages[self.offset / PAGE - 1] {
                self.changed = self.offset;
            }
        }
    }

    pub fn finish(self) -> Result<usize, Error> {
        if self.offset != backup::SIZE || self.hash.finalize()[..] != self.expected {
            return Err(Error::Readback);
        }
        Ok(self.changed)
    }
}
