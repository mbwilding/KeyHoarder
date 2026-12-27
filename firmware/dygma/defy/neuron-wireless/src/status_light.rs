//! Wireless Neuron status LED levels in green, red order.
use crate::Events;

pub const LEVEL: u16 = 20;
const PERIOD_MS: u32 = 5000;

#[derive(Default)]
pub struct StatusLight {
    last_awake: u32,
}

impl StatusLight {
    pub fn levels(&mut self, now: u32, connected: bool, events: &Events) -> [u16; 2] {
        if !connected {
            self.last_awake = now;
            return [LEVEL / 2, LEVEL];
        }
        let level = if events.keyboard.borrow().idle.sleeping() {
            let phase = now.wrapping_sub(self.last_awake) % PERIOD_MS;
            let distance = phase.min(PERIOD_MS - phase);
            LEVEL - (distance / 64).min(16) as u16
        } else {
            self.last_awake = now;
            LEVEL
        };
        if events.battery_low() {
            [0, level]
        } else {
            [level, 0]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dygma_split_link::wired::Telemetry;

    #[test]
    fn only_sleep_fades_and_the_bluetooth_prompt_overrides_battery_warnings() {
        let events = Events::new();
        let mut led = StatusLight::default();
        let mut telemetry = Telemetry::new();
        telemetry.left.connected = true;
        telemetry.left.status = Some(0);
        telemetry.left.level = Some(20);
        events.set_telemetry(telemetry);
        events.keyboard.borrow_mut().idle.configure(0, 60, Some(60));
        let tick = |now, wired| {
            events
                .keyboard
                .borrow_mut()
                .tick_idle(now, wired, |out| events.output(out));
        };
        tick(60_001, false);
        assert!(events.display.borrow().disabled());
        assert_eq!(led.levels(60_001, true, &events), [0, LEVEL]);
        tick(120_001, false);
        assert_eq!(led.levels(120_001, true, &events), [0, LEVEL]);
        tick(120_002, false);
        for (elapsed, level) in [(512, 12), (1024, 4), (2500, 4), (4488, 12), (5000, LEVEL)] {
            assert_eq!(led.levels(120_001 + elapsed, true, &events), [0, level]);
        }
        assert_eq!(led.levels(127_501, false, &events), [LEVEL / 2, LEVEL]);
        tick(130_000, true);
        assert_eq!(led.levels(130_000, true, &events), [0, LEVEL]);
        telemetry.left.status = Some(1);
        events.set_telemetry(telemetry);
        assert_eq!(led.levels(130_001, true, &events), [LEVEL, 0]);
    }
}
