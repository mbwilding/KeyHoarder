//! RF peripheral ownership and callback state.

#[cfg(target_os = "none")]
use embassy_nrf::{
    Peri,
    peripherals::{EGU5, RADIO, TIMER3},
    ppi::{AnyConfigurableChannel, Channel},
};

#[cfg(target_os = "none")]
pub struct Resources {
    _radio: Peri<'static, RADIO>,
    _timer: Peri<'static, TIMER3>,
    _swi: Peri<'static, EGU5>,
    _ppi: [Peri<'static, AnyConfigurableChannel>; 3],
}

#[cfg(not(target_os = "none"))]
pub struct Resources;

#[must_use]
pub struct Reservation {
    resources: Resources,
    channels: [u8; 3],
    requests: usize,
}

impl Reservation {
    #[cfg(target_os = "none")]
    pub fn reserve(
        radio: Peri<'static, RADIO>,
        timer: Peri<'static, TIMER3>,
        swi: Peri<'static, EGU5>,
        ppi: [Peri<'static, AnyConfigurableChannel>; 3],
    ) -> Option<Self> {
        let channels = ppi.each_ref().map(|channel| channel.number() as u8);
        Self::new(
            Resources {
                _radio: radio,
                _timer: timer,
                _swi: swi,
                _ppi: ppi,
            },
            channels,
        )
    }

    #[cfg(not(target_os = "none"))]
    pub fn simulate(channels: [u8; 3]) -> Option<Self> {
        Self::new(Resources, channels)
    }

    fn new(resources: Resources, channels: [u8; 3]) -> Option<Self> {
        let [a, b, c] = channels;
        if a == b || b == c || a == c || channels.iter().any(|&ch| ch >= 20) {
            return None;
        }
        Some(Self {
            resources,
            channels,
            requests: 0,
        })
    }

    pub fn allocate(&mut self) -> Option<u8> {
        let next = self.channels.get(self.requests).copied();
        self.requests = self.requests.saturating_add(1);
        next
    }

    pub(crate) fn ready(&self) -> bool {
        self.requests == self.channels.len()
    }

    pub fn finish(self, gateway_result: u32) -> Option<Resources> {
        (gateway_result == 0 && self.ready()).then_some(self.resources)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preflight_accepts_only_distinct_programmable_channels() {
        let mut valid = 0;
        for a in 0..32 {
            for b in 0..32 {
                for c in 0..32 {
                    let channels = [a, b, c];
                    let plan = Reservation::simulate(channels);
                    let mask = (1u32 << a) | (1u32 << b) | (1u32 << c);
                    assert_eq!(plan.is_some(), mask.count_ones() == 3 && mask < 1 << 20);
                    if let Some(mut plan) = plan {
                        valid += 1;
                        assert_eq!(
                            channels.map(Some),
                            core::array::from_fn(|_| plan.allocate())
                        );
                        assert!(plan.finish(0).is_some());
                    }
                }
            }
        }
        assert_eq!(valid, 6840);
        assert!(Reservation::simulate([0, 1, 255]).is_none());
    }

    #[test]
    fn gateway_success_requires_exactly_three_allocations() {
        for result in [0, 1, 2, 3, u32::MAX] {
            for count in 0..=7 {
                let channels = [19, 0, 12];
                let mut plan = Reservation::simulate(channels).unwrap();
                for i in 0..count {
                    assert_eq!(plan.allocate(), channels.get(i).copied());
                }
                assert_eq!(plan.finish(result).is_some(), count == 3 && result == 0);
            }
        }
    }
}
