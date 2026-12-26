//! Check radio startup, reply queues, notifications and battery conversions.

use crate::{
    cpu::*,
    loader::SPI,
    rf_boot::{configure_bus, execute},
    stock::ring,
};
use std::{cell::Cell, rc::Rc};

const APP: u32 = 0x1c000;
const RETURN: u32 = 0x10000;
const BACKEND: u32 = 0x11000;
const CONTEXT: u32 = RAM + 0x100;
const REQUEST: u32 = RAM + 0x200;
const TX: u32 = RAM + 0x300;
const RX: u32 = RAM + 0x400;
const DATA: u32 = RAM + 0x500;
const OUTPUT: u32 = RAM + 0x700;
const REGISTRY: u32 = RAM + 0x388c;
const PIPES: u32 = RAM + 0x3ba8;

fn rom(offset: u32) -> u32 {
    APP + offset - 0x21a60
}

fn steps(uc: &mut Cpu, start: u32, stop: u32) {
    execute(uc, rom(start), rom(stop), 5000);
}

fn half(uc: &Unicorn<'_, ()>, address: u32) -> usize {
    usize::from(u16::from_le_bytes(uc.read(address, 2).try_into().unwrap()))
}

fn indices(uc: &mut Cpu, queue: u32, start: usize, n: usize, capacity: usize) {
    let values = [start, (start + n) % capacity, n, capacity - 1 - n];
    uc.write(
        queue + 10,
        &values.map(|v| (v as u16).to_le_bytes()).concat(),
    );
}

fn checksum(bytes: &[u8]) -> u16 {
    let mut crc = 0;
    for &byte in bytes {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x8000 == 0 { 0 } else { 0x1021 };
        }
    }
    crc
}

pub fn reply(command: u16, payload: &[u8]) -> Vec<u8> {
    let size = u16::try_from(payload.len() + 8).unwrap();
    let mut data = Vec::with_capacity(size.into());
    data.extend_from_slice(b"DS");
    data.extend(command.to_le_bytes());
    data.extend(size.to_le_bytes());
    data.extend_from_slice(payload);
    data.extend(checksum(&data).to_le_bytes());
    data
}

fn dispatch_to(uc: &mut Cpu, command: u16, argument: u32, stop: u32) {
    uc.write(REQUEST, &[0; 36]);
    uc.write(REQUEST + 2, &command.to_le_bytes());
    uc.put(REQUEST + 12, argument);
    uc.set(R0, CONTEXT);
    uc.set(R1, REQUEST);
    uc.set(LR, RETURN | 1);
    execute(uc, rom(0x25114), stop, 20000);
}

fn dispatch(uc: &mut Cpu, command: u16, argument: u32) {
    dispatch_to(uc, command, argument, RETURN);
}

fn fill(uc: &mut Cpu, start: usize, free: usize) -> Vec<u8> {
    let used = 256 - free;
    uc.write(OUTPUT, &[0xa5; 257]);
    uc.write(TX, &ring(OUTPUT, used));
    indices(uc, TX, start, used, 257);
    vec![0xa5; used]
}

fn verify(uc: &Cpu, start: usize, expected: &[u8], unread: usize, rx: u32) {
    assert_eq!(half(uc, rx + 14), unread, "RF bytes left");
    let used = half(uc, TX + 14);
    let output = uc.read(OUTPUT, 257);
    assert_eq!(used, expected.len(), "wrong reply length");
    assert_eq!(
        &output.repeat(2)[start..start + used],
        expected,
        "RF reply order"
    );
}

fn startup_bus(uc: &mut Cpu, gpio: u32) {
    let saved = uc.context_init().unwrap();
    let memory = uc.read(RAM, 0x8000);
    let spis = 0x4000_3000;
    let nvic = 0xe000_e000;
    for page in [spis, nvic] {
        uc.map(page, 0x1000, Prot::ALL);
    }
    for busy in [true, false] {
        uc.write(RAM, &memory);
        uc.context_restore(&saved).unwrap();
        uc.put(CONTEXT, RAM + 0x1600);
        uc.put(REQUEST, RAM + 0x1800);
        uc.write(uc.word(rom(0x2ba84)) + 4, &[busy.into()]);
        uc.set(R4, CONTEXT);
        uc.set(R5, REQUEST);
        uc.set(R10, 0);
        uc.write(spis, &[0xa5; 0x1000]);
        uc.write(gpio, &[0xa5; 0x1000]);
        configure_bus(
            uc,
            spis,
            gpio,
            rom(0x2cb30),
            rom(if busy { 0x2ce38 } else { 0x2ccf8 }),
            busy,
        );
        if busy {
            for page in [spis, gpio] {
                assert_eq!(uc.read(page, 0x1000), [0xa5; 0x1000], "busy SPI changed");
            }
        } else {
            steps(uc, 0x2ccf8, 0x2cd0a);
            assert_eq!(uc.word(spis + 0x554), 0, "application SPI format");
        }
    }
    for page in [spis, nvic] {
        uc.mem_unmap(page.into(), 0x1000).unwrap();
    }
    uc.write(gpio, &[0; 0x1000]);
    uc.write(RAM, &memory);
    uc.context_restore(&saved).unwrap();
    println!("Stock SPIS0 pin selection and busy peripheral checks passed");
}

fn startup_pin(uc: &mut Cpu, spi: u32, pin: u32, gpio: u32) {
    let saved = uc.context_init().unwrap();
    let driver = uc.word(rom(0x2ac78));
    uc.write(driver + 0x9e, &[1]);
    uc.write(driver + 0x68, &[0xff; 32]);
    uc.put(uc.word(rom(0x2ac7c)), pin);
    uc.set(R6, spi);
    uc.set(R10, 1);
    steps(uc, 0x2cd0a, 0x2cd2c);
    assert_eq!(uc.word(spi + 12), pin, "SPI ready pointer");
    assert_eq!(uc.read(spi + 8, 1), [1], "SPI signalling disabled");
    assert_eq!(uc.read(pin, 2), [0x10, 2], "ready output");
    assert_eq!(uc.word(gpio + 0x50c), 1 << 16, "ready initially low");
    assert_eq!(uc.word(gpio + 0x740), 3, "ready pin configuration");
    let outgoing = RAM + 0x1d00;
    uc.put(CONTEXT, spi);
    uc.put(spi + 24, outgoing);
    uc.write(outgoing, &ring(outgoing + 32, 0));
    uc.set(R9, CONTEXT);
    steps(uc, 0x2cdb6, 0x29b7c);
    assert_eq!(uc.reg(R1), 1, "initial transport state");
    assert_eq!(half(uc, outgoing + 14), 2, "initial status length");
    assert_eq!(uc.read(outgoing + 32, 2), [2, 0x82], "initial status");
    uc.context_restore(&saved).unwrap();
}

fn arm_spi(uc: &mut Cpu, spi: u32) {
    uc.set(R0, spi);
    uc.set(LR, RETURN | 1);
    execute(uc, uc.word(rom(0x29ecc)) & !1, RETURN, 5000);
}

