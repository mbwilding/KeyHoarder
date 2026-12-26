//! Exercise the radio loader's startup timer, command queue and image validation.

use crate::{cpu::*, loader::read_file};
use settings_store::crc32;
use std::{cell::RefCell, path::Path, rc::Rc};

const RTC: u32 = 0x4001_1000;
const BOOT: u32 = RAM + 0x4738;
const LINK: u32 = RAM + 0x4a1c;
const ALARM: u32 = RAM + 0x6000;
const STACK: u32 = RAM + 0x7c00;
const RETURN: u32 = 0x39000;
const WINDOW: u32 = 0x2666;
const RING_SIZE: usize = 67;

pub fn firmware(path: &Path) -> Vec<u8> {
    let data = read_file(
        path,
        "04373ec17bcfaecc7245f606eae028fff2db8f15b6bdedea41aba09cfae71576",
    );
    let mut segment = 0;
    let mut code = Vec::new();
    for line in std::str::from_utf8(&data).unwrap().lines() {
        let record = line.strip_prefix(':').unwrap();
        let bytes: Vec<_> = (0..record.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&record[i..i + 2], 16).unwrap())
            .collect();
        assert_eq!(
            bytes.iter().copied().fold(0u8, u8::wrapping_add),
            0,
            "HEX checksum"
        );
        assert_eq!(bytes.len(), usize::from(bytes[0]) + 5, "HEX length");
        let body = &bytes[4..bytes.len() - 1];
        match bytes[3] {
            2 | 4 => {
                let base = u16::from_be_bytes(body.try_into().unwrap());
                segment = u32::from(base) << if bytes[3] == 2 { 4 } else { 16 };
            }
            0 if segment == 0x30000 => {
                let offset = u16::from_be_bytes([bytes[1], bytes[2]]);
                assert_eq!(usize::from(offset), 0x9000 + code.len(), "loader extent");
                code.extend_from_slice(body);
            }
            _ => {}
        }
    }
    assert_eq!(code.len(), 0x2ec4, "historical RF loader");
    code
}

pub(super) fn execute(uc: &mut Cpu, start: u32, stop: u32, count: usize) {
    uc.run(start | 1, stop, count);
    assert_eq!(uc.reg(PC), stop, "unexpected stop from {start:#x}");
}

fn setup_transport(uc: &mut Cpu) {
    let saved = uc.context_init().unwrap();
    let spi = RAM + 0x5000;
    let gpio = 0x5000_0000;
    let driver = uc.word(0x3b230);
    uc.map(gpio, 4096, Prot::ALL);
    uc.write(driver + 0x9e, &[1]);
    uc.write(driver + 0x78, &[0xff]);
    uc.put(uc.word(0x3b24c), spi + 0x100);
    uc.put(LINK, spi);
    uc.set(R4, LINK);
    uc.set(R5, STACK + 60);
    uc.set(R7, spi);
    execute(uc, 0x3af4e, 0x3b0d4, 5000);
    assert_eq!(uc.word(gpio + 0x50c), 1 << 16, "loader ready initially low");
    assert_eq!(uc.word(gpio + 0x740), 3, "loader ready pin");
    for offset in [12, 16, 20, 24] {
        let ring = uc.word(spi + offset);
        assert_eq!(uc.word(ring + 8), RING_SIZE as u32, "RF queue size");
    }
    uc.context_restore(&saved).unwrap();
}

fn machine(image: &[u8]) -> Cpu {
    let mut uc = cortex_m4();
    uc.map(0, 0x40000, Prot::READ | Prot::EXEC);
    uc.map(RAM, 0x8000, Prot::ALL);
    uc.map(RTC, 4096, Prot::ALL);
    uc.map(0xe000_e000, 4096, Prot::ALL);
    uc.write(RETURN, image);
    uc.set(SP, STACK);
    uc
}

fn setup(image: &[u8]) -> Cpu {
    let mut uc = machine(image);
    uc.write(BOOT, &[1]);
    uc.put(BOOT + 16, ALARM);
    uc.put(LINK + 0x54, BOOT);
    uc.put(LINK + 0x58, 0x3a3c5);
    setup_transport(&mut uc);
    uc.set(R4, LINK);
    uc.set(R5, STACK + 60);
    uc.set(R6, BOOT);
    uc.set(R7, RTC);
    execute(&mut uc, 0x3b19a, 0x3b320, 5000);
    assert_eq!(uc.word(ALARM), WINDOW, "RF startup timer");
    assert_eq!(uc.word(BOOT), 2, "RF startup state");
    uc
}

fn tick(uc: &mut Cpu, now: u32, expected: u32) {
    uc.put(RTC + 0x504, now);
    execute(
        uc,
        0x3b19a,
        if expected != 4 { 0x3b320 } else { 0x394c4 },
        50000,
    );
    assert_eq!(uc.word(BOOT), expected, "RF loader state");
    if expected == 4 {
        let request = uc.reg(R0);
        assert_eq!(
            (uc.word(request), uc.word(request + 4)),
            (6, 0x1000),
            "MBR request"
        );
    }
}

