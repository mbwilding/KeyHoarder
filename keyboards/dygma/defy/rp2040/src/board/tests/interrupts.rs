use super::*;

#[derive(Default)]
pub(super) struct Interrupts {
    pub(super) alarm: Option<u32>,
    pub(super) enabled: u32,
    pub(super) columns: bool,
    pub(super) ready_enabled: bool,
    pub(super) pulse: Option<u32>,
    pub(super) high: bool,
    pub(super) press: Option<u32>,
    pub(super) wakes: Vec<u32>,
}

pub(super) fn until(now: u32, event: u32) -> u32 {
    (event.wrapping_sub(now) as i32).max(0) as u32
}

impl Interrupts {
    pub(super) fn pressed(&self, now: u32) -> bool {
        self.press.is_some_and(|at| until(now, at) == 0)
    }

    pub(super) fn flags(&self, now: u32) -> u32 {
        assert!(self.ready_enabled);
        let rising = self.pulse.is_some_and(|at| until(now, at) == 0);
        0x48_0000 | (u32::from(self.high) << 1) | (u32::from(rising) << 3)
    }
}

impl idle::Wait for Model {
    fn wait(&mut self) {
        assert!(matches!(self.selected, None | Some(LED)), "slept in SPI");
        assert_eq!(self.irq.enabled, 1 | (1 << 11) | (1 << 13));
        let now = self.us.get();
        let mut delay = until(now, self.irq.alarm.unwrap());
        assert!((1..=100_000).contains(&delay));
        if let Some(start) = self.dma
            && self.stall.is_none()
        {
            delay = delay.min(until(now, start.wrapping_add(800)));
        }
        if self.irq.ready_enabled
            && let Some(pulse) = self.irq.pulse
        {
            delay = delay.min(until(now, pulse));
        }
        if self.irq.columns {
            assert_eq!(self.pins & 0x1f00, 0);
            if self.read(SIO + 4) as u8 != 0xff {
                delay = 0;
            } else if let Some(press) = self.irq.press {
                delay = delay.min(until(now, press));
            }
        }
        let wake = now.wrapping_add(delay);
        if let Some(bus) = &mut self.bus {
            bus.sleep = Some(wake);
            return;
        }
        if self.irq.press.take_if(|at| until(wake, *at) == 0).is_some() {
            self.held = true;
        }
        self.irq.wakes.push(wake);
        self.us.set(wake);
    }
}