fn startup_read(uc: &mut Cpu, spi: u32, gpio: u32, mask: u32, packet: &[u8], refill: bool) {
    let (incoming, outgoing, event) = (RAM + 0x1b00, RAM + 0x1d00, RAM + 0x1f00);
    uc.put(spi + 16, incoming);
    uc.put(spi + 24, outgoing);
    uc.write(outgoing, &ring(outgoing + 32, 0));
    let transfer = |uc: &mut Cpu, data: &[u8], state: u8, pending: bool, expected: &[u8]| {
        uc.write(incoming, &ring(incoming + 32, 0));
        uc.write(incoming + 32, data);
        uc.put(event + 4, data.len() as u32);
        uc.write(gpio + 0x508, &[0; 8]);
        let saved = uc.context_init().unwrap();
        uc.set(R0, spi);
        uc.set(R1, event);
        execute(uc, uc.word(rom(0x29ed0)) & !1, rom(0x29bc6), 5000);
        uc.context_restore(&saved).unwrap();
        assert_eq!(uc.word(gpio + 0x50c), mask, "completion clear");
        assert_eq!(uc.word(gpio + 0x508), 0, "early ready");
        assert_eq!(uc.read(spi, 1), [state], "transfer state");
        assert_eq!(
            uc.read(spi + 46, 1),
            [u8::from(pending)],
            "transfer pending"
        );
        let active = uc.word(spi + 24);
        assert_eq!(half(uc, active + 14), expected.len(), "reply size");
        assert_eq!(
            uc.read(uc.word(active + 4), expected.len()),
            expected,
            "reply"
        );
        arm_spi(uc, spi);
        assert_eq!(uc.read(spi, 1), [state + 1], "armed state");
        assert_eq!(
            uc.word(gpio + 0x508),
            if pending || state == 5 { mask } else { 0 },
            "rearm"
        );
    };
    for _ in 0..2 {
        transfer(uc, &[0xff; 2], 1, true, &[2, 0x85]);
    }
    transfer(uc, &[2; 2], 5, false, packet);
    if refill {
        fill(uc, 253, 256);
        steps(uc, 0x273b8, 0x27404);
        uc.set(R5, CONTEXT);
        steps(uc, 0x264da, 0x26570);
    }
    let blank = vec![0xff; packet.len()];
    transfer(
        uc,
        &blank,
        1,
        refill,
        &[2, if refill { 0x85 } else { 0x82 }],
    );
    if refill {
        transfer(uc, &[2; 2], 5, false, packet);
        transfer(uc, &blank, 1, false, &[2, 0x82]);
    }
    assert_eq!(uc.word(uc.word(spi + 40)), 0, "SPI lock after drain");
}

const SPI_PORT: u32 = RAM + 0x1800;
const READY_PIN: u32 = RAM + 0x1900;
const GPIO: u32 = 0x5000_0000;

fn startup_case(
    uc: &mut Cpu,
    marker: &[u8],
    start: usize,
    enabled: u8,
    transport: u8,
    mode: u8,
    queued: bool,
) {
    let lock = RAM + 0x1a00;
    let spi = SPI_PORT;
    fill(uc, start, 256);
    if queued {
        steps(uc, 0x273b8, 0x27404);
    }
    uc.put(CONTEXT, spi);
    uc.write(spi, &[0; 68]);
    uc.write(spi, &[transport]);
    uc.write(spi + 8, &[enabled]);
    uc.put(spi + 12, READY_PIN);
    uc.put(spi + 28, RX);
    uc.write(spi + 32, &[64]);
    uc.put(spi + 40, lock);
    uc.write(READY_PIN, &[16, mode]);
    uc.write(RX, &ring(DATA, 0));
    uc.write(GPIO + 0x508, &[0; 8]);
    uc.set(R5, CONTEXT);
    steps(uc, 0x264da, 0x26570);
    let mut expected = Vec::new();
    if queued {
        expected.extend([marker.len() as u8 + 2, 3]);
        expected.extend_from_slice(marker);
    }
    assert_eq!(uc.word(lock), 0, "SPI lock held");
    let mask = if enabled != 0 && mode == 2 {
        1 << 16
    } else {
        0
    };
    let initial = if queued && transport == 2 { mask } else { 0 };
    assert_eq!(uc.word(GPIO + 0x508), initial, "initial ready signal");
    assert_eq!(uc.word(GPIO + 0x50c), 0, "unexpected ready clear");
    arm_spi(uc, spi);
    assert_eq!(uc.read(spi, 1), [2], "SPI state");
    assert_eq!(
        uc.word(GPIO + 0x508),
        if queued { mask } else { 0 },
        "pending signal"
    );
    let clear = if transport == 1 && !queued { mask } else { 0 };
    assert_eq!(uc.word(GPIO + 0x50c), clear, "idle signal");
    assert_eq!(uc.read(spi + 46, 1), [u8::from(queued)], "pending flag");
    assert_eq!(half(uc, RX + 14), expected.len(), "SPI size");
    assert_eq!(
        uc.read(DATA, expected.len()),
        expected,
        "SPI startup packet"
    );
    verify(uc, start, &[], expected.len(), RX);
    if queued {
        startup_read(uc, spi, GPIO, mask, &expected, transport == 1);
    }
}

fn startup_signal(uc: &mut Cpu, marker: &[u8]) {
    uc.map(GPIO, 4096, Prot::ALL);
    startup_bus(uc, GPIO);
    startup_pin(uc, SPI_PORT, READY_PIN, GPIO);
    for start in [0, 253, 256] {
        for enabled in [0, 1] {
            for transport in [1, 2] {
                for mode in [1, 2] {
                    for queued in [false, true] {
                        startup_case(uc, marker, start, enabled, transport, mode, queued);
                    }
                }
            }
        }
    }
    uc.mem_unmap(GPIO.into(), 4096).unwrap();
    println!("Stock P0.16 initialisation and 24 SPI read sequences passed");
    println!("Stock restart queue to SPI and GPIO passed 48 cases");
}

fn startup_notice(uc: &mut Cpu) {
    let saved = uc.context_init().unwrap();
    let memory = uc.read(RAM, 0x8000);
    uc.set(SP, RAM + 0x7f00);
    uc.set(R8, RAM + 0x3b64);
    uc.put(uc.word(rom(0x274c8)), CONTEXT);
    let marker = reply(0x4001, &[]);
    for start in [0, 253, 256] {
        for free in 0..=256 {
            let mut expected = fill(uc, start, free);
            steps(uc, 0x273b8, 0x27404);
            if free >= marker.len() {
                expected.extend_from_slice(&marker);
            }
            verify(uc, start, &expected, 0, RX);
        }
    }
    startup_signal(uc, &marker);
    uc.write(RAM, &memory);
    uc.context_restore(&saved).unwrap();
    println!("Stock startup notice passed 771 queue capacity and wrap cases");
}

fn no_air(uc: &mut Cpu, offset: u32) {
    let address = u64::from(rom(offset));
    uc.add_code_hook(address, address, |uc, _, _| {
        uc.set(R0, 0);
        uc.set(PC, uc.reg(LR));
    })
    .unwrap();
}

const RADIO: u32 = RAM + 0x384c;
const HANDLER: u32 = RAM + 0x3880;
const CONN: u32 = RAM + 0x1000;
const READS: [(u8, u16); 2] = [(1, 0x1f), (2, 0x211)];

fn edge(uc: &mut Cpu, up: bool) {
    uc.put(CONN + 4, if up { 3 } else { 2 });
    uc.set(R0, RADIO);
    uc.set(R1, if up { 1 } else { 2 });
    uc.set(LR, RETURN | 1);
    execute(uc, rom(0x22094), RETURN, 5000);
}

fn turns(uc: &mut Cpu, n: usize) {
    for _ in 0..n {
        steps(uc, 0x26570, 0x26852);
    }
}

