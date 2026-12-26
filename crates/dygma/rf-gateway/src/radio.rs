use super::Gateway;
use dygma_protocol::{MAX_RF_SIZE, Side, rf::Address};

#[derive(Debug, PartialEq, Eq)]
pub enum StartError {
    Config,
    Host,
    Channels,
    Address,
    Power,
    Enable,
    Open(Side),
}

pub struct Radio<'a> {
    gateway: &'a mut Gateway,
    address: Option<Address>,
}

#[must_use = "keep servicing the gateway until reset"]
pub struct Stopping<'a> {
    gateway: &'a mut Gateway,
}

impl Stopping<'_> {
    pub fn poll(&mut self) {
        unsafe { (self.gateway.poll)() }
    }
}

impl<'a> Radio<'a> {
    /// # Safety
    /// Install callbacks, reserve radio peripherals, hold HFCLK and exclude BLE
    /// before calling. Retain reservations until reset even if startup fails.
    pub unsafe fn start(
        gateway: &'a mut Gateway,
        power_dbm: Option<u8>,
        channels_ready: impl FnOnce() -> bool,
    ) -> Result<Self, StartError> {
        check(unsafe { (gateway.init_host)() }).map_err(|_| StartError::Host)?;
        if !channels_ready() {
            return Err(StartError::Channels);
        }
        let address = unsafe { (gateway.suggest_address)() };
        let configured = Address::new(address).ok_or(StartError::Address)?;
        check(unsafe { (gateway.set_address)(address) }).map_err(|_| StartError::Address)?;
        if let Some(dbm) = power_dbm {
            check(unsafe { (gateway.set_power)(u32::from(dbm)) }).map_err(|_| StartError::Power)?;
        }
        check(unsafe { (gateway.enable)() }).map_err(|_| StartError::Enable)?;
        for side in [Side::Left, Side::Right] {
            check(unsafe { (gateway.open)(pipe(side)) }).map_err(|_| StartError::Open(side))?;
        }
        Ok(Self {
            gateway,
            address: Some(configured),
        })
    }

    pub fn address(&self) -> Option<Address> {
        self.address
    }

    pub fn poll(&mut self) {
        unsafe { (self.gateway.poll)() }
    }

    /// The first poll lets a newly enabled gateway accept disable. Keep the
    /// peripherals and clock reserved until reset, including on failure.
    pub fn stop(mut self) -> Result<Stopping<'a>, u32> {
        self.poll();
        check(unsafe { (self.gateway.disable)() })?;
        let mut stopping = Stopping {
            gateway: self.gateway,
        };
        stopping.poll();
        Ok(stopping)
    }

    /// # Safety
    /// The gateway must be initialised with both scanner pipes open and remain
    /// active for the borrow. Serialise calls with the vendor poll loop.
    pub unsafe fn new(gateway: &'a mut Gateway) -> Self {
        Self {
            gateway,
            address: None,
        }
    }
}

fn pipe(side: Side) -> u32 {
    match side {
        Side::Left => 1,
        Side::Right => 2,
    }
}

fn check(result: u32) -> Result<(), u32> {
    if result == 0 { Ok(()) } else { Err(result) }
}

impl dygma_protocol::rf::Radio for Radio<'_> {
    type Error = u32;

    fn read(&mut self, side: Side, buffer: &mut [u8]) -> Result<usize, u32> {
        let id = pipe(side);
        let mut used = 0;
        check(unsafe { (self.gateway.used)(id, &mut used) })?;
        let len = buffer.len().min(usize::from(used));
        if len > 0 {
            check(unsafe { (self.gateway.receive)(id, buffer.as_mut_ptr(), len as u16) })?;
        }
        Ok(len)
    }

    fn free(&mut self, side: Side) -> Result<usize, u32> {
        let mut free = 0;
        check(unsafe { (self.gateway.free)(pipe(side), &mut free) })?;
        Ok(free.into())
    }

    fn send(&mut self, side: Side, frame: &[u8]) -> Result<(), u32> {
        let mut buffer = [0; MAX_RF_SIZE];
        if frame.is_empty() || frame.len() > buffer.len() {
            return Err(1);
        }
        buffer[..frame.len()].copy_from_slice(frame);
        check(unsafe { (self.gateway.send)(pipe(side), buffer.as_mut_ptr(), frame.len() as u16) })
    }
}
