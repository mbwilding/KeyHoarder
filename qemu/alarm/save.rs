const PROFILE_REPLY: usize = 0x180000;

fn profile_capture(offset: usize, bytes: &[u8]) {
    if get(PROFILE_REPLY) == 0 {
        return capture(offset, bytes);
    }
    let start = get(PROFILE_REPLY) as usize;
    assert!(offset + bytes.len() <= get(PROFILE_REPLY + 4) as usize);
    let expected =
        unsafe { core::slice::from_raw_parts((start + offset) as *const u8, bytes.len()) };
    assert!(bytes == expected, "profile CDC mismatch at {offset}");
}

fn profile_commands(thread: &'static Executor, bus: &usb::Traffic, cold: bool) {
    let mut at = 0x152000usize;
    let mut next = || {
        let length = unsafe { core::ptr::read_unaligned(at as *const u32) } as usize;
        assert!(length > 0 && length <= 32768);
        let bytes = unsafe { core::slice::from_raw_parts((at + 4) as *const u8, length) };
        at += length + 4;
        bytes
    };
    if cold {
        next();
        next();
    }
    let input = next();
    let reply = next();
    put(PROFILE_REPLY, reply.as_ptr() as u32);
    put(PROFILE_REPLY + 4, reply.len() as u32);
    bus.output_len.set(0);
    bus.input.set(input);
    for _ in 0..8192 {
        USB_WAKE.wake();
        service(thread, true);
        if bus.output_len.get() == reply.len() && bus.input.get().is_empty() {
            put(PROFILE_REPLY, 0);
            return;
        }
    }
    panic!("profile stream stalled");
}

fn save_test(thread: &'static Executor, id: u32) -> ! {
    let top = cortex_m::register::msp::read() as usize;
    let floor = top - 96000;
    assert!(floor > 0x20050000);
    for addr in (floor..top - 256).step_by(4) {
        put(addr, 0xabadcafe);
    }
    const START: usize = 0x75000;
    const END: usize = 0x77000;
    const EXPECTED: usize = 0x150000;
    const READY: usize = 0x2000c400;
    const VBUS: usize = 0x20007438;
    settings_fixture(34);
    put(0xffc, 0x7e000);
    put(0x20008018, u32::MAX);
    put(READY, 1);
    for addr in (0x7f000..0x80000).step_by(4) {
        put(addr, u32::MAX);
    }
    put(START - 4, 0xabcddcba);
    let neighbour = get(END) ^ u32::from(id == 55);
    match id {
        44 => put(END - 4, 0xfffffffe),
        48 | 49 => {
            for offset in (0..8192).step_by(4) {
                put(START + offset, get(EXPECTED + offset));
            }
            if id == 49 {
                put(START, get(START) ^ 1);
            }
        }
        50 => put(0xff8, 0x75000),
        51 => put(0x20008014, 0x75000),
        52 => put(0xffc, 0x76000),
        55 => put(0x77000, get(0x77000) ^ 1),
        _ => (),
    }
    let bus = cortex_m::singleton!(: usb::Traffic = usb::Traffic {
        verify_cdc: Some(profile_capture), ..Default::default()
    })
    .unwrap();
    bus.configurations.set(1);
    thread.spawner().spawn(wired(Some(bus)).unwrap());
    service(thread, false);
    let ask = |cmd, reply: &[u8]| check_pages(thread, bus, cmd, reply);
    let status: &[u8] = match id {
        44 | 49 => b"occupied ",
        48 => b"loaded ",
        50..=52 | 55 => b"disabled ",
        _ => b"ready ",
    };
    ask(b"settings.save\n", status);
    ask(b"settings.save confirm 1\n", b"");
    ask(b"settings.save\n", status);
    if status != b"ready " {
        ask(b"settings.save confirm\n", status);
        if id == 48 {
            profile_commands(thread, bus, true);
        }
    } else {
        if id != 43 {
            profile_commands(thread, bus, false);
        }
        if id == 45 {
            put(END - 4, 0xabcdef01);
        }
        ask(b"settings.save confirm\n", b"pending ");
        bus.output_len.set(0);
        bus.input.set(b"settings.save\n");
        let mut previous = 0;
        let mut injected = false;
        let mut turns = 0;
        for turn in 1..=4096 {
            USB_WAKE.wake();
            service(thread, true);
            let mut written = 0;
            for addr in (START..END).step_by(4) {
                if get(addr) != u32::MAX {
                    written += 1;
                }
            }
            if id != 45 {
                assert!(written <= previous + 1);
            }
            previous = written;
            if !injected && written >= 16 {
                assert_eq!(get(START), u32::MAX);
                match id {
                    46 => put(VBUS, 1),
                    54 => put(0x2000d100, 1),
                    47 => {
                        let addr = (START + 4..END)
                            .step_by(4)
                            .find(|&at| get(at) != u32::MAX)
                            .unwrap();
                        put(addr, get(addr) ^ 1);
                    }
                    _ => (),
                }
                injected = true;
            }
            if get(START) != u32::MAX {
                assert!(matches!(id, 42 | 53));
                if id == 53 {
                    put(START, get(EXPECTED) ^ 1);
                } else {
                    for offset in (0..8192).step_by(4) {
                        assert!(get(START + offset) == get(EXPECTED + offset));
                    }
                }
            }
            if bus.output_len.get() > 0 {
                turns = turn;
                break;
            }
        }
        assert!(turns > 0);
        let expected: &[u8] = match id {
            42 => b"verified ",
            43 => b"mismatch ",
            45 => b"occupied ",
            46 | 47 | 53 | 54 => b"failed ",
            _ => unreachable!(),
        };
        let bytes =
            unsafe { core::slice::from_raw_parts(REPLY as *const u8, bus.output_len.get()) };
        assert_eq!(bytes.strip_suffix(b"\r\n.\r\n").unwrap(), expected);
        if matches!(id, 42 | 46 | 47) {
            assert!(injected);
        }
        if matches!(id, 46 | 54) {
            assert_eq!(previous, 16);
        }
        if id == 43 {
            assert_eq!(previous, 0);
        }
        if id == 45 {
            assert_eq!(previous, 1);
            assert_eq!(get(END - 4), 0xabcdef01);
        }
        if id == 42 {
            assert!(get(START) == get(EXPECTED));
            ask(b"settings.save confirm\n", b"verified ");
        } else if id == 53 {
            assert!(get(START) != get(EXPECTED));
        } else {
            assert_eq!(get(START), u32::MAX);
        }
        print(format_args!(
            "save {id} paired turns {turns} nonblank words {previous}"
        ));
    }
    assert_eq!(get(START - 4), 0xabcddcba);
    assert_eq!(get(END), neighbour);
    assert_eq!(get(0x2000c504), 0);
    assert_eq!(get(0x2000c508), 0);
    assert_eq!(get(0x7f000), u32::MAX);
    let lowest = (floor..top - 256)
        .step_by(4)
        .find(|&addr| get(addr) != 0xabadcafe)
        .unwrap();
    print(format_args!(
        "stack watermark {} bytes below case entry",
        top - lowest
    ));
    print(format_args!("alarm {id} passed first save"));
    passed()
}
