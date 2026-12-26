//! Status LED. PWM1 repeats the last loaded levels without interrupts.
use core::sync::atomic::{AtomicU16, Ordering};
use embassy_nrf::pac;

const GREEN: usize = 10;
const RED: usize = 9;
const TOP: u16 = 2500;
const LEVEL: u16 = 20; // Stock green.

static LOW_TICKS: [AtomicU16; 4] = [
    AtomicU16::new(TOP - LEVEL),
    AtomicU16::new(TOP),
    AtomicU16::new(TOP),
    AtomicU16::new(TOP),
];

pub fn start() {
    if pac::UICR.nfcpins().read().protect() != pac::uicr::vals::Protect::Disabled {
        return;
    }
    let pwm = pac::PWM1;
    for (channel, pin) in [GREEN, RED].into_iter().enumerate() {
        pac::P0.outclr().write(|w| w.set_pin(pin, true));
        pac::P0.pin_cnf(pin).write(|w| {
            w.set_dir(pac::gpio::vals::Dir::Output);
            w.set_input(pac::gpio::vals::Input::Disconnect);
        });
        pwm.psel().out(channel).write(|w| w.0 = pin as u32);
    }
    pwm.enable().write(|w| w.set_enable(true));
    pwm.prescaler()
        .write(|w| w.set_prescaler(pac::pwm::vals::Prescaler::Div128));
    pwm.countertop().write(|w| w.set_countertop(TOP));
    pwm.decoder()
        .write(|w| w.set_load(pac::pwm::vals::Load::Individual));
    let sequence = pwm.dma().seq(0);
    sequence.ptr().write_value(LOW_TICKS.as_ptr() as u32);
    sequence.maxcnt().write(|w| w.0 = 4);
    load();
}

fn load() {
    pac::PWM1.tasks_dma().seq(0).start().write_value(1);
}

/// Orange without a host, red on a low battery, otherwise green.
pub fn show(connected: bool, low: bool) {
    let [green, red] = match (connected, low) {
        (false, _) => [LEVEL / 2, LEVEL],
        (true, true) => [0, LEVEL],
        (true, false) => [LEVEL, 0],
    };
    let changed = LOW_TICKS[0].swap(TOP - green, Ordering::Relaxed) != TOP - green;
    if (LOW_TICKS[1].swap(TOP - red, Ordering::Relaxed) != TOP - red) | changed {
        load();
    }
}