fn command(uc: &mut Cpu, data: &[u8], start: usize) -> Option<Vec<u8>> {
    let context = uc.context_init().unwrap();
    uc.set(R0, LINK);
    uc.set(R1, 1);
    uc.set(LR, RETURN | 1);
    execute(uc, 0x3939c, RETURN, 5000);
    let spi = uc.word(LINK);
    let ring = uc.word(spi + 16);
    let lock = uc.word(spi + 28);
    let buffer = uc.word(ring + 4);
    uc.write(spi + 36, &[1]);
    let n = data.len();
    let indices = [start, (start + n) % RING_SIZE, n, RING_SIZE - 1 - n];
    for (index, value) in indices.into_iter().enumerate() {
        uc.write(ring + 10 + index as u32 * 2, &(value as u16).to_le_bytes());
    }
    let (head, tail) = data.split_at(n.min(RING_SIZE - start));
    uc.write(buffer + start as u32, head);
    if !tail.is_empty() {
        uc.write(buffer, tail);
    }
    uc.set(LR, RETURN | 1);
    execute(
        uc,
        0x3a73c,
        if data == b"I" { 0x3a7ba } else { 0x3a7ca },
        5000,
    );
    assert_eq!(uc.read(LINK + 16, n), data, "RF loader input");
    assert_eq!(uc.word(lock), 0, "RF lock release");
    assert_eq!(uc.read(spi + 36, 1), [0], "RF release");
    assert_eq!(
        uc.reg(R4),
        u32::from(!matches!(data, b"B" | b"I" | b"F")),
        "RF dispatch"
    );
    let response = (data == b"I").then(|| {
        assert_eq!(uc.reg(R1), 44, "RF loader response length");
        uc.read(uc.reg(R0), 44)
    });
    uc.context_restore(&context).unwrap();
    response
}

fn scanner_decision(package: &[u8], reply: &[u8], expected: u8) {
    let mut uc = cpu();
    let base = FLASH + 0x5000;
    uc.write(base, package);
    uc.write(RAM + 0x2e98, reply);
    uc.set(R4, RAM + 0xb6f5);
    uc.set(R6, RAM + 0x2e98);
    execute(&mut uc, base + 0x14b8e, base + 0x14702, 5000);
    assert_eq!(
        uc.read(RAM + 0xb6f5, 1),
        [expected],
        "scanner version decision"
    );
}

#[derive(Clone, Copy, PartialEq)]
enum Damage {
    None,
    Program,
    Seal,
}

fn check_image(uc: &mut Cpu, package: &[u8], damage: Damage) {
    let mut app = package[0x21a60..0x31924].to_vec();
    uc.put(0x3004, 0x51b1e5db);
    uc.put(0x3008, 0x1c000);
    let mut seal = [1, 28, 0, 0x1c000, app.len() as u32, crc32(&app), 0x10300]
        .map(u32::to_le_bytes)
        .concat();
    let checksum = crc32(&seal);
    seal[8..12].copy_from_slice(&checksum.to_le_bytes());
    match damage {
        Damage::Seal => seal[8] ^= 1,
        Damage::Program => *app.last_mut().unwrap() ^= 1,
        Damage::None => {}
    }
    uc.write(0x3d000, &seal);
    uc.write(0x1c000, &app);
    uc.set(R0, 0x3d000);
    uc.set(LR, RETURN | 1);
    execute(uc, 0x399a0, RETURN, 1_000_000);
    assert_eq!(
        uc.reg(R0),
        u32::from(damage != Damage::None),
        "RF validation"
    );
    let reply = command(uc, b"I", 0).unwrap();
    let version = if damage == Damage::Seal {
        u32::MAX
    } else {
        0x10300
    };
    let info = [
        0x57474652, 1, 1, version, 0x1000, 0x1c000, 0x3d000, 0x38000, 4096, 4, 128,
    ];
    assert_eq!(reply, info.map(u32::to_le_bytes).concat(), "RF info");
    scanner_decision(package, &reply, if damage == Damage::Seal { 7 } else { 17 });
}