fn notifications(uc: &mut Cpu) {
    let context = RAM + 0x1300;
    let stack = RAM + 0x7f00;
    let arena = RAM + 0x1344;
    no_air(uc, 0x2d428);
    uc.put(CONTEXT + 20, rom(0x229a8) | 1);
    uc.put(REGISTRY, 1);
    uc.put(REGISTRY + 4, rom(0x317cc));
    uc.put(REGISTRY + 12, HANDLER);
    uc.put(REGISTRY + 16, rom(0x21ef0) | 1);
    uc.put(HANDLER + 4, RAM + 0x386c);
    uc.put(HANDLER + 8, rom(0x21dc4) | 1);
    uc.put(arena, CONN);
    uc.set(R4, RADIO);
    uc.set(R5, 0);
    uc.set(R8, RAM + 0x3b64);
    uc.set(R10, arena);
    uc.set(SP, stack);
    steps(uc, 0x27246, 0x2732a);
    assert_eq!(uc.word(RADIO + 4), CONN, "radio context");
    let [a, b] = [8, 12].map(|offset| uc.word(CONN + offset));
    let queues = [a + 4, a + 8, b + 4, b + 8].map(|p| uc.word(p));
    let rx = queues[0];
    let data = uc.word(rx + 4);
    let empty = queues.map(|q| uc.read(q, 20));
    for descriptor in &empty {
        assert_eq!(
            descriptor[8..],
            [128, 0, 0, 0, 127, 127].map(u16::to_le_bytes).concat(),
            "radio ring size"
        );
    }
    uc.put(RADIO + 8, 1);
    uc.put(RADIO + 12, RAM + 0x1500);
    uc.put(RAM + 0x1500, RADIO);
    uc.put(RAM + 0x1504, rom(0x314a0));
    uc.put(RADIO + 24, REGISTRY);
    uc.put(RADIO + 28, rom(0x21ee4) | 1);
    uc.put(CONN + 4, 3);
    uc.put(CONN + 32, RADIO);
    uc.put(CONN + 36, rom(0x22094) | 1);
    uc.put(context, CONTEXT);
    uc.put(stack, REGISTRY);
    uc.set(R6, context);
    let seed = |uc: &mut Cpu, n, start| {
        for q in queues {
            indices(uc, q, start, n, 128);
        }
    };
    let check_empty = |uc: &Cpu| {
        for (q, initial) in queues.into_iter().zip(&empty) {
            assert_eq!(&uc.read(q, 20), initial, "link change left unread bytes");
        }
    };
    let mut cases = 0;
    for (pipe, command) in READS {
        for n in [11usize, 65] {
            for free in 0..=256 {
                uc.write(PIPES, &[0; 40]);
                let state = PIPES + u32::from(pipe) * 5;
                uc.write(state, &[pipe, 1, 0, 0, 1]);
                uc.write(data, &(0..n as u8).collect::<Vec<_>>());
                uc.put(CONN, pipe.into());
                seed(uc, n, 0);
                fill(uc, 0, free);
                dispatch(uc, command, pipe.into());
                assert_eq!(uc.read(state + 4, 1), [0], "notification still latched");
                let unread = n - n.min(64).min(free.saturating_sub(8));
                fill(uc, 0, 256);
                turns(uc, 4);
                let event = if unread != 0 {
                    reply(0x4011, &[pipe])
                } else {
                    vec![]
                };
                verify(uc, 0, &event, unread, rx);
                cases += 1;
            }
        }
    }
    println!("Coprocessor renewed notifications only for unread bytes in {cases} cases");

    let mut cycles = 0;
    for (pipe, command) in READS {
        let ready = reply(0x4011, &[pipe]);
        let change = [reply(0x4013, &[pipe]), reply(0x4012, &[pipe])].concat();
        uc.put(CONN, pipe.into());
        let state = PIPES + u32::from(pipe) * 5;
        let cycle = |uc: &mut Cpu, latched: bool, gap, n, rejected: bool| {
            uc.write(PIPES, &[0; 40]);
            uc.write(state, &[pipe, 1, 0, 0, 0]);
            fill(uc, 0, 256);
            seed(uc, n, 127);
            if latched {
                turns(uc, 4);
                verify(uc, 0, &ready, n, rx);
                fill(uc, 0, 256);
            }
            edge(uc, false);
            check_empty(uc);
            let mut expected = Vec::new();
            if rejected {
                dispatch(uc, command, pipe.into());
                expected = reply(0x8002, &[8, 1]);
            }
            turns(uc, gap);
            seed(uc, n, 127);
            edge(uc, true);
            check_empty(uc);
            let fresh = b"fresh";
            uc.write(data, fresh);
            seed(uc, fresh.len(), 0);
            turns(uc, 6);
            if gap >= 2 {
                expected.extend_from_slice(&change);
            }
            if !latched {
                expected.extend_from_slice(&ready);
            }
            verify(uc, 0, &expected, fresh.len(), rx);
            dispatch(uc, command, pipe.into());
            expected.extend(reply(command | 0x8000, fresh));
            verify(uc, 0, &expected, 0, rx);
            fill(uc, 0, 256);
            seed(uc, 1, 0);
            turns(uc, 4);
            verify(uc, 0, &ready, 1, rx);
        };
        for latched in [false, true] {
            for gap in [0, 1, 2, 4] {
                for n in [1, 11, 64, 65, 127] {
                    for rejected in [false, true] {
                        cycle(uc, latched, gap, n, rejected);
                        cycles += 1;
                    }
                }
            }
        }
    }
    println!(
        "Stock disconnect cleared queues but preserved outstanding notifications in {cycles} cases"
    );
    seed(uc, 0, 0);
    recovery_queries(uc, rx);
    disable(uc, rx);
}

const IDENTITY: &[u8] = b"ABCDEF";

fn recovery_queries(uc: &mut Cpu, rx: u32) {
    uc.map(0x1000_0000, 4096, Prot::ALL);
    for bit in 0..64 {
        let registers = (1u64 << bit).to_le_bytes();
        uc.write(0x1000_00a4, &registers);
        fill(uc, 0, 256);
        dispatch(uc, 4, 0);
        verify(uc, 0, &reply(0x8004, &registers[..6]), 0, rx);
    }
    println!("Stock identity response matched the first six register bytes in 64 cases");
    uc.write(0x1000_00a4, b"ABCDEF\0\0");
    for state in [1, 2, 3] {
        uc.write(HANDLER, &[state, 0, 2]);
        fill(uc, 0, 256);
        for (command, argument) in [(0x13, 2), (0x11, 0), (1, 0), (4, 0), (5, 0)] {
            dispatch(uc, command, argument);
        }
        let expected = [
            reply(0x8002, &[4, 1]),
            reply(0x8002, &[1, 1]),
            reply(0x8001, &[1]),
            reply(0x8004, IDENTITY),
            reply(0x8005, &[0; 8]),
        ]
        .concat();
        verify(uc, 0, &expected, 0, rx);
    }
    println!(
        "Active radio rejected repeated setup and answered all three startup queries in three states"
    );
    let queries = [(1, &[1][..]), (4, IDENTITY), (5, &[0; 8])];
    for start in 0..=256 {
        for free in (0..40).chain([256]) {
            let mut expected = fill(uc, start, free);
            for (command, payload) in queries {
                dispatch(uc, command, 0);
                let frame = reply(command | 0x8000, payload);
                if expected.len() + frame.len() <= 256 {
                    expected.extend(frame);
                } else if expected.len() + 10 <= 256 {
                    expected.extend(reply(0x8002, &[1, 0]));
                }
            }
            verify(uc, start, &expected, 0, rx);
        }
    }
    println!("Stock recovery queries preserved frame order across 10537 queue layouts");
    for start in 0..=256 {
        for free in 0..16 {
            let mut expected = fill(uc, start, free);
            dispatch(uc, 5, 0);
            if free >= 10 {
                expected.extend(reply(0x8002, &[1, 0]));
            }
            verify(uc, start, &expected, 0, rx);
            let drained = (start + expected.len()) % 257;
            indices(uc, TX, drained, 0, 257);
            dispatch(uc, 1, 0);
            verify(uc, drained, &reply(0x8001, &[1]), 0, rx);
        }
    }
    println!("Stock status recovered after draining 4112 full or nearly full queues");
}

