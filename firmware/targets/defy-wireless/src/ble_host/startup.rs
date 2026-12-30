//! S140 7.2.0 startup contract for the Defy Wireless Neuron.
use super::Link;

pub const RAM_BASE: u32 = 0x2000_5978;
pub const EVENT_IRQ: u8 = 22;
pub const MTU: u16 = 247;
pub const CONNECTION_TAG: u8 = 1;
const STACK_IRQS: u64 = 0x4200_f903;
const STACK_PRIORITIES: u8 = 0x13;
const STACK_PPI: u32 = 0xfffe_0000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Conflict {
    Interrupt(u8),
    Priority(u8),
    Channels,
    Group(u8),
    Storage,
}

pub struct State {
    pub enabled: u64,
    pub pending: u64,
    pub priorities: [u8; 48],
    pub channels: u32,
    pub groups: [u32; 6],
}

impl Default for State {
    fn default() -> Self {
        Self {
            enabled: 0,
            pending: 0,
            priorities: [0; 48],
            channels: 0,
            groups: [0; 6],
        }
    }
}

impl State {
    pub fn check(&self) -> Result<(), Conflict> {
        let taken = (self.enabled | self.pending)
            & (STACK_IRQS | 1 << EVENT_IRQ | u64::MAX << self.priorities.len());
        if taken != 0 {
            return Err(Conflict::Interrupt(taken.trailing_zeros() as u8));
        }
        for (irq, &priority) in self.priorities.iter().enumerate() {
            if self.enabled & (1 << irq) != 0
                && (priority >= 8 || STACK_PRIORITIES & (1 << priority) != 0)
            {
                return Err(Conflict::Priority(irq as u8));
            }
        }
        if self.channels & STACK_PPI != 0 {
            return Err(Conflict::Channels);
        }
        for (i, group) in self.groups.iter().enumerate() {
            if group & STACK_PPI != 0 || (i >= 4 && *group != 0) {
                return Err(Conflict::Group(i as u8));
            }
        }
        Ok(())
    }

    #[cfg(target_os = "none")]
    pub fn read(nvic: &cortex_m::peripheral::NVIC) -> Self {
        use embassy_nrf::pac::PPI;
        Self {
            enabled: u64::from(nvic.iser[0].read()) | u64::from(nvic.iser[1].read()) << 32,
            pending: u64::from(nvic.ispr[0].read()) | u64::from(nvic.ispr[1].read()) << 32,
            priorities: core::array::from_fn(|i| nvic.ipr[i].read() >> 5),
            channels: PPI.chen().read().0,
            groups: core::array::from_fn(|i| PPI.chg(i).read().0),
        }
    }
}

#[cfg(target_os = "none")]
mod board;
#[cfg(target_os = "none")]
pub use board::Resources;

#[cfg(not(target_os = "none"))]
pub struct Resources;

#[repr(C, align(4))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Config(pub [u8; 12]);

const VENDOR_UUIDS: u8 = keyboard_s140::VENDOR_UUIDS;
const CONFIG: [(u32, Config); 6] = [
    (
        0x20,
        Config([CONNECTION_TAG, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0, 0]),
    ),
    (0x40, Config([1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])),
    (
        0x23,
        Config([CONNECTION_TAG, 0, MTU as u8, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    ),
    (
        0x01,
        Config([VENDOR_UUIDS, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    ),
    (0xa1, Config([0x60, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])),
    (0xa0, Config([0; 12])),
];

pub trait Backend {
    type Error;
    fn enable_softdevice(&mut self, lf_clock: [u8; 4]) -> Result<(), Self::Error>;
    fn enable_events(&mut self, irq: u8) -> Result<(), Self::Error>;
    fn configure(&mut self, id: u32, cfg: &Config, ram_base: u32) -> Result<(), Self::Error>;
    fn enable_ble(&mut self, ram_base: &mut u32) -> Result<(), Self::Error>;
}

pub enum Storage {
    Volatile,
    Pages(core::ops::Range<u32>),
}

impl Storage {
    pub fn check(&self) -> Result<(), Conflict> {
        if let Self::Pages(pages) = self
            && *pages != dygma_device::defy::memory::BONDS
        {
            return Err(Conflict::Storage);
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failure<E> {
    Conflict(Conflict),
    SoftDevice(E),
    Events(E),
    Config(u32, E),
    Ble(u32, E),
    Ram(u32),
}

#[must_use]
pub struct Enabled<B> {
    _resources: Resources,
    backend: B,
}

impl<B: Backend> Enabled<B> {
    pub fn stop<E>(self, disable: impl FnOnce(B) -> Result<(), E>) -> Result<Resources, E> {
        disable(self.backend)?;
        Ok(self._resources)
    }

    pub fn backend(&mut self) -> &mut B {
        &mut self.backend
    }

    pub fn link(&self, handle: u16) -> Option<Link> {
        Link::new(handle, MTU)
    }
}

impl Resources {
    /// After a stack call fails, restart before reusing any peripherals.
    pub fn start<B: Backend>(
        self,
        mut backend: B,
        storage: Storage,
        #[cfg(target_os = "none")] nvic: &cortex_m::peripheral::NVIC,
        #[cfg(not(target_os = "none"))] state: &State,
    ) -> Result<Enabled<B>, Failure<B::Error>> {
        #[cfg(target_os = "none")]
        let state = State::read(nvic);
        state.check().map_err(Failure::Conflict)?;
        storage.check().map_err(Failure::Conflict)?;
        backend
            .enable_softdevice([0, 16, 2, 1])
            .map_err(Failure::SoftDevice)?;
        backend.enable_events(EVENT_IRQ).map_err(Failure::Events)?;
        for (id, cfg) in CONFIG {
            backend
                .configure(id, &cfg, RAM_BASE)
                .map_err(|e| Failure::Config(id, e))?;
        }
        let mut required = RAM_BASE;
        backend
            .enable_ble(&mut required)
            .map_err(|e| Failure::Ble(required, e))?;
        if !(0x2000_0000..=RAM_BASE).contains(&required) {
            return Err(Failure::Ram(required));
        }
        Ok(Enabled {
            _resources: self,
            backend,
        })
    }
}

#[cfg(test)]
mod tests;
