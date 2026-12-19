use crate::pac::{RTC1, clock::Clock};

#[path = "selector.rs"]
mod selector;

fn select_rc() {
    if RTC1.prescaler().read().0 != 0 {
        stop(Fault::Source);
    }
    const CC0: u32 = 1 << 16;
    if (RTC1.intenset().read().0 | RTC1.evten().read().0) & !CC0 != 0 {
        stop(Fault::Source);
    }
    RTC1.intenclr().write(|w| w.0 = CC0);
    RTC1.evtenclr().write(|w| w.0 = CC0);
    RTC1.tasks_stop().write_value(1);
    cortex_m::asm::delay(6_400);
    let count = RTC1.counter().read().0;
    cortex_m::asm::delay(6_400);
    if RTC1.counter().read().0 != count {
        stop(Fault::Source);
    }
    RTC1.events_compare(0).write_value(0);
    cortex_m::peripheral::NVIC::unpend(crate::pac::Interrupt::RTC1);
    if RTC1.intenset().read().0 != 0
        || RTC1.evten().read().0 != 0
        || RTC1.events_compare(0).read() != 0
    {
        stop(Fault::Source);
    }
    // Only the isolated replay grants exclusive ownership.
    let result = selector::prepare(CLOCK, false, true, |phase, n| {
        if n != 0 {
            cortex_m::asm::delay(match phase {
                selector::Fault::Pending => 128_000,
                _ => 6_400,
            });
        }
    });
    if let Err(reason) = result {
        stop(match reason {
            selector::Fault::Lost => Fault::LostClock,
            selector::Fault::Owner | selector::Fault::Source => Fault::Source,
            _ => Fault::LowFrequency,
        });
    }
}