fn call(uc: &mut Cpu, offset: u32) {
    uc.set(LR, RETURN | 1);
    execute(uc, rom(offset), RETURN, 5000);
}

fn disable(uc: &mut Cpu, rx: u32) {
    for page in [0x4000_1000, 0x4001_f000, 0xe000_e000] {
        uc.map(page, 4096, Prot::ALL);
    }
    steps(uc, 0x2e5d6, 0x2e5d8);
    uc.set(R4, uc.word(rom(0x2d28c)));
    steps(uc, 0x2d1a6, 0x2d1a8);
    let driver = uc.word(RAM + 0x3d50);
    assert_eq!(driver, RAM + 0x3dbc, "radio driver instance");
    for offset in [
        0x2df70, 0x30758, 0x3073c, 0x2cf44, 0x2f458, 0x2755c, 0x307bc,
    ] {
        no_air(uc, offset);
    }
    uc.set(R0, uc.word(rom(0x2d294)));
    call(uc, 0x30084);
    uc.put(RAM + 0x3d78, 1);
    uc.put(RAM + 0x3d7c, 1);
    let check_status = |uc: &Cpu, bytes: &[u8]| verify(uc, 0, &reply(0x8002, bytes), 0, rx);
    let change_address = |uc: &mut Cpu, address: u32, busy: bool| {
        assert_eq!(
            uc.read(driver + 0x15, 1),
            [u8::from(busy)],
            "radio driver flag"
        );
        let previous = uc.word(0x4000_1520);
        fill(uc, 0, 256);
        dispatch(uc, 0x219, address);
        check_status(uc, if busy { &[11, 1] } else { &[0, 0] });
        assert_eq!(
            uc.word(RAM + 0x3dac),
            if busy { 0x12345678 } else { address },
            "radio address shadow"
        );
        assert_eq!(
            uc.word(0x4000_1520) == previous,
            busy,
            "radio address register"
        );
    };
    change_address(uc, 0x12345678, false);
    call(uc, 0x2d2a4);
    let manager = RAM + 0x3870;
    uc.write(manager + 1, &[1]);
    change_address(uc, 0xaabbccdd, true);
    let status = reply(0x8002, &[0, 0]);
    let marker = reply(0x8004, IDENTITY);
    for start in [0, 251] {
        for free in 0..=256 {
            uc.write(HANDLER, &[2, 0, 2]);
            let mut expected = fill(uc, start, free);
            dispatch(uc, 0x12, 0);
            assert_eq!(uc.read(HANDLER, 1), [3], "disable lost with a full queue");
            if free >= status.len() {
                expected.extend_from_slice(&status);
            }
            dispatch(uc, 4, 0);
            if expected.len() + marker.len() <= 256 {
                expected.extend_from_slice(&marker);
            } else if expected.len() + status.len() <= 256 {
                expected.extend(reply(0x8002, &[1, 0]));
            }
            verify(uc, start, &expected, 0, rx);
            fill(uc, start, 256);
            dispatch(uc, 4, 0);
            dispatch(uc, 0x13, 2);
            verify(
                uc,
                start,
                &[marker.clone(), reply(0x8002, &[4, 1])].concat(),
                0,
                rx,
            );
        }
    }
    println!("Stock disable and identity ordering passed across 514 queue layouts");
    for state in [0, 1, 3, 2] {
        uc.write(HANDLER, &[state, 0, 2]);
        fill(uc, 0, 256);
        dispatch(uc, 0x12, 0);
        check_status(uc, if state == 2 { &[0, 0] } else { &[2, 1] });
        assert_eq!(
            uc.read(HANDLER, 1),
            [if state == 2 { 3 } else { state }],
            "disable state"
        );
    }
    let service = |uc: &mut Cpu| steps(uc, 0x26138, 0x26184);
    let select_role = |uc: &mut Cpu, busy: bool| {
        fill(uc, 0, 256);
        dispatch(uc, 0x13, 2);
        check_status(uc, if busy { &[4, 1] } else { &[0, 0] });
    };
    service(uc);
    assert_eq!(
        uc.read(HANDLER, 1),
        [3],
        "disable completed with active role"
    );
    assert_eq!(uc.read(REGISTRY, 1), [2], "role still running");
    assert_eq!(uc.read(driver + 2, 1), [1], "driver stop not requested");
    change_address(uc, 0xaabbccdd, true);
    select_role(uc, true);
    fill(uc, 0, 256);
    call(uc, 0x2eb60);
    assert_eq!(uc.read(driver + 0x15, 1), [0], "driver still active");
    assert_eq!(uc.read(RAM + 0x3e1c, 1), [5], "expected stop event");
    service(uc);
    assert_eq!(uc.read(REGISTRY, 1), [2], "role stopped before callback");
    verify(uc, 0, &[], 0, rx);
    select_role(uc, true);
    fill(uc, 0, 256);
    call(uc, 0x27594);
    assert_eq!(
        uc.read(manager + 1, 2),
        [0; 2],
        "stop callback not delivered"
    );
    service(uc);
    assert_eq!(uc.word(REGISTRY), 0, "role still registered");
    verify(uc, 0, &[], 0, rx);
    select_role(uc, true);
    fill(uc, 0, 256);
    service(uc);
    assert_eq!(uc.read(HANDLER, 1), [0], "disable did not complete");
    verify(uc, 0, &[], 0, rx);
    select_role(uc, false);
    fill(uc, 0, 256);
    dispatch(uc, 0x217, 8);
    check_status(uc, &[0, 0]);
    change_address(uc, 0xaabbccdd, false);
    println!(
        "Stock driver finished disable through its event queue before accepting role, power and address"
    );
    fill(uc, 0, 256);
    dispatch_to(uc, 3, 0, rom(0x21db2));
    assert_eq!(
        uc.word(0xe000_ed0c),
        0x05fa0004,
        "coprocessor reset request"
    );
    verify(uc, 0, &[], 0, rx);
    println!("Stock command 0003 requested a coprocessor reset without an acknowledgement");
}

fn scanner_bus(package: &[u8]) {
    let base = FLASH + 0x5000;
    for (start, stop, pin, mode) in [(0x15624, 0x15644, 18, 0), (0x1628c, 0x162b0, 21, 1)] {
        let mut uc = cpu();
        uc.write(base, package);
        uc.map(SPI, 0x4000, Prot::ALL);
        let config = uc.reg(SP) + 8;
        execute(&mut uc, base + start, base + stop, 5000);
        assert_eq!(uc.word(config + 4), 2_000_000, "SPI rate");
        assert_eq!(uc.read(config + 12, 1), [pin], "SPI chip select");
        uc.put(CONTEXT + 4, REQUEST);
        uc.put(REQUEST + 8, SPI);
        uc.set(R0, CONTEXT);
        uc.set(R1, config + 4);
        uc.set(R2, OUTPUT);
        execute(&mut uc, base + 0x44c0, base + 0x44ee, 5000);
        for previous in [0xb07, 0xb87] {
            let saved = uc.context_init().unwrap();
            uc.put(SPI, previous);
            uc.put(SPI + 4, 2);
            execute(&mut uc, base + 0x44f2, base + 0x453a, 5000);
            let updated = previous ^ uc.word(SPI + 0x1000);
            assert_eq!(updated, 0xb07 | (mode << 7), "GPIO {pin} SPI format");
            uc.context_restore(&saved).unwrap();
        }
    }
    println!("Stock scanner selects mode 0 for radio and mode 1 for Neuron");
}

