use core::sync::atomic::{AtomicBool, Ordering};
use embassy_nrf::{
    interrupt::{self, InterruptExt, Priority, typelevel},
    pac,
    usb::vbus_detect::SoftwareVbusDetect,
};
use embassy_sync::once_lock::OnceLock;

pub static REMOVED: AtomicBool = AtomicBool::new(false);
static VBUS: OnceLock<SoftwareVbusDetect> = OnceLock::new();

pub struct InterruptHandler;

impl typelevel::Handler<typelevel::CLOCK_POWER> for InterruptHandler {
    unsafe fn on_interrupt() {
        let regs = pac::POWER;
        let removed = regs.events_usbremoved().read() != 0;
        let detected = regs.events_usbdetected().read() != 0;
        let ready = regs.events_usbpwrrdy().read() != 0;
        if removed {
            REMOVED.store(true, Ordering::Relaxed);
            regs.events_usbremoved().write_value(0);
        }
        if detected {
            regs.events_usbdetected().write_value(0);
        }
        if ready {
            regs.events_usbpwrrdy().write_value(0);
        }
        if (removed || detected || ready)
            && let Some(vbus) = VBUS.try_get()
        {
            let status = regs.usbregstatus().read();
            vbus.detected(status.vbusdetect());
            if status.vbusdetect() && status.outputrdy() {
                vbus.ready();
            }
        }
    }
}

pub fn init(
    _irq: impl typelevel::Binding<typelevel::CLOCK_POWER, InterruptHandler>,
) -> &'static SoftwareVbusDetect {
    let vbus = VBUS.get_or_init(|| {
        let status = pac::POWER.usbregstatus().read();
        SoftwareVbusDetect::new(
            status.vbusdetect(),
            status.vbusdetect() && status.outputrdy(),
        )
    });
    interrupt::CLOCK_POWER.set_priority(Priority::P6);
    pac::POWER.intenset().write(|w| {
        w.set_usbdetected(true);
        w.set_usbremoved(true);
        w.set_usbpwrrdy(true);
    });
    // The detector is initialised and the binding installs our sole event owner.
    unsafe { interrupt::CLOCK_POWER.enable() };
    vbus
}
