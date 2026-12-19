const ENTRY_ID: usize = 0x2000e000;
const REQUEST_PAGE: usize = 0x7f000;

fn key_packet(thread: &'static Executor, side: u8, command: u8, bits: u8) {
    let port = usize::from(side == 2) ^ usize::from(get(ENTRY_ID) == 63);
    let frame = frames::frame(side, command, &[bits, 0, 0, 0, 0], 1);
    for data in [&[2, 1][..], &frame[..2 + SLOT_SIZE]] {
        put(BASE[port] + 0x400, 1);
        handoff::receive(port, data, false);
        put(PEND, MASK[port]);
        service(thread, false);
    }
}

fn reset_seen() -> bool {
    dygma_neuron_wireless::RESET_SEEN.load(core::sync::atomic::Ordering::SeqCst)
}

fn entry_test(thread: &'static Executor, id: u32) -> ! {
    put(ENTRY_ID, id);
    settings_fixture(34);
    put(0xffc, 0x7e000);
    put(0x20008018, u32::MAX);
    put(0x2000c400, 1);
    for addr in (0x75000..0x77000).step_by(4) {
        put(addr, addr as u32 ^ 0x12345678);
    }
    for addr in (REQUEST_PAGE..0x80000).step_by(4) {
        put(addr, u32::MAX);
    }
    if id == 67 {
        for (i, word) in [1, 16, 0x4ecb3738, 0].into_iter().enumerate() {
            put(REQUEST_PAGE + i * 4, word);
        }
    }
    let bus = cortex_m::singleton!(: usb::Traffic = usb::Traffic {
        verify: Some(capture), ..Default::default()
    })
    .unwrap();
    bus.configurations.set(1);
    thread.spawner().spawn(wired(Some(bus)).unwrap());
    service(thread, false);
    let Response::Description(description) = ask(thread, bus, Request::Describe) else {
        panic!("missing description")
    };
    assert_eq!(description.keyboard, dygma_device::defy::usb::PRODUCT);
    assert_eq!(description.firmware, keyboard_settings::VERSION);
    use config_protocol::{LoaderState as State, LoaderStep as Step};
    let ask = |step, state| expect(thread, bus, Request::Loader(step), Response::Loader(state));
    let reset_bus = || {
        usb::BUS_RESET.store(true, Ordering::SeqCst);
        USB_WAKE.wake();
        service(thread, false);
        assert!(!usb::BUS_RESET.load(Ordering::SeqCst));
    };
    let press = |side, bits| key_packet(thread, side, HAS_KEYS, bits);
    let mut requested = true;
    if id < 58 {
        ask(Step::Status, State::Confirmed);
        ask(Step::Confirm, State::Entering);
    } else {
        ask(Step::Status, State::KeyRequired);
        ask(Step::Confirm, State::Unavailable);
        if id == 59 {
            press(1, 1);
            ask(Step::Arm, State::Unavailable);
            press(1, 0);
        }
        ask(Step::Arm, State::Waiting);
        if id != 64 {
            put(COUNTER, 34);
            fire();
            service(thread, true);
        }
        match id {
            60 | 79 => {
                put(COUNTER, 30 * 32768 + 1);
                if id == 79 {
                    press(1, 1);
                }
                ask(Step::Status, State::KeyRequired);
                requested = false;
            }
            62 => {
                press(2, 1);
                press(1, 2);
                ask(Step::Status, State::Waiting);
                requested = false;
            }
            64 => {
                press(1, 1);
                ask(Step::Status, State::Waiting);
                requested = false;
            }
            75 | 76 => {
                if id == 76 {
                    press(1, 1);
                    ask(Step::Status, State::Confirmed);
                }
                reset_bus();
                bus.configurations.set(1);
                USB_WAKE.wake();
                service(thread, false);
                ask(Step::Status, State::KeyRequired);
                requested = false;
            }
            68 => {
                key_packet(thread, 1, 3, 0);
                ask(Step::Status, State::KeyRequired);
                requested = false;
            }
            _ => {
                let reports = bus.reports.get();
                press(1, 1);
                press(1, 1);
                if id != 78 {
                    press(1, 0);
                }
                ask(Step::Status, State::Confirmed);
                assert_eq!(reports, bus.reports.get());
                if id == 69 {
                    put(COUNTER, 30 * 32768 + 1);
                    ask(Step::Status, State::KeyRequired);
                    requested = false;
                }
            }
        }
        ask(
            Step::Confirm,
            if requested {
                State::Entering
            } else {
                State::Unavailable
            },
        );
    }
    match id {
        61 => put(0x20007438, 1),
        65 => put(0x2000d100, 1),
        66 => put(0x2000b400, 1),
        _ => (),
    }
    let initial = get(COUNTER);
    let start_passes = live().passes;
    let mut elapsed = 0;
    let cadence = match id {
        72 => 100,
        73 => 1024,
        74 => 0,
        _ => 33,
    };
    let masked = matches!(id, 71..=74);
    if requested {
        for tick in 1..=4096 {
            elapsed = tick;
            if !matches!(id, 57 | 70) {
                put(COUNTER, initial + tick);
            }
            let due = !masked && get(COUNTER) == get(CC);
            if id == 77 && tick == 3276 {
                reset_bus();
            }
            if due {
                fire();
            }
            let traffic = cadence != 0 && tick % cadence == 0;
            if due || traffic {
                service(thread, traffic);
            }
            if reset_seen() {
                break;
            }
        }
    }
    let success = matches!(id, 56 | 58 | 59 | 63 | 67 | 71..=73 | 78);
    print(format_args!(
        "entry {id} ticks {elapsed} passes {} reset {}",
        live().passes - start_passes,
        reset_seen()
    ));
    assert_eq!(reset_seen(), success);
    if success {
        assert_eq!(
            elapsed,
            if masked {
                3277u32.next_multiple_of(cadence)
            } else {
                3277
            }
        );
    }
    for offset in (0..4096).step_by(4) {
        let expected = if success {
            get(0x150000 + offset)
        } else {
            u32::MAX
        };
        assert_eq!(get(REQUEST_PAGE + offset), expected);
    }
    assert_eq!(
        get(0x2000c508),
        if id == 67 { REQUEST_PAGE as u32 } else { 0 }
    );
    for addr in (0x75000..0x77000).step_by(4) {
        assert_eq!(get(addr), addr as u32 ^ 0x12345678);
    }
    print(format_args!("alarm {id} passed entry"));
    passed()
}