fn radio_cpu(package: &[u8]) -> Cpu {
    let mut uc = cortex_m4();
    uc.map(RETURN, 0x20000, Prot::READ | Prot::EXEC);
    uc.map(RAM, 0x8000, Prot::ALL);
    uc.write(APP, &package[0x21a60..0x31924]);
    uc.set(SP, RAM + 0x8000);
    uc
}

const RTC: u32 = 0x4001_1000;
const TWIM: u32 = 0x4000_4000;
const VOLTAGE: u32 = RAM + 0x37c8;
const COMP: u32 = 0x4001_3000;

fn status_step(uc: &mut Cpu) {
    steps(uc, 0x260c4, 0x26138);
}

fn status_startup(uc: &mut Cpu, driver: u32, enabled: bool, first_write: bool) {
    let period = 5 * 32768;
    uc.map(RTC, 4096, Prot::ALL);
    uc.set(R8, RAM + 0x5000);
    steps(uc, 0x25d96, 0x25dd2);
    let deadline = uc.word(driver + 20);
    assert_eq!(uc.word(deadline), period, "unexpected status period");
    if first_write {
        return;
    }
    for (register, value) in [
        (6, 0x70),
        (6, 0x70),
        (5, 0x44),
        (4, 0x79),
        (2, 0x8c),
        (1, 0xc8),
        (0, 0xc0),
    ] {
        status_step(uc);
        assert_eq!(uc.read(driver + 4, 2), [2, 2], "expected status write");
        assert_eq!(uc.read(driver + 11, 1), [register], "startup register");
        assert_eq!(uc.read(driver + 15, 1), [value], "startup value");
        uc.write(driver + 4, &[1]);
        status_step(uc);
    }
    status_step(uc);
    assert_eq!(uc.read(driver + 4, 2), [2, 3], "startup masked update");
    assert_eq!(uc.read(driver + 11, 2), [0, 0x7f], "startup register mask");
    assert_eq!(uc.read(driver + 15, 1), [0x80], "startup register bit");
    uc.write(driver + 4, &[1]);
    status_step(uc);
    assert_eq!(uc.read(driver + 7, 1), [1], "periodic update disabled");
    if !enabled {
        uc.write(driver + 7, &[0]);
    }
    uc.ctl_flush_tb().unwrap();
    for (tick, state) in [(period - 1, 1), (period, if enabled { 2 } else { 1 })] {
        uc.put(RTC + 0x504, tick);
        steps(uc, 0x260c4, 0x26122);
        assert_eq!(uc.read(driver + 4, 1), [state], "status timer boundary");
    }
    assert_eq!(uc.word(deadline), 2 * period, "status timer rearm");
}

fn voltage_query(uc: &mut Cpu, expected: Option<u16>) {
    let saved = uc.context_init().unwrap();
    uc.set(R5, OUTPUT);
    uc.write(OUTPUT + 4, &[0xaa; 2]);
    steps(uc, 0x22ce4, 0x22b14);
    assert_eq!(uc.reg(R6), u32::from(expected.is_none()), "voltage result");
    if let Some(value) = expected {
        assert_eq!(half(uc, OUTPUT + 4), usize::from(value), "voltage reply");
    }
    uc.context_restore(&saved).unwrap();
}

fn voltage_sample(
    uc: &mut Cpu,
    index: usize,
    raw: u16,
    expected: u16,
    notify: bool,
    channel: u32,
    query: bool,
) {
    let saved = uc.context_init().unwrap();
    let provider = uc.word(VOLTAGE + 16);
    let device = uc.word(provider);
    uc.write(VOLTAGE + 8, &[0]);
    if index < 2 {
        let (offset, start, stop) = [(0x19, 0x2c142, 0x2c192), (0x27, 0x23c68, 0x23bf8)][index];
        uc.write(device + offset, &raw.to_le_bytes());
        uc.set(R4, device);
        steps(uc, start, stop);
    } else {
        uc.write(DATA, &[raw.try_into().unwrap()]);
        uc.set(R0, device);
        uc.set(R1, channel);
        uc.set(R2, DATA);
        uc.set(LR, RETURN | 1);
        let callback = uc.word(uc.word(device + 4) + 0x2c);
        execute(uc, callback & !1, RETURN, 5000);
    }
    assert_eq!(
        uc.read(VOLTAGE + 8, 1),
        [u8::from(notify)],
        "voltage notification flag"
    );
    if notify {
        assert_eq!(
            half(uc, VOLTAGE + 2),
            usize::from(expected),
            "voltage event"
        );
    }
    if query {
        voltage_query(uc, Some(expected));
    }
    uc.context_restore(&saved).unwrap();
}

fn power_cpu(package: &[u8], providers: bool) -> Cpu {
    let mut uc = radio_cpu(package);
    for page in [TWIM, GPIO, 0xe000_e000] {
        uc.map(page, 4096, Prot::ALL);
    }
    uc.put(RAM + 0x1344, RAM + 0x4000);
    uc.set(R10, RAM + 0x1344);
    uc.set(R7, RAM + 0x3b98);
    uc.set(SP, RAM + 0x7f00);
    if providers {
        uc.set(R7, 1);
        uc.set(R5, 2);
        uc.set(R8, RAM + 0x5000);
        steps(&mut uc, 0x259f6, 0x25a2e);
        steps(&mut uc, 0x25a9a, 0x25d5a);
    }
    uc
}

fn twim_irq(uc: &mut Cpu, source: u32, length: u32, rx: bool, suspend: bool) {
    uc.put(
        TWIM + if rx { 0x53c } else { 0x54c },
        if source != 0 { 0 } else { length },
    );
    uc.put(TWIM + 0x124, u32::from(source != 0));
    uc.put(TWIM + 0x4c4, source);
    uc.put(
        TWIM + if source != 0 || !suspend {
            0x104
        } else {
            0x148
        },
        1,
    );
    let saved = uc.context_init().unwrap();
    call(uc, 0x29998);
    uc.context_restore(&saved).unwrap();
    uc.put(TWIM + 0x4c4, 0);
}