pub(super) fn configure_bus(uc: &mut Cpu, spis: u32, gpio: u32, start: u32, stop: u32, busy: bool) {
    if !busy {
        uc.put(spis + 0x500, 0);
    }
    let writes = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&writes);
    let hook = uc
        .add_mem_hook(
            HookType::MEM_WRITE,
            1,
            0,
            move |_, _, address, size, value| {
                let address = address as u32;
                if (spis..spis + 4096).contains(&address) || (gpio..gpio + 4096).contains(&address)
                {
                    record.borrow_mut().push((address, size, value));
                }
                true
            },
        )
        .unwrap();
    execute(uc, start, stop, 5000);
    uc.remove_hook(hook).unwrap();
    let writes = writes.borrow();
    if busy {
        assert!(writes.is_empty(), "busy driver wrote SPI or GPIO");
        return;
    }
    let mut expected = [7, 20, 17, 15]
        .map(|pin| (gpio + 0x700 + pin * 4, 4, 0))
        .to_vec();
    expected.extend(
        [(0x508, 15), (0x510, 20), (0x50c, 7), (0x514, 17)]
            .map(|(offset, pin)| (spis + offset, 4, pin)),
    );
    expected.push((spis + 0x500, 4, 2));
    let relevant: Vec<_> = writes
        .iter()
        .copied()
        .filter(|&(address, _, _)| {
            address >= gpio || (spis + 0x500..=spis + 0x514).contains(&address)
        })
        .collect();
    assert_eq!(relevant, expected, "SPIS pin setup order");
    verify_bus(uc, spis, gpio);
}

fn verify_bus(uc: &Cpu, spis: u32, gpio: u32) {
    let pins = [0, 4, 8, 12].map(|offset| uc.word(spis + 0x508 + offset));
    assert_eq!(pins, [15, 7, 20, 17], "SCK MISO MOSI CSN");
    for pin in 0..32 {
        let expected = if pins.contains(&pin) { 0 } else { 0xa5a5_a5a5 };
        assert_eq!(uc.word(gpio + 0x700 + 4 * pin), expected, "GPIO {pin}");
    }
    assert_eq!(uc.word(spis + 0x500), 2, "SPIS0 disabled");
    assert_eq!(uc.word(spis + 0x554), 0, "SPIS0 format");
    for offset in [0x55c, 0x5c0] {
        assert_eq!(uc.word(spis + offset), 255, "SPIS0 padding");
    }
}

fn loader_bus(image: &[u8]) {
    let mut uc = machine(image);
    let spis = 0x4000_3000;
    let gpio = 0x5000_0000;
    for page in [spis, gpio] {
        uc.map(page, 0x1000, Prot::ALL);
        uc.write(page, &[0xa5; 0x1000]);
    }
    uc.set(R2, STACK + 8);
    uc.set(R3, STACK + 12);
    uc.set(R4, STACK + 16);
    uc.set(R7, LINK);
    uc.set(R11, RAM + 0x1000);
    configure_bus(&mut uc, spis, gpio, 0x3add8, 0x3af4e, false);
    println!("Historical loader SPIS0 pin selection and format passed");
}

pub const MONITOR_REQUESTS: [[u8; 8]; 6] = [
    *b"DS\x01\x00\x08\x00\x4c\x68",
    *b"DS\x04\x00\x08\x00\x09\xd4",
    *b"DS\x05\x00\x08\x00\xbd\xa2",
    *b"DS\x25\x00\x08\x00\xf3\x95",
    *b"DS\x22\x00\x08\x00\xde\xc4",
    *b"DS\x21\x00\x08\x00\x02\x5f",
];

fn check_monitor_requests(image: &[u8]) {
    let mut cases = 0;
    for start in 0..RING_SIZE {
        for frame in MONITOR_REQUESTS {
            for n in 1..=frame.len() {
                let mut uc = setup(image);
                command(&mut uc, &frame[..n], start);
                tick(&mut uc, WINDOW - 1, 2);
                tick(&mut uc, WINDOW, 4);
                cases += 1;
            }
        }
        let mut uc = setup(image);
        let mut offset = start;
        for frame in MONITOR_REQUESTS {
            command(&mut uc, &frame, offset);
            offset = (offset + frame.len()) % RING_SIZE;
        }
        tick(&mut uc, WINDOW - 1, 2);
        tick(&mut uc, WINDOW, 4);
    }
    println!("RF loader ignored {cases} monitor prefixes and {RING_SIZE} sequences");
}

pub fn replay(image: &[u8], package: &[u8]) {
    loader_bus(image);
    check_monitor_requests(image);
    for connected in [false, true] {
        let mut uc = setup(image);
        if connected {
            uc.write(LINK + 13, &[1]);
        }
        tick(&mut uc, WINDOW - 1, 2);
        tick(&mut uc, WINDOW, 4);
    }
    for damage in [Damage::None, Damage::Program, Damage::Seal] {
        let mut uc = setup(image);
        command(&mut uc, b"B", 0);
        tick(&mut uc, 1, 3);
        check_image(&mut uc, package, damage);
        tick(&mut uc, WINDOW + 1, 3);
        if damage == Damage::None {
            command(&mut uc, b"F", 0);
            tick(&mut uc, WINDOW + 2, 4);
        }
    }
    println!("RF loader waited for Finish only after Begin. Seal and program checks passed.");
}
