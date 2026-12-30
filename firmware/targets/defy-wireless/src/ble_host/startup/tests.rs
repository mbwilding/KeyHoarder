use super::*;
use dygma_device::defy::memory;

#[test]
fn all_interrupts_and_priorities_match_the_sdk() {
    for n in 0..48 {
        let reserved = matches!(n, 0 | 1 | 8 | 11..=15 | 22 | 25 | 30);
        let bit = 1u64 << n;
        let mut state = State {
            pending: bit,
            ..Default::default()
        };
        assert_eq!(state.check().is_err(), reserved);
        state.pending = 0;
        state.enabled = bit;
        for priority in 0..=8 {
            state.priorities[n] = priority;
            let expected = if reserved {
                Err(Conflict::Interrupt(n as u8))
            } else if matches!(priority, 0 | 1 | 4 | 8) {
                Err(Conflict::Priority(n as u8))
            } else {
                Ok(())
            };
            assert_eq!(state.check(), expected);
        }
    }
    let mut state = State::default();
    for n in [0, 4, 17, 35, 39] {
        state.enabled |= 1 << n;
        state.priorities[n] = if n == 39 { 2 } else { 6 };
    }
    assert_eq!(state.check(), Err(Conflict::Interrupt(0)));
    state.enabled &= !1;
    assert_eq!(state.check(), Ok(()));
}

#[test]
fn reserved_channels_are_unavailable_even_inside_an_application_group() {
    for channel in 0..32 {
        let bit = 1 << channel;
        let state = State {
            channels: bit,
            ..Default::default()
        };
        assert_eq!(state.check().is_ok(), channel < 17);
        for i in 0..6 {
            let mut state = State::default();
            state.groups[i] = bit;
            assert_eq!(state.check().is_ok(), i < 4 && channel < 17);
        }
    }
}

struct Driver<'a> {
    calls: &'a mut usize,
    fail_at: usize,
    required: u32,
}

impl Driver<'_> {
    fn next(&mut self) -> Result<(), usize> {
        *self.calls += 1;
        if self.fail_at == *self.calls {
            Err(*self.calls)
        } else {
            Ok(())
        }
    }
}

impl Backend for Driver<'_> {
    type Error = usize;
    fn enable_softdevice(&mut self, lf_clock: [u8; 4]) -> Result<(), usize> {
        assert_eq!(lf_clock, [0, 16, 2, 1]);
        self.next()
    }
    fn enable_events(&mut self, irq: u8) -> Result<(), usize> {
        assert_eq!(irq, 22);
        self.next()
    }
    fn configure(&mut self, id: u32, cfg: &Config, ram_base: u32) -> Result<(), usize> {
        assert_eq!(ram_base, 0x20005978);
        let mut words = [0; 3];
        for (value, bytes) in words.iter_mut().zip(cfg.0.as_chunks::<4>().0) {
            *value = u32::from_le_bytes(*bytes);
        }
        assert_eq!(
            (id, words),
            [
                (32, [0x10001, 6, 0]),
                (64, [257, 0, 0]),
                (35, [0xf70001, 0, 0]),
                (1, [u32::from(keyboard_s140::VENDOR_UUIDS), 0, 0]),
                (161, [2400, 0, 0]),
                (160, [0; 3])
            ][*self.calls - 2]
        );
        self.next()
    }
    fn enable_ble(&mut self, ram_base: &mut u32) -> Result<(), usize> {
        assert_eq!(*ram_base, 0x20005978);
        *ram_base = self.required;
        self.next()
    }
}

#[test]
fn no_stack_calls_before_validating_resources_and_bond_pages() {
    assert_eq!(memory::BONDS, 0x6c000..0x6f000);
    assert_eq!(memory::APP_LIMIT + memory::PAGE, memory::BONDS.start);
    assert_eq!(memory::BONDS.end + 2 * memory::SLOT_SIZE, 0x75000);
    let mut calls = 0;
    for (state, storage, error) in [
        (
            State::default(),
            Storage::Pages(0x72000..0x75000),
            Conflict::Storage,
        ),
        (
            State::default(),
            Storage::Pages(0x6c000..0x70000),
            Conflict::Storage,
        ),
        (
            State {
                enabled: 1,
                ..Default::default()
            },
            Storage::Volatile,
            Conflict::Interrupt(0),
        ),
    ] {
        let driver = Driver {
            calls: &mut calls,
            fail_at: 0,
            required: RAM_BASE,
        };
        assert_eq!(
            Resources.start(driver, storage, &state).err(),
            Some(Failure::Conflict(error))
        );
    }
    assert_eq!(calls, 0);
}

#[test]
fn every_stack_error_stops_startup_and_ram_must_fit_below_the_rf_host() {
    assert_eq!(size_of::<Config>(), 12);
    assert_eq!(align_of::<Config>(), 4);
    for fail_at in 0..=9 {
        let mut calls = 0;
        let driver = Driver {
            calls: &mut calls,
            fail_at,
            required: RAM_BASE,
        };
        let result = Resources.start(driver, Storage::Pages(memory::BONDS), &State::default());
        if fail_at == 0 {
            let running = result.unwrap();
            assert!(running.link(1).is_some());
            assert_eq!(calls, 9);
        } else {
            assert!(result.is_err());
            assert_eq!(calls, fail_at);
        }
    }
    for required in [0, RAM_BASE + 4, 0x20009400] {
        let driver = Driver {
            calls: &mut 0,
            fail_at: 0,
            required,
        };
        assert_eq!(
            Resources
                .start(driver, Storage::Volatile, &State::default())
                .err(),
            Some(Failure::Ram(required))
        );
    }
}