fn provider_selection(
    package: &[u8],
    present: Option<u32>,
    expected: u8,
    wrong_id: bool,
    error: u32,
) {
    let mut uc = power_cpu(package, true);
    uc.map(RTC, 4096, Prot::ALL);
    let mut probes = vec![];
    let mut writes = [None; 256];
    let mut tick = 0;
    loop {
        assert!(tick < 4000, "voltage provider did not become ready");
        uc.put(RTC + 0x504, tick * 32);
        steps(&mut uc, 0x25fec, 0x260c4);
        let device = uc.word(uc.word(VOLTAGE + 16));
        let tx = uc.word(TWIM + 8);
        let rx = uc.word(TWIM);
        if tx != 0 || rx != 0 {
            let address = uc.word(TWIM + 0x588);
            assert!(
                matches!(address, 0x36 | 0x55) && tx != rx,
                "unexpected voltage transfer"
            );
            uc.write(TWIM, &[0; 12]);
            let length = uc.word(TWIM + if rx != 0 { 0x538 } else { 0x548 });
            let payload = uc.read(uc.word(TWIM + 0x544), uc.word(TWIM + 0x548) as usize);
            let reg = payload[0];
            if tx != 0
                && matches!(
                    (address, payload.as_slice()),
                    (0x36, [0x21]) | (0x55, [0, 1, 0])
                )
            {
                probes.push(address);
            }
            if tx != 0 && address == 0x36 && length == 3 {
                writes[reg as usize] = Some(u16::from_le_bytes(payload[1..].try_into().unwrap()));
            }
            if rx != 0 {
                assert!(
                    length == 2 && Some(address) == present,
                    "unexpected voltage receive"
                );
                let value = if address == 0x36 {
                    if reg == 0x21 {
                        if wrong_id { 0x4030 } else { 0x4031 }
                    } else {
                        writes[reg as usize].unwrap()
                    }
                } else {
                    let step = uc.read(device + 1, 1)[0];
                    match reg {
                        0 => 0xffa5,
                        0x40 => {
                            if wrong_id {
                                0x221
                            } else {
                                0x220
                            }
                        }
                        0x3a => {
                            if step >= 0x1b {
                                0
                            } else {
                                0x400
                            }
                        }
                        0x3c => 2000,
                        0x12 => 0,
                        _ => panic!("unexpected voltage register {reg:#x}"),
                    }
                };
                uc.write(uc.word(TWIM + 0x534), &value.to_le_bytes());
            }
            let suspend = uc.word(TWIM + 0x200) == 0x100;
            twim_irq(
                &mut uc,
                if present == Some(address) { 0 } else { error },
                length,
                rx != 0,
                suspend,
            );
        }
        if uc.read(VOLTAGE, 1) == [6] {
            break;
        }
        tick += 1;
    }
    let mut expected_probes = vec![0x36; if present == Some(0x36) { 1 } else { 3 }];
    if expected != 2 {
        expected_probes.extend(vec![0x55; if present == Some(0x55) { 1 } else { 3 }]);
    }
    assert_eq!(probes, expected_probes, "probe order");
    uc.set(R5, OUTPUT);
    steps(&mut uc, 0x22d40, 0x22b14);
    assert_eq!(uc.reg(R6), 0, "provider mode status");
    assert_eq!(uc.read(OUTPUT + 4, 1), [expected], "provider mode getter");
    steps(&mut uc, 0x26018, 0x26050);
    assert_eq!(
        uc.read(uc.reg(SP) + 0x14, 1),
        [expected],
        "provider mode event"
    );

    if present.is_none() && error == 2 {
        comparator_sweep(&mut uc, tick);
    } else if expected != 1 {
        for source in [1, 2, 4] {
            for failures in [2, 3] {
                let saved = uc.context_init().unwrap();
                let ram = uc.read(RAM, 0x8000);
                let regs = uc.read(TWIM, 4096);
                failed_measurement(&mut uc, tick, expected, source, failures);
                uc.context_restore(&saved).unwrap();
                uc.write(RAM, &ram);
                uc.write(TWIM, &regs);
            }
        }
    }
}

fn comparator_sweep(uc: &mut Cpu, tick: u32) {
    uc.map(COMP, 4096, Prot::ALL);
    let saved = uc.context_init().unwrap();
    let ram = uc.read(RAM, 0x8000);
    for reference in [2, 4] {
        for threshold in 0..=64 {
            if reference == 2 && threshold == 64 {
                continue;
            }
            uc.context_restore(&saved).unwrap();
            uc.write(RAM, &ram);
            uc.write(COMP, &[0; 4096]);
            comparator_measurement(uc, tick, reference, threshold);
        }
    }
}

fn millivolts(raw: u32, scale: u32) -> u16 {
    (((raw + 1) * scale / 63) * 1000 / 680) as u16
}

fn comparator_measurement(uc: &mut Cpu, tick: u32, reference: u32, threshold: u32) {
    uc.write(VOLTAGE, &[1, 2]);
    uc.ctl_flush_tb().unwrap();
    let delay = if (reference, threshold) == (4, 51) {
        3072
    } else {
        0
    };
    let mut ready_at = None;
    let mut observed = Vec::new();
    for step in 0..delay + 256 {
        uc.put(RTC + 0x504, (tick + step) * 32);
        steps(uc, 0x25f9e, 0x260c4);
        if uc.word(COMP) != 0 {
            let selector = uc.word(COMP + 0x508);
            let raw = uc.word(COMP + 0x530) & 63;
            ready_at.get_or_insert(step);
            observed.push((selector, raw));
            assert_eq!(uc.word(COMP + 0x504), 1, "comparator input");
            assert_eq!(uc.word(COMP + 0x530), raw * 257, "comparator thresholds");
            let high = selector != reference || raw < threshold;
            uc.put(COMP, 0);
            uc.put(COMP + 0x400, high.into());
            uc.put(COMP + 0x100, 1);
        }
        if ready_at.is_some_and(|first| step < first + delay) {
            assert_eq!(uc.word(COMP + 0x100), 1, "lost ready");
            assert_eq!(observed.len(), 1, "multiple results before ready");
            assert_eq!(uc.read(VOLTAGE, 1), [1], "early measurement");
            continue;
        }
        if uc.word(COMP + 0x100) != 0 {
            let saved = uc.context_init().unwrap();
            call(uc, 0x29490);
            uc.context_restore(&saved).unwrap();
        }
        if uc.read(VOLTAGE, 1) == [3] {
            break;
        }
    }
    assert_eq!(uc.read(VOLTAGE, 1), [3], "comparator did not finish");
    let raw = threshold.saturating_sub(1);
    let mut expected = if reference == 4 {
        vec![(2, 63)]
    } else {
        vec![]
    };
    expected.extend((raw..=63).rev().map(|v| (reference, v)));
    assert_eq!(
        observed, expected,
        "comparator sequence {reference} {threshold}"
    );
    let mv = millivolts(raw, if reference == 2 { 2400 } else { 3180 });
    assert_eq!(half(uc, VOLTAGE + 2), usize::from(mv), "comparator event");
    voltage_query(uc, Some(mv));
}

fn failed_measurement(uc: &mut Cpu, tick: u32, mode: u8, source: u32, failures: u32) {
    let index = usize::from(mode - 2);
    uc.ctl_flush_tb().unwrap();
    voltage_sample(uc, index, [48640, 3800][index], 3800, true, 1, true);
    uc.write(VOLTAGE + 8, &[0]);
    uc.write(VOLTAGE, &[1, 2]);
    uc.ctl_flush_tb().unwrap();
    let mut attempts = 0;
    for i in 0..32 {
        uc.put(RTC + 0x504, tick * 32 + 32768 + i * 32);
        steps(uc, 0x25fec, 0x260c4);
        match uc.read(VOLTAGE, 1)[0] {
            2 => {
                assert_eq!((failures, attempts), (3, 3), "early provider change");
                voltage_query(uc, Some(3800));
                steps(uc, 0x25fec, 0x260c4);
                assert_eq!(
                    uc.word(uc.word(VOLTAGE + 16)),
                    RAM + [0x37e8, 0x37dc][index],
                    "wrong fallback"
                );
                voltage_query(uc, Some(0));
                return;
            }
            3 => {
                assert_eq!((failures, attempts), (2, 3), "unexpected voltage event");
                voltage_query(uc, Some(3900));
                return;
            }
            _ => {}
        }
        let rx = uc.word(TWIM) != 0;
        if rx || uc.word(TWIM + 8) != 0 {
            uc.write(TWIM, &[0; 12]);
            let reg = uc.read(uc.word(TWIM + 0x544), 1)[0];
            assert_eq!(reg, [9, 8][index], "unexpected voltage register");
            let length = uc.word(TWIM + if rx { 0x538 } else { 0x548 });
            let mut fault = 0;
            if rx {
                voltage_query(uc, Some(3800));
                attempts += 1;
                if attempts <= failures {
                    fault = source;
                } else {
                    uc.write(
                        uc.word(TWIM + 0x534),
                        &[49920u16, 3900][index].to_le_bytes(),
                    );
                }
            }
            let suspend = uc.word(TWIM + 0x200) == 0x100;
            twim_irq(uc, fault, length, rx, suspend);
        }
    }
    panic!("voltage retry did not finish");
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    None,
    Timeout,
    Startup,
    Select,
    Read,
    Write,
    PollSelect,
    PollRead,
}

