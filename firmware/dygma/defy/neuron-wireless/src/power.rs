mod mask;

use core::sync::atomic::{AtomicBool, Ordering};
use dygma_neuron_wireless::vbus::{PowerEvents, PowerStatus, Publish, SessionPower};
use embassy_nrf::{
    interrupt::{self, InterruptExt, Priority, typelevel},
    pac,
    usb::vbus_detect::SoftwareVbusDetect,
};
use embassy_sync::once_lock::OnceLock;

static REMOVED: AtomicBool = AtomicBool::new(false);
pub static PULLUP_REMOVED: AtomicBool = AtomicBool::new(false);
static VBUS: OnceLock<SoftwareVbusDetect> = OnceLock::new();

pub struct InterruptHandler;

impl typelevel::Handler<typelevel::CLOCK_POWER> for InterruptHandler {
    unsafe fn on_interrupt() {
        service_events();
    }
}

fn service_events() {
    let regs = pac::POWER;
    let events = PowerEvents {
        removed: regs.events_usbremoved().read() != 0,
        detected: regs.events_usbdetected().read() != 0,
        ready: regs.events_usbpwrrdy().read() != 0,
    };
    let status = events.handle(
        &REMOVED,
        |flags| {
            if flags.removed {
                PULLUP_REMOVED.store(true, Ordering::Relaxed);
                regs.events_usbremoved().write_value(0);
            }
            if flags.detected {
                regs.events_usbdetected().write_value(0);
            }
            if flags.ready {
                regs.events_usbpwrrdy().write_value(0);
            }
        },
        read_status,
    );
    if let (Some(status), Some(vbus)) = (status, VBUS.try_get()) {
        status.publish(vbus);
    }
}

pub fn live_power() -> PowerStatus {
    let status = read_status();
    if pac::POWER.events_usbremoved().read() == 0 {
        status
    } else {
        PowerStatus::default()
    }
}

fn read_status() -> PowerStatus {
    let status = pac::POWER.usbregstatus().read();
    PowerStatus::new(status.vbusdetect(), status.outputrdy())
}

pub fn init(
    _irq: impl typelevel::Binding<typelevel::CLOCK_POWER, InterruptHandler>,
) -> &'static SoftwareVbusDetect {
    let vbus = VBUS.get_or_init(|| {
        let status = read_status();
        SoftwareVbusDetect::new(status.present, status.ready)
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

pub struct Session;

impl SessionPower for Session {
    fn begin_session(&self) -> bool {
        mask::with_power_masked(|| {
            service_events();
            REMOVED.store(false, Ordering::Relaxed);
            live_power().present
        })
    }

    fn take_removal(&self) -> bool {
        let pending = pac::POWER.events_usbremoved().read() != 0;
        REMOVED.swap(false, Ordering::Relaxed) || pending
    }
}
