use crate::{Api, Config, Radio, StartError};
use dygma_protocol::Side;

pub trait Host {
    fn millis() -> u32;
    fn allocate() -> Option<u8>;
    fn channels_ready() -> bool;
    fn connection(side: Side, online: bool);
}

extern "C" fn keep_clock() {}

extern "C" fn millis<H: Host>() -> u32 {
    H::millis()
}

unsafe extern "C" fn allocate<H: Host>(out: *mut u8) -> u32 {
    if out.is_null() {
        return 1;
    }
    let Some(channel) = H::allocate() else {
        return 1;
    };
    unsafe { out.write(channel) };
    0
}

extern "C" fn connection<H: Host, const ONLINE: bool>(pipe: u32) {
    match pipe {
        1 => H::connection(Side::Left, ONLINE),
        2 => H::connection(Side::Right, ONLINE),
        _ => (),
    }
}

impl Api {
    /// # Safety
    /// Call once with exclusive RF resources, working IRQ routes and BLE off.
    /// The board must keep the external HF clock and resources until reset.
    pub unsafe fn start<H: Host>(
        &mut self,
        power_dbm: Option<u8>,
    ) -> Result<Radio<'_>, StartError> {
        let config = Config {
            start: Some(keep_clock),
            stop: Some(keep_clock),
            allocate: Some(allocate::<H>),
            postpone: None,
            millis: Some(millis::<H>),
        };
        if unsafe { (self.init)(&config) } != 0 {
            return Err(StartError::Config);
        }
        unsafe {
            (self.gateway.disconnected)(connection::<H, false>);
            (self.gateway.connected)(connection::<H, true>);
            Radio::start(&mut self.gateway, power_dbm, H::channels_ready)
        }
    }
}