fn voltage_boundaries(uc: &mut Cpu, index: usize) {
    for mv in [3749u16, 3750, 3850, 3851] {
        let raw = if index == 0 {
            (u32::from(mv) * 64).div_ceil(5) as u16
        } else {
            mv
        };
        let notify = mv.abs_diff(3800) > 50;
        voltage_sample(uc, index, raw, mv, notify, 1, true);
        voltage_sample(uc, index, [48640, 3800][index], 3800, notify, 1, true);
    }
    for query in [false, true] {
        voltage_sample(uc, index, [49024, 3830][index], 3830, false, 1, query);
        voltage_sample(uc, index, [49408, 3860][index], 3860, !query, 1, true);
        voltage_sample(uc, index, [48640, 3800][index], 3800, true, 1, true);
    }
}

fn status_interrupt(
    uc: &mut Cpu,
    driver: u32,
    phase: Phase,
    error: u32,
    cached: Option<u8>,
    index: usize,
) {
    let irq = |uc: &mut Cpu, step: Phase, length, rx, suspend| {
        let source = if phase == step { error } else { 0 };
        twim_irq(uc, source, length, rx, suspend);
        let result = match source {
            0 => 1,
            1 => 4,
            2 => 2,
            4 => 3,
            _ => panic!("unknown TWIM1 error {source}"),
        };
        assert_eq!(uc.read(driver + 9, 1), [result], "TWIM1 completion");
        assert_eq!(uc.read(driver + 6, 1), [0], "status driver still pending");
    };
    uc.ctl_flush_tb().unwrap();
    if matches!(phase, Phase::Startup | Phase::Timeout) {
        status_step(uc);
        status_step(uc);
        if phase == Phase::Timeout {
            for (tick, expected) in [(3276, [3, 2]), (3277, [2, 3])] {
                uc.put(RTC + 0x504, tick);
                status_step(uc);
                assert_eq!(uc.read(RAM + 0x3838, 2), expected, "startup timeout");
                assert_eq!(uc.read(driver + 6, 1), [1], "pending transfer lost");
            }
            return;
        }
        irq(uc, Phase::Startup, 2, false, false);
        status_step(uc);
        status_step(uc);
        assert_eq!(uc.read(RAM + 0x3838, 2), [2, 3], "startup did not advance");
        return;
    }
    uc.write(driver + 13, &[0x12]);
    status_step(uc);
    irq(uc, Phase::Select, 1, false, true);
    status_step(uc);
    assert_eq!(uc.word(TWIM + 0x534), driver + 13, "missing masked read");
    if phase != Phase::Read {
        uc.write(driver + 13, &[0x35]);
    }
    irq(uc, Phase::Read, 1, true, false);
    status_step(uc);
    status_step(uc);
    let expected = if phase == Phase::Read { 0x92 } else { 0xb5 };
    assert_eq!(
        uc.read(uc.word(TWIM + 0x544), 2),
        [0, expected],
        "masked write"
    );
    irq(uc, Phase::Write, 2, false, false);
    status_step(uc);
    status_step(uc);
    irq(uc, Phase::PollSelect, 1, false, true);
    status_step(uc);
    let previous = if phase == Phase::PollRead {
        cached.map_or(0, |v| 0x2b9c8 + 2 * u32::from(v))
    } else {
        uc.write(driver + 13, &[0x10]);
        0
    };
    uc.put(RAM + 0x383c, previous);
    if phase == Phase::PollRead {
        uc.ctl_flush_tb().unwrap();
        voltage_query(uc, None);
        for _ in 0..=index {
            steps(uc, 0x266da, 0x260c4);
        }
        if index < 2 {
            voltage_sample(uc, index, [48640, 3800][index], 3800, true, 1, true);
        } else {
            voltage_sample(uc, index, 50, 3785, true, 1, true);
        }
    }
    irq(uc, Phase::PollRead, 1, true, false);
    if phase == Phase::PollRead {
        status_step(uc);
        assert_eq!(
            uc.word(RAM + 0x383c),
            previous,
            "failed poll replaced charge status"
        );
        uc.set(R5, OUTPUT);
        uc.write(OUTPUT + 4, &[0xaa]);
        steps(uc, 0x22ca6, 0x22b14);
        assert_eq!(uc.reg(R6), 0, "status query rejected");
        assert_eq!(
            uc.read(OUTPUT + 4, 1),
            [cached.unwrap_or(255)],
            "cached status"
        );
        voltage_query(uc, Some(if index < 2 { 3800 } else { 3785 }));
        if index < 2 {
            voltage_boundaries(uc, index);
        } else if cached.is_none() && error == 1 {
            for (channel, scale) in [(1, 3180), (2, 2400)] {
                for raw in 0..64 {
                    let mv = millivolts(raw, scale);
                    voltage_sample(uc, index, raw as u16, mv, true, channel, true);
                }
            }
        }
    } else {
        uc.ctl_flush_tb().unwrap();
        steps(uc, 0x260c4, 0x24f58);
        assert_ne!(uc.word(RAM + 0x383c), previous, "missing charge status");
    }
}

enum Power {
    Busy,
    Disabled,
    Transfer(Phase, u32),
    Poll {
        error: u32,
        cached: Option<u8>,
        index: usize,
    },
    Update {
        result: u32,
        sample: u8,
    },
}

fn power_bus(package: &[u8], case: Power) {
    let mut uc = power_cpu(package, matches!(case, Power::Poll { .. }));
    let busy = matches!(case, Power::Busy);
    if busy {
        uc.write(RAM + 0x3b18, &[1]);
    }
    steps(&mut uc, 0x25d5a, if busy { 0x25dd2 } else { 0x25d96 });
    let driver = uc.word(RAM + 0x138c);
    if busy {
        assert_eq!(driver, 0, "busy TWIM1 claimed");
        assert_eq!(uc.read(TWIM, 4096), [0; 4096], "busy TWIM1 modified");
        return;
    }
    assert_eq!(
        uc.word(driver),
        uc.word(RAM + 0x3b98),
        "unexpected status bus"
    );
    for (offset, expected) in [(0x500, 6), (0x508, 5), (0x50c, 4), (0x524, 0x01980000)] {
        assert_eq!(uc.word(TWIM + offset), expected, "TWIM1 setup {offset:#x}");
    }
    for pin in [4, 5] {
        assert_eq!(uc.word(GPIO + 0x700 + 4 * pin), 0x60c, "power bus pin mode");
    }
    status_startup(
        &mut uc,
        driver,
        !matches!(case, Power::Disabled),
        matches!(case, Power::Transfer(Phase::Startup | Phase::Timeout, _)),
    );
    match case {
        Power::Busy => unreachable!(),
        Power::Disabled => assert_eq!(uc.word(TWIM + 8), 0, "disabled periodic transfer"),
        Power::Transfer(phase, error) => {
            status_interrupt(&mut uc, driver, phase, error, Some(0), 0)
        }
        Power::Poll {
            error,
            cached,
            index,
        } => status_interrupt(&mut uc, driver, Phase::PollRead, error, cached, index),
        Power::Update { result, sample } => power_update(&mut uc, driver, result, sample),
    }
}

