use crate::pac::{RTC1, clock::Clock};

#[path = "selector.rs"]
mod selector;

fn select_rc() {
    if RTC1.prescaler().read().0 != 0 {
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