fn power_update(uc: &mut Cpu, driver: u32, result: u32, sample: u8) {
    let bus = uc.word(driver);
    uc.set(R8, RAM + 0x5000);
    let saved = uc.context_init().unwrap();
    let complete = |uc: &mut Cpu, resume, stop| {
        uc.context_restore(&saved).unwrap();
        uc.set(R4, driver);
        steps(uc, resume, stop);
        uc.write(bus + 6, &[0]);
        uc.write(RAM + 0x3970 + 0x34 + 0x2f, &[0]);
        uc.set(R0, driver);
        uc.set(R1, result);
        execute(uc, uc.word(bus + 16) & !1, rom(0x21e6a), 5000);
    };
    let transmit = |uc: &mut Cpu, stop, payload: &[u8], shorts| {
        uc.put(TWIM + 8, 0);
        steps(uc, 0x260c4, stop);
        assert_eq!(uc.word(TWIM + 0x588), 0x6a, "status address");
        assert_eq!(uc.word(TWIM + 0x200), shorts, "status TX shortcut");
        assert_eq!(uc.word(TWIM + 8), 1, "status TX");
        assert_eq!(
            uc.word(TWIM + 0x548) as usize,
            payload.len(),
            "status TX length"
        );
        assert_eq!(
            uc.read(uc.word(TWIM + 0x544), payload.len()),
            payload,
            "status data"
        );
    };
    transmit(uc, 0x2bbb2, &[0], 0x100);
    complete(uc, 0x26efa, 0x265b4);
    steps(uc, 0x260c4, 0x2a4f2);
    assert_eq!(uc.word(TWIM + 0x588), 0x6a, "status RX address");
    assert_eq!((uc.word(TWIM), uc.word(TWIM + 0x538)), (1, 1), "status RX");
    assert_eq!(uc.word(TWIM + 0x534), driver + 13, "status destination");
    uc.write(driver + 13, &[sample]);
    complete(uc, 0x26ade, 0x2611c);
    steps(uc, 0x260c4, 0x2611c);
    transmit(uc, 0x2a710, &[0, sample | 0x80], 0x200);
}

fn power_cases(package: &[u8]) {
    for error in [1, 2, 4] {
        provider_selection(package, None, 1, false, error);
    }
    for (address, mode) in [(0x36, 2), (0x55, 3)] {
        provider_selection(package, Some(address), mode, false, 2);
        provider_selection(package, Some(address), 1, true, 2);
    }
    println!(
        "Stock voltage selection passed seven cases, 12 measurement retries and 129 comparator sweeps"
    );
    power_bus(package, Power::Transfer(Phase::None, 0));
    power_bus(package, Power::Transfer(Phase::Timeout, 0));
    for phase in [
        Phase::Startup,
        Phase::Select,
        Phase::Read,
        Phase::Write,
        Phase::PollSelect,
    ] {
        for error in [1, 2, 4] {
            power_bus(package, Power::Transfer(phase, error));
        }
    }
    for error in [1, 2, 4] {
        for cached in [None, Some(0), Some(1), Some(2), Some(3)] {
            for index in 0..3 {
                power_bus(
                    package,
                    Power::Poll {
                        error,
                        cached,
                        index,
                    },
                );
            }
        }
    }
    println!("Stock TWIM1 control, startup timeout and 60 transfer errors passed");
    println!("Three voltage providers, notification boundaries and 128 conversions passed");
    power_bus(package, Power::Busy);
    power_bus(package, Power::Disabled);
    for result in [0, 1] {
        for sample in 0..=255 {
            power_bus(package, Power::Update { result, sample });
        }
    }
    println!("Stock TWIM1 startup, busy and disabled controls and 512 timed updates passed");
}

fn queue_cases(uc: &mut Cpu) {
    let status = Rc::new(Cell::new(0u16));
    let result = Rc::clone(&status);
    let unexpected = Rc::new(Cell::new(None));
    let invalid = Rc::clone(&unexpected);
    uc.add_code_hook(BACKEND.into(), BACKEND.into(), move |uc, _, _| {
        let command = half(uc, REQUEST + 2);
        match command {
            0x1f | 0x211 => {
                let out = uc.reg(R2);
                uc.write(out + 4, &[if command == 0x1f { 1 } else { 2 }]);
                uc.put(out + 8, RX);
                uc.set(R0, 0);
            }
            0x17 | 0x18 => uc.set(R0, result.get().into()),
            _ => {
                invalid.set(Some(command));
                uc.emu_stop().unwrap();
            }
        }
    })
    .unwrap();
    let mut cases = 0;
    let mut pressure = 0;
    let marker = reply(0x8001, &[1]);
    for (read, write) in [(0x1f, 0x17), (0x211, 0x18)] {
        for n in [0, 1, 11, 63, 64] {
            let data = (0..n as u8).collect::<Vec<_>>();
            for code in [0u16, 2] {
                status.set(code);
                let expected = [
                    reply(read | 0x8000, &data),
                    marker.clone(),
                    reply(0x8002, &code.to_le_bytes()),
                    marker.clone(),
                ]
                .concat();
                for start in 0..=256 {
                    uc.write(DATA, &data);
                    uc.write(RX, &ring(DATA, n));
                    fill(uc, start, 256);
                    for command in [read, 1, write, 1] {
                        dispatch(uc, command, 0);
                    }
                    verify(uc, start, &expected, 0, RX);
                    cases += 1;
                }
            }
        }
        for (command, n, code) in [
            (read, 11, 0u16),
            (read, 65, 0),
            (write, 0, 0),
            (write, 0, 2),
        ] {
            status.set(code);
            let data = (0..n as u8).collect::<Vec<_>>();
            for start in [0, 7, 256] {
                for free in 0..=256 {
                    uc.write(DATA, &data);
                    uc.write(RX, &ring(DATA, n));
                    let mut expected = fill(uc, start, free);
                    dispatch(uc, command, 0);
                    dispatch(uc, 1, 0);
                    let mut taken = 0;
                    if command == read && free >= 8 {
                        taken = n.min(64).min(free - 8);
                        expected.extend(reply(read | 0x8000, &data[..taken]));
                    } else if command == write && free >= 10 {
                        expected.extend(reply(0x8002, &code.to_le_bytes()));
                    }
                    if expected.len() + marker.len() <= 256 {
                        expected.extend_from_slice(&marker);
                    }
                    verify(uc, start, &expected, n - taken, RX);
                    while taken < n {
                        fill(uc, start, 256);
                        dispatch(uc, read, 0);
                        let chunk = &data[taken..(taken + 64).min(n)];
                        taken += chunk.len();
                        verify(uc, start, &reply(read | 0x8000, chunk), n - taken, RX);
                    }
                    pressure += 1;
                }
            }
        }
    }
    assert_eq!(unexpected.get(), None, "unexpected RF callback");
    println!(
        "Coprocessor queued reads and write acknowledgements before status replies in {cases} cases"
    );
    println!("Coprocessor reply capacity and fragmented reads passed in {pressure} cases");
}

pub fn replay(package: &[u8]) {
    scanner_bus(package);
    power_cases(package);
    let mut uc = radio_cpu(package);
    uc.put(CONTEXT + 12, TX);
    uc.put(CONTEXT + 16, 0);
    uc.put(CONTEXT + 20, BACKEND | 1);
    uc.write(BACKEND, &[0x70, 0x47]);
    startup_notice(&mut uc);
    queue_cases(&mut uc);
    notifications(&mut uc);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rf_boot::MONITOR_REQUESTS;

    #[test]
    fn replies_match_the_monitor_and_xmodem_check_value() {
        assert_eq!(checksum(b"123456789"), 0x31c3);
        for (command, frame) in [1, 4, 5, 0x25, 0x22, 0x21]
            .into_iter()
            .zip(MONITOR_REQUESTS)
        {
            assert_eq!(reply(command, &[]), frame);
        }
        assert_eq!(
            reply(0x8002, &[0, 0]),
            *b"DS\x02\x80\x0a\x00\x00\x00\x93\x0a"
        );
    }
}
