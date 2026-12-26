use crate::cpu::*;
use crate::loader::{SIO, execute};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub const BASE: u32 = FLASH + 0x5000;

pub fn scanner(package: &[u8]) -> Cpu {
    let mut uc = cpu();
    uc.write(BASE, package);
    uc
}

pub fn hooks(
    uc: &mut Cpu,
    offsets: &[u32],
    callback: impl FnMut(&mut Unicorn<'_, ()>, u64, u32) + Clone + 'static,
) {
    for &offset in offsets {
        let address = u64::from(BASE + offset);
        uc.add_code_hook(address, address, callback.clone())
            .unwrap();
    }
}

fn skip(uc: &mut Unicorn<'_, ()>, _: u64, _: u32) {
    uc.set(PC, uc.reg(LR));
}

pub fn copy_memory(uc: &mut Unicorn<'_, ()>, _: u64, _: u32) {
    let bytes = uc.read(uc.reg(R1), uc.reg(R2) as usize);
    uc.write(uc.reg(R0), &bytes);
    uc.set(PC, uc.reg(LR));
}

pub fn ring(address: u32, n: usize) -> Vec<u8> {
    assert!(n <= 256);
    let n = n as u16;
    let mut bytes = Vec::with_capacity(20);
    bytes.extend(0u32.to_le_bytes());
    bytes.extend(address.to_le_bytes());
    bytes.extend(
        [257, 0, n, n, 256 - n, 256]
            .into_iter()
            .flat_map(u16::to_le_bytes),
    );
    bytes
}

pub fn slot(cmd: u8, device: u8, payload: &[u8]) -> Vec<u8> {
    assert!(payload.len() <= 28);
    let mut out = vec![0x22, 3, cmd, device, payload.len() as u8, 0];
    out.extend(payload);
    let mut crc = 0u8;
    for byte in &out[2..] {
        crc ^= *byte;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 128 != 0 { 7 } else { 0 };
        }
    }
    out[5] = crc;
    out.resize(34, 0);
    out
}

fn stock_pipe_events(package: &[u8], pipe: u32) {
    let mut uc = scanner(package);
    let handles = 0x2000b4e0;
    let handle = handles + (pipe - 1) * 24;
    for i in 0..7 {
        let buffers = [0, 1, 2].map(|j| RAM + 0x200 + 32 * (3 * i + j));
        for buffer in buffers {
            uc.write(buffer + 8, &ring(0, 0)[8..18]);
        }
        let at = handles + i * 24;
        uc.put(at, BASE + 0x219c0 + i * 12);
        uc.put(at + 4, u32::from(i == pipe - 1));
        for (j, buffer) in buffers.into_iter().enumerate() {
            uc.put(at + 8 + j as u32 * 4, buffer);
        }
    }
    uc.put(RAM + 0x24, BASE + 0x15179);
    hooks(&mut uc, &[0x33d4, 0x56b8, 0xa964], skip);
    let dispatch = |uc: &mut Cpu, command: u16, value: u16| {
        uc.write(RAM + 0x102, &command.to_le_bytes());
        uc.write(RAM + 0x10c, &value.to_le_bytes());
        uc.set(R0, RAM);
        uc.set(R1, 1);
        uc.set(R2, RAM + 0x100);
        uc.set(LR, FLASH + 1);
        execute(uc, 0x5000 + 0x1310c, 0, 500);
    };
    for command in [0x4012, 0x4011, 0x4013, 0x4001] {
        dispatch(&mut uc, command, pipe as u16);
        if command == 0x4001 {
            assert_eq!(uc.read(handle + 4, 2), [0, 0], "stock restart cleared pipe");
            assert_eq!(uc.read(RAM, 2), [1, 1], "stock restart queued startup");
            continue;
        }
        assert_eq!(
            uc.read(0x2000b6ee, 1),
            [u8::from(command != 0x4013)],
            "stock link event"
        );
        assert_eq!(
            uc.read(handle + 5, 1),
            [u8::from(command == 0x4011)],
            "stock read flag"
        );
        if command == 0x4011 {
            uc.set(LR, FLASH + 1);
            execute(&mut uc, 0x5000 + 0x14480, 0, 200);
            assert_eq!(uc.reg(R0), handle, "stock selected read pipe");
            assert_eq!(uc.read(handle + 5, 1), [0], "stock consumed read flag");
            let tx = uc.word(handle + 16);
            uc.write(tx + 12, &[11, 0, 11, 0, 245, 0]);
            uc.write(handle + 20, &11u16.to_le_bytes());
            uc.write(RAM, &[2, 0x10]);
            uc.put(RAM + 0x18, handle);
            for (status, queued) in [(2, 11u16), (0, 0)] {
                dispatch(&mut uc, 0x8002, status);
                assert_eq!(uc.read(tx + 14, 2), queued.to_le_bytes(), "stock TX queue");
                assert_eq!(
                    uc.read(handle + 20, 2),
                    queued.to_le_bytes(),
                    "stock TX acknowledgement"
                );
            }
        }
    }
}

fn stock_radio_spi(package: &[u8]) {
    let mut uc = scanner(package);
    let link = RAM + 0x10000;
    setup_rings(&mut uc, link);
    let (tx, rx) = (uc.word(link + 0x1c), uc.word(link + 0x10));
    let wire = [
        0x44, 0x53, 0x19, 2, 12, 0, 0x78, 0x56, 0x34, 0x12, 0x0b, 0x21,
    ];
    let reply = [0x44, 0x53, 2, 0x80, 10, 0, 0, 0, 0x93, 10];
    uc.write(tx, &ring(tx + 32, wire.len()));
    uc.write(tx + 32, &wire);
    uc.write(link, &[1, 1]);
    uc.write(link + 8, &[1, 1]);
    uc.write(link + 0x20, &[72]);
    let writes = Rc::new(RefCell::new(Vec::new()));
    let status = Rc::new(Cell::new(0));
    let ready = Rc::new(Cell::new(false));
    let (out, code, flag) = (writes.clone(), status.clone(), ready.clone());
    hooks(
        &mut uc,
        &[
            0x31b8, 0x31fc, 0x3338, 0x3230, 0x32ec, 0x32b4, 0x3228, 0x33d4, 0x3b94,
        ],
        move |uc, addr, _| {
            let offset = addr as u32 - BASE;
            let (buf, n) = (uc.reg(R1), uc.reg(R2) as usize);
            let status = code.get();
            match offset {
                0x3338 | 0x3230 => {
                    out.borrow_mut().push(uc.read(buf, n));
                    if offset == 0x3338 {
                        uc.write(uc.reg(R3), &[2, status]);
                    }
                }
                0x32ec => {
                    assert_eq!(n, 2, "stock SPI header length");
                    uc.write(
                        buf,
                        &[
                            if status == 3 {
                                reply.len() as u8 + 2
                            } else {
                                2
                            },
                            status,
                        ],
                    );
                }
                0x32b4 => {
                    assert_eq!(n, reply.len(), "stock SPI body length");
                    uc.write(buf, &reply);
                }
                0x3b94 => uc.write(buf, &[u8::from(flag.get())]),
                _ => {}
            }
            uc.set(R0, 0);
            uc.set(PC, uc.reg(LR));
        },
    );
    hooks(&mut uc, &[0xa970], copy_memory);
    let mut advance = |expected: u8| {
        uc.set(R0, link);
        uc.set(LR, FLASH + 1);
        execute(&mut uc, 0x5000 + 0x12dbc, 0, 1000);
        assert_eq!(uc.read(link, 1), [expected], "stock SPI state");
    };
    for (value, step) in [
        (0, 3),
        (0x82, 4),
        (0x82, 5),
        (0x80, 6),
        (0x80, 7),
        (0, 8),
        (0x83, 9),
        (0x82, 1),
    ] {
        status.set(value);
        advance(step);
    }
    assert_eq!(
        *writes.borrow(),
        [vec![2, 1], vec![14, 3], wire.to_vec()],
        "stock SPI write"
    );
    advance(1);
    ready.set(true);
    advance(9);
    for (value, step) in [(0x85, 10), (0x85, 11), (3, 12), (0, 1)] {
        status.set(value);
        advance(step);
    }
    assert_eq!(
        *writes.borrow().last().unwrap(),
        [2, 2],
        "stock SPI receive request"
    );
    assert_eq!(uc.read(rx + 10, 2), [2, 0], "stock stripped SPI header");
    assert_eq!(uc.read(rx + 34, reply.len()), reply, "stock SPI read");
}

pub fn stock_brightness(package: &[u8]) {
    let mut uc = scanner(package);
    hooks(
        &mut uc,
        &[0xa666, 0xa58e, 0xa594, 0xa59a, 0xa5c2],
        |uc, addr, _| {
            let a = uc.reg(R0);
            let (x, y) = (f32::from_bits(a), f32::from_bits(uc.reg(R1)));
            let value = match addr as u32 - BASE {
                0xa666 => a as f32,
                0xa58e => x - y,
                0xa594 => x + y,
                0xa59a => x / y,
                _ => x * y,
            };
            uc.set(R0, value.to_bits());
            uc.set(PC, uc.reg(LR));
        },
    );
    for keys in 0..=255u8 {
        let strip = 255 - keys;
        uc.write(RAM + 0x3000, &[20, 5, 4, 0, keys, strip, 0, 1]);
        uc.set(R1, RAM + 0x3000);
        uc.set(LR, BASE + 1);
        execute(&mut uc, 0x15418, 0x5000, 400);
        for (offset, expected) in [
            (0x29a4, f64::from(keys) * 0.8 / 255.0),
            (0x29a8, f64::from(strip) * 0.5 / 255.0),
        ] {
            let actual = f32::from_bits(uc.word(RAM + offset));
            assert!(
                (f64::from(actual) - expected).abs() < 1e-7,
                "stock brightness {keys} {strip}: {actual}"
            );
        }
    }
    println!("Stock brightness command passed all 256 levels, keys 80%, strip 50%");
}

pub fn stock_strip_power(package: &[u8]) {
    let mut uc = scanner(package);
    uc.map(SIO, 4096, Prot::ALL);
    uc.map(0x40014000, 4096, Prot::ALL);
    uc.map(0x4001c000, 8192, Prot::ALL);
    uc.set(R0, RAM);
    execute(&mut uc, 0x5000 + 0xbe9c, 0x5000 + 0x1d28, 200);
    assert_eq!(uc.reg(R0), 16, "stock GPIO allocation");
    uc.set(R0, RAM + 0x100);
    execute(&mut uc, 0x5000 + 0x3d18, 0x5000 + 0xbecc, 200);
    assert_eq!(uc.word(RAM + 0xb68c), RAM + 0x100, "stock strip handle");
    assert_eq!(uc.word(0x40014004 + 14 * 8), 5, "stock strip SIO");
    for offset in [36, 20] {
        assert_eq!(uc.word(SIO + offset), 1 << 14, "stock strip high");
    }
    for off in [true, false] {
        for offset in [20, 24, 36] {
            uc.put(SIO + offset, 0);
        }
        uc.write(RAM + 0x2824 + 0x161, &[u8::from(off)]);
        execute(&mut uc, 0x5000 + 0xe000, 0x5000 + 0x4f30, 200);
        execute(
            &mut uc,
            0x5000 + 0xe01c,
            0x5000 + if off { 0xe03a } else { 0xe052 },
            200,
        );
        assert_eq!(uc.word(SIO + 36), 1 << 14, "stock strip output");
        assert_eq!(
            uc.word(SIO + if off { 24 } else { 20 }),
            1 << 14,
            "stock strip gate"
        );
        assert_eq!(
            uc.word(SIO + if off { 20 } else { 24 }),
            0,
            "unexpected strip toggle"
        );
    }
    println!("Stock GPIO 14 high on startup and frame, low with strip disabled");
}

const STAGE: u32 = RAM + 0x1fe8;
const CONFIG: u32 = RAM + 0x2664;
const SECTOR: u32 = 0x101ff000;
const REPLY: u32 = RAM + 0x32000;
const QUEUE: u32 = REPLY + 0x100;
const OUT: u32 = REPLY + 0x200;
const SETTINGS: u32 = REPLY + 0x400;
const LINK: u32 = RAM + 0xb6ee;
const ROLE: u32 = RAM + 0x15be;
const CABLE: u32 = RAM + 0xb6ef;
const RELAY: u32 = RAM + 0xb6f0;
const RECONFIGURE: u32 = RAM + 0xb6f1;
const INCOMING: u32 = RAM + 0x33000;
const MSG: u32 = RAM + 0x34000;
const CABLE_SPI: u32 = RAM + 0x35000;
const RADIO: u32 = RAM + 0x36000;
const SOURCE: u32 = RAM + 0x39000;

fn handle(pipe: u8) -> u32 {
    RAM + 0xb4e0 + u32::from(pipe - 1) * 24
}
fn byte(uc: &Cpu, addr: u32) -> u8 {
    uc.read(addr, 1)[0]
}
fn half_word(uc: &Cpu, addr: u32) -> usize {
    u16::from_le_bytes(uc.read(addr, 2).try_into().unwrap()) as usize
}
fn hex(uc: &Cpu, addr: u32, n: usize) -> String {
    uc.read(addr, n)
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
fn outgoing(uc: &Cpu) -> String {
    hex(uc, OUT, byte(uc, QUEUE + 14) as usize)
}
fn call(uc: &mut Cpu, offset: u32, arg: u32) {
    uc.set(R0, arg);
    uc.set(LR, FLASH + 1);
    execute(uc, 0x5000 + offset, 0, 4000);
}
fn ack(uc: &mut Cpu, command: u16, status: u16) {
    uc.write(REPLY + 2, &command.to_le_bytes());
    uc.write(REPLY + 12, &status.to_le_bytes());
    uc.set(R0, STAGE);
    uc.set(R1, 1);
    uc.set(R2, REPLY);
    uc.set(LR, FLASH + 1);
    execute(uc, 0x5000 + 0x1310c, 0, 2000);
}
fn setup_frames(selected: u8, docked: bool) -> [(u8, &'static str, u16); 8] {
    [
        (1, "4453010008004c68", 0x8001),
        (2, "44530400080009d4", 0x8004),
        (3, "445305000800bda2", 0x8005),
        (
            7,
            if docked {
                "4453130009000166c6"
            } else {
                "4453130009000205f6"
            },
            0x8002,
        ),
        (9, "445317020900082133", 0x8002),
        (11, "445319020c00785634120b21", 0x8002),
        (13, "445311000800eb73", 0x8002),
        (
            15,
            if selected == 1 {
                "44531500090001e30b"
            } else {
                "44531500090002803b"
            },
            0x8002,
        ),
    ]
}

fn stock_open_pipe(package: &[u8], pipe: u8) {
    let mut uc = scanner(package);
    uc.write(RAM, &package[0x34088..0x35648]);
    uc.mem_protect((RAM + 0x1000).into(), 0x1000, Prot::ALL)
        .unwrap();
    uc.map(SECTOR, 4096, Prot::READ);
    let writes = Rc::new(RefCell::new(Vec::new()));
    let record = writes.clone();
    hooks(
        &mut uc,
        &[
            0x1d28, 0x5864, 0x3638, 0x5904, 0x5984, 0xff78, 0x14184, 0x16c4, 0x16dc, 0x3678,
        ],
        move |uc, addr, _| {
            let offset = addr as u32 - BASE;
            match offset {
                0x16c4 => uc.set(R0, QUEUE),
                0x1d28 => {
                    assert_eq!(uc.reg(R0), 4, "stock address allocation");
                    uc.set(R0, SETTINGS);
                }
                0x3638 => uc.set(R0, 0),
                0x5904 | 0x5984 => {
                    let (src, n) = (uc.reg(R1), uc.reg(R2));
                    if offset == 0x5904 {
                        assert_eq!((src, n), (SECTOR, 1), "stock address erase extent");
                        uc.write(SECTOR, &[255; 4096]);
                    } else {
                        assert_eq!((src, n), (SETTINGS, 4), "stock address write length");
                        uc.write(SECTOR, &uc.read(src, n as usize));
                    }
                    record.borrow_mut().push(offset);
                    uc.write(0x200027dc + 8, &[0]);
                    uc.set(R0, 0);
                }
                _ => {}
            }
            uc.set(PC, uc.reg(LR));
        },
    );
    hooks(&mut uc, &[0xa970], copy_memory);
    let handle = handle(pipe);
    uc.put(handle, BASE + 0x219c0 + u32::from(pipe - 1) * 12);
    uc.put(STAGE + 0x24, BASE + 0x15179);
    uc.write(0x2000b6f4, &[pipe - 1]);
    let load_address = |uc: &mut Cpu, expected: u32| {
        uc.put(SETTINGS, 0);
        uc.put(0x20002e4c, 0);
        uc.write(CONFIG, &[0; 16]);
        uc.set(SP, RAM + 0x40000);
        execute(uc, 0x5000 + 0x154e4, 0x5000 + 0x15504, 500);
        uc.set(SP, RAM + 0x40000);
        assert_eq!(uc.word(CONFIG + 8), SECTOR, "stock address sector");
        assert_eq!(uc.word(SETTINGS), expected, "stock address shadow");
        assert_eq!(uc.word(0x20002e4c), expected, "stock boot address");
    };
    uc.write(SECTOR, &[255; 4096]);
    for count in 0..=4 {
        let mut partial = 0x12345678u32.to_le_bytes();
        partial[count..].fill(0xff);
        uc.write(SECTOR, &partial);
        load_address(&mut uc, u32::from_le_bytes(partial));
    }
    uc.write(SECTOR + 4, &[0xa5; 4092]);
    uc.put(SECTOR, 0xaabbccdd);
    load_address(&mut uc, 0xaabbccdd);
    for (address, changed) in [(0, false), (0x12345678, true), (0x12345678, false)] {
        let previous = uc.word(SECTOR);
        writes.borrow_mut().clear();
        uc.put(REPLY + 4, address);
        uc.put(STAGE, 0);
        uc.put(STAGE + 0x30, 0);
        uc.set(R1, REPLY);
        uc.set(LR, FLASH + 1);
        execute(&mut uc, 0x5000 + 0x14c44, 0, 500);
        if changed {
            assert_eq!(uc.read(SECTOR + 4, 4092), [255; 4092], "stock erase tail");
        }
        assert_eq!(
            uc.word(SECTOR),
            if address == 0 { previous } else { address },
            "stock address in flash model"
        );
        assert_eq!(
            *writes.borrow(),
            if changed {
                vec![0x5904, 0x5984]
            } else {
                vec![]
            },
            "stock address writes"
        );
        assert_eq!(
            uc.word(STAGE),
            if address == 0 { 0 } else { 0xb01 },
            "stock address queue"
        );
        assert_eq!(uc.word(STAGE + 0x30), address, "stock address argument");
    }
    load_address(&mut uc, 0x12345678);
    uc.put(STAGE + 0x30, 0);
    uc.put(REPLY + 4, 0);
    uc.put(STAGE, 0x302);
    ack(&mut uc, 0x8005, 0);
    for (step, frame, command) in setup_frames(pipe, false).into_iter().skip(3) {
        assert_eq!(uc.read(STAGE, 2), [1, step], "stock pipe setup step");
        uc.write(QUEUE, &ring(OUT, 0));
        uc.set(LR, FLASH + 1);
        execute(&mut uc, 0x5000 + 0x13a94, 0, 4000);
        assert_eq!(
            hex(&uc, OUT, half_word(&uc, QUEUE + 14)),
            frame,
            "stock pipe setup frame"
        );
        ack(&mut uc, command, 2);
        assert_eq!(uc.read(STAGE, 2), [2, step], "stock setup still pending");
        ack(&mut uc, command, 0);
    }
    assert_eq!(uc.read(STAGE, 2), [0, 0], "stock pipe setup finished");
    assert_eq!(uc.read(handle + 4, 2), [1, 0], "stock pipe opened");
    ack(&mut uc, 0x4012, pipe.into());
    stock_cable_return(&mut uc, pipe);
    writes.borrow_mut().clear();
    uc.put(REPLY + 4, 0xaabbccdd);
    uc.set(R1, REPLY);
    uc.set(LR, FLASH + 1);
    execute(&mut uc, 0x5000 + 0x14c44, 0, 500);
    uc.write(QUEUE, &ring(OUT, 0));
    uc.set(LR, FLASH + 1);
    execute(&mut uc, 0x5000 + 0x13a94, 0, 4000);
    assert_eq!(
        *writes.borrow(),
        [0x5904, 0x5984],
        "pairing change on an active pipe"
    );
    assert_eq!(uc.read(STAGE, 2), [2, 11], "pending address change");
    assert_eq!(
        hex(&uc, OUT, 12),
        "445319020c00ddccbbaab5e5",
        "new address frame"
    );
    ack(&mut uc, 0x8002, 0x10b);
    assert_eq!(uc.read(STAGE, 2), [0, 0], "address rejection still pending");
    assert_eq!(
        uc.word(SECTOR),
        0xaabbccdd,
        "rejected address in simulated flash"
    );
    assert_eq!(
        uc.read(STAGE + 0x16, 1),
        [1],
        "enabled flag after rejection"
    );
    let tx = REPLY + 0x2000;
    uc.put(handle + 16, tx);
    uc.write(tx, &ring(tx + 32, 0));
    uc.write(QUEUE, &ring(OUT, 0));
    for _ in 0..8 {
        uc.set(LR, FLASH + 1);
        execute(&mut uc, 0x5000 + 0x13a94, 0, 4000);
        assert_eq!(uc.read(STAGE, 2), [0, 0], "unexpected address retry");
        assert_eq!(uc.read(QUEUE + 14, 2), [0, 0], "unexpected radio traffic");
    }
}

fn routed_slot(cmd: u8, device: u8, payload: &[u8], length: usize) -> Vec<u8> {
    [b"DP".as_slice(), &slot(cmd, device, payload)[2..2 + length]].concat()
}

fn receive(uc: &mut Cpu, selected: u8, data: &[u8]) {
    uc.write(SOURCE, &ring(SOURCE + 32, data.len()));
    uc.write(SOURCE + 32, data);
    uc.put(REPLY + 16, SOURCE);
    uc.put(REPLY + 20, (data.len() as u32) << 16);
    ack(
        uc,
        if selected == 1 { 0x801f } else { 0x8211 },
        selected.into(),
    );
}

fn incoming(uc: &mut Cpu, cmd: u8, device: u8, payload: &[u8]) {
    uc.write(INCOMING, &ring(INCOMING + 32, 32));
    uc.write(INCOMING + 32, &slot(cmd, device, payload)[2..]);
}

fn handshake(uc: &mut Cpu, pipe: u8, selected: u8, delay: u8) {
    let before = uc.read(RAM, 0x40000);
    let cable = Rc::new(RefCell::new(Vec::new()));
    let radio = Rc::new(RefCell::new(Vec::new()));
    let hooks = [0x15de6, 0x15e1a, 0x1624a, 0x56fc, 0x579c].map(|offset| {
        let addr = u64::from(BASE + offset);
        let (c, r) = (cable.clone(), radio.clone());
        uc.add_code_hook(addr, addr, move |uc, _, _| {
            if offset != 0x579c {
                if offset == 0x56fc {
                    r.borrow_mut().push(uc.read(uc.reg(R1), 6));
                } else {
                    c.borrow_mut().push(uc.read(uc.reg(R1), 4));
                    return;
                }
            }
            uc.set(R0, u32::from(offset == 0x579c));
            uc.set(PC, uc.reg(LR));
        })
        .unwrap()
    });
    let (local, remote) = (8 + pipe, 8 + selected);
    assert_eq!(
        (byte(uc, RAM + 0xb6f2), byte(uc, RAM + 0xb6eb)),
        (0, 0),
        "premature dock"
    );
    let tick = |uc: &mut Cpu| {
        execute(uc, 0x5000 + 0x1073e, 0x5000 + 0x10746, 8000);
        assert!(
            byte(uc, CABLE) != 0 && byte(uc, LINK) != 0 && byte(uc, RECONFIGURE) == 0,
            "lost dock"
        );
    };
    for cmd in [1, 2] {
        tick(uc);
        assert_eq!(
            cable.borrow_mut().pop().unwrap(),
            slot(cmd, local, &[])[2..6],
            "local request"
        );
        incoming(uc, cmd, local, &[]);
        tick(uc);
        assert_eq!(
            byte(uc, RAM + 0xb6f2),
            u8::from(cmd == 2),
            "local connection"
        );
    }
    for _ in 0..delay {
        tick(uc);
    }
    ack(uc, 0x4011, selected.into());
    uc.write(QUEUE, &ring(OUT, 0));
    tick(uc);
    tick(uc);
    assert_eq!(uc.read(STAGE, 2), [2, 17], "dock handshake read");
    assert_eq!(*radio.borrow(), [routed_slot(1, 6, &[], 4)], "host probe");
    receive(uc, selected, &routed_slot(2, 2 + selected, &[], 4));
    tick(uc);
    assert_eq!(byte(uc, RAM + 0xb6eb), 1, "remote connection");
    assert_eq!(
        *cable.borrow(),
        [&slot(2, remote, &[])[2..6]],
        "remote notification"
    );
    tick(uc);
    assert_eq!(
        radio.borrow()[1..],
        [routed_slot(2, 6, &[], 4)],
        "host confirmation"
    );
    assert_eq!(uc.read(RAM + 0x15c0, 4), [1, 4, 1, 4], "dock phases");
    for _ in 0..8 {
        tick(uc);
    }
    assert_eq!(byte(uc, STAGE), 0, "unexpected restart");
    for hook in hooks {
        uc.remove_hook(hook).unwrap();
    }
    uc.write(RAM, &before);
}

fn forward_lighting(uc: &mut Cpu, pipe: u8, selected: u8) {
    let sent = Rc::new(RefCell::new(Vec::new()));
    let captured = sent.clone();
    let addr = u64::from(BASE + 0x56fc);
    let hook = uc
        .add_code_hook(addr, addr, move |uc, _, _| {
            captured.borrow_mut().push(uc.read(uc.reg(R1), 34));
            uc.set(R0, 0);
            uc.set(PC, uc.reg(LR));
        })
        .unwrap();
    let before = uc.read(RAM, 0x40000);
    let payload: Vec<_> = (0..24).collect();
    for enabled in [false, true] {
        for target in [8, 8 + pipe, 8 + selected] {
            uc.write(RAM, &before);
            uc.write(RAM + 0xb6eb, &[u8::from(enabled)]);
            incoming(uc, 21, target, &payload);
            sent.borrow_mut().clear();
            call(uc, 0x15f44, 0);
            let expected = if enabled && target != 8 + pipe {
                vec![routed_slot(21, 6, &payload, 32)]
            } else {
                vec![]
            };
            assert_eq!(
                *sent.borrow(),
                expected,
                "stock relay lighting {pipe} {target}"
            );
        }
    }
    uc.remove_hook(hook).unwrap();
    uc.write(RAM, &before);
}

fn buffers(uc: &mut Cpu, handle: u32) {
    for offset in [8, 12] {
        uc.write(uc.word(handle + offset), &ring(SOURCE + offset * 128, 0));
    }
}

fn forward_read(uc: &mut Cpu, pipe: u8, selected: u8, docked: bool) {
    let handle = uc.word(STAGE + 0x18);
    buffers(uc, handle);
    if docked {
        forward_lighting(uc, pipe, selected);
    }
    let waiting = uc.read(RAM, 0x40000);
    for (enabled, valid, key) in [
        (true, true, 4),
        (true, true, 0),
        (false, true, 4),
        (true, false, 4),
    ] {
        uc.write(RAM, &waiting);
        uc.write(RAM + 0xb6f2, &[u8::from(enabled)]);
        let rows = [0, key, 0, 0, 0];
        let mut data = routed_slot(10, 2 + selected, &rows, 9);
        if !valid {
            data[5] ^= 1;
        }
        receive(uc, selected, &data);
        assert_eq!(byte(uc, STAGE), 0, "stock read reply");
        assert_eq!(
            byte(uc, uc.word(handle + 12) + 14) as usize,
            data.len(),
            "stock read size"
        );
        let sent = Rc::new(RefCell::new(Vec::new()));
        let captured = sent.clone();
        let addr = u64::from(BASE + 0x1624a);
        let hook = uc
            .add_code_hook(addr, addr, move |uc, _, _| {
                captured.borrow_mut().push(uc.read(uc.reg(R1), 32));
            })
            .unwrap();
        call(uc, 0x14fa0, 0);
        uc.remove_hook(hook).unwrap();
        let expected = if docked && enabled && valid {
            vec![slot(10, 8 + selected, &rows)[2..].to_vec()]
        } else {
            vec![]
        };
        assert_eq!(*sent.borrow(), expected, "stock relay output");
    }
}

fn setup_rings(uc: &mut Cpu, link: u32) {
    for i in 0..4 {
        let buffer = link + (i + 1) * 0x200;
        uc.put(link + 0x10 + i * 4, buffer);
        uc.write(buffer, &ring(buffer + 32, 0));
    }
}

fn after_dock_reset(uc: &mut Cpu, pipe: u8, docked: bool, expired: &Cell<bool>) {
    for index in 0..7 {
        let h = RAM + 0xb4e0 + index * 24;
        if index < 2 {
            uc.put(h, BASE + 0x219c0 + index * 12);
        }
        for j in 0..3 {
            let buf = RAM + 0x37000 + (3 * index + j) * 32;
            uc.put(h + 8 + j * 4, buf);
        }
    }
    setup_rings(uc, RADIO);
    uc.write(RADIO, &[1, 1]);
    assert!(
        byte(uc, CABLE_SPI + 1) != 0 && byte(uc, CABLE) != 0,
        "missing cable before reset"
    );
    call(uc, 0x13a94, 0);
    assert_eq!(byte(uc, STAGE), 3, "early dock restart");
    expired.set(true);
    call(uc, 0x13a94, 0);
    expired.set(false);
    assert_eq!(uc.read(RADIO, 2), [2, 0], "radio SPI reset");
    assert!(
        byte(uc, CABLE_SPI + 1) != 0 && byte(uc, CABLE) != 0 && byte(uc, RELAY) == u8::from(docked),
        "cable changed during radio reset"
    );
    assert_eq!(byte(uc, RECONFIGURE), 0, "unexpected second radio reset");
    let selected = if docked { 3 - pipe } else { pipe };
    for (step, frame, reply) in setup_frames(selected, docked) {
        assert_eq!(uc.read(STAGE, 2), [1, step], "dock startup step");
        uc.write(QUEUE, &ring(OUT, 0));
        call(uc, 0x13a94, 0);
        assert_eq!(outgoing(uc), frame, "dock frame");
        if reply == 0x8002 {
            ack(uc, reply, 2);
            assert_eq!(uc.read(STAGE, 2), [2, step], "dock pending");
        }
        ack(uc, reply, u16::from(reply == 0x8001));
    }
    assert_eq!(
        (byte(uc, STAGE), byte(uc, ROLE)),
        (0, 1 + u8::from(docked)),
        "dock setup completion"
    );
    assert_eq!(byte(uc, handle(selected) + 4), 1, "dock open pipe");
    assert_eq!(
        (byte(uc, LINK), byte(uc, RECONFIGURE)),
        (0, 0),
        "dock premature link"
    );
    ack(uc, 0x4012, selected.into());
    assert_ne!(byte(uc, LINK), 0, "dock link event");
    uc.put(RAM + 0x2e60, RAM + 0x39800);
    uc.write(RAM + 0x39800, &[pipe, if docked { 8 + pipe } else { pipe }]);
    if docked {
        buffers(uc, handle(selected));
        for delay in [0, 1, 8] {
            handshake(uc, pipe, selected, delay);
        }
    }
    ack(uc, 0x4011, selected.into());
    uc.write(QUEUE, &ring(OUT, 0));
    call(uc, 0x13a94, 0);
    assert_eq!(uc.word(STAGE + 0x18), handle(selected), "dock read pipe");
    call(uc, 0x13a94, 0);
    let expected = if selected == 1 {
        "44531f000800b1d1"
    } else {
        "4453110208008b1d"
    };
    assert_eq!(outgoing(uc), expected, "dock read command");
    forward_read(uc, pipe, selected, docked);
}

fn stock_cable_return(uc: &mut Cpu, pipe: u8) {
    for offset in [0x1641c, 0x1618c] {
        assert_eq!(uc.word(BASE + offset), RAM + 0x2e5c, "cable handle");
    }
    for offset in [0x15824, 0x15440, 0x1537c] {
        assert_eq!(uc.word(BASE + offset), RAM + 0x2e50, "radio handle");
    }
    uc.put(RAM + 0x2e5c, CABLE_SPI);
    uc.put(RAM + 0x2e50, RADIO);
    let callback = uc.word(BASE + 0x16420);
    assert_eq!(callback, BASE + 0x1610d, "stock cable callback address");
    let status = Rc::new(Cell::new(0x82));
    let expired = Rc::new(Cell::new(false));
    let (code, timeout) = (status.clone(), expired.clone());
    hooks(
        uc,
        &[
            0x16ac, 0x16d0, 0xa964, 0x33d4, 0xd644, 0x12dbc, 0xff50, 0x31b8, 0x31fc, 0x32ec, 0x3794,
        ],
        move |uc, addr, _| {
            match addr as u32 - BASE {
                0x12dbc if uc.reg(R0) == CABLE_SPI => return,
                0x32ec => {
                    assert_eq!(uc.reg(R2), 2, "cable header length");
                    uc.write(uc.reg(R1), &[2, code.get()]);
                }
                0x31b8 | 0x31fc => uc.set(R0, 0),
                0x3794 => uc.set(R0, u32::from(timeout.get())),
                0x16d0 => {
                    assert_eq!(uc.reg(R2), 32, "dock packet length");
                    uc.set(R0, 1);
                }
                0x16ac => uc.set(R0, INCOMING),
                0xa964 => uc.write(uc.reg(R0), &vec![0; uc.reg(R2) as usize]),
                _ => {}
            }
            uc.set(PC, uc.reg(LR));
        },
    );
    assert_eq!(
        (byte(uc, STAGE + 0x16), byte(uc, LINK)),
        (1, 1),
        "active radio"
    );
    uc.write(RAM + 0x1e60, &[0; 8]);
    setup_rings(uc, CABLE_SPI);
    uc.put(CABLE_SPI + 0x30, 100);
    uc.put(CABLE_SPI + 0x34, 1000);
    uc.put(CABLE_SPI + 0x48, callback);
    uc.write(CABLE_SPI, &[13, 0]);
    uc.write(CABLE, &[0]);
    call(uc, 0x12dbc, CABLE_SPI);
    assert_eq!(
        (byte(uc, CABLE), byte(uc, CABLE_SPI)),
        (0, 13),
        "early stock cable retry"
    );
    for state in [2, 13] {
        for value in 0..=255 {
            uc.write(CABLE_SPI, &[state, 0]);
            uc.write(CABLE, &[0]);
            expired.set(state == 13);
            status.set(value);
            call(uc, 0x12dbc, CABLE_SPI);
            let attached = u8::from((1..255).contains(&value));
            assert_eq!(
                (byte(uc, CABLE), byte(uc, CABLE_SPI + 1)),
                (attached, attached),
                "stock cable {state} {value}"
            );
            assert_eq!(
                byte(uc, CABLE_SPI),
                if attached == 1 { 1 } else { state },
                "stock cable state"
            );
        }
    }
    uc.write(CABLE, &[0]);
    uc.write(CABLE_SPI, &[2, 0]);
    let snapshot = uc.read(RAM, 0x40000);
    let attach = |uc: &mut Cpu, docked: bool, sender: u8| {
        uc.write(RELAY, &[u8::from(docked)]);
        uc.write(ROLE, &[1 + u8::from(docked)]);
        incoming(uc, 1, sender, &[]);
        uc.write(QUEUE, &ring(OUT, 0));
        uc.write(CABLE, &[0]);
        expired.set(false);
        status.set(0x82);
        call(uc, 0x12dbc, CABLE_SPI);
    };
    let reconfigure = |uc: &mut Cpu, restart: bool| {
        assert_eq!(
            byte(uc, RECONFIGURE),
            u8::from(restart),
            "radio reconfiguration flag"
        );
        call(uc, 0x16128, 0);
        assert_eq!(byte(uc, RECONFIGURE), 0, "reconfiguration still pending");
        if restart {
            assert_eq!(uc.read(STAGE, 2), [1, 4], "stock restart request");
            assert_eq!(byte(uc, LINK), 0, "link retained on reconfiguration");
            call(uc, 0x13a94, 0);
            assert_eq!(outgoing(uc), "4453030008002485", "reconfiguration frame");
        }
    };
    for docked in [false, true] {
        for sender in [5, 7, 8, 9, 10] {
            uc.write(RAM, &snapshot);
            attach(uc, docked, sender);
            call(uc, 0x15c80, MSG);
            let restart = docked != (sender >= 8);
            let routed = u8::from(sender == 8 || (docked && matches!(sender, 9 | 10)));
            assert_eq!(byte(uc, CABLE), 1, "dock probe detached");
            assert_eq!(
                byte(uc, MSG),
                if restart { 4 } else { 1 },
                "dock probe delivery"
            );
            assert_eq!(
                (byte(uc, ROLE), byte(uc, RELAY)),
                (1 + routed, routed),
                "dock role"
            );
            reconfigure(uc, restart);
            if restart {
                if matches!(sender, 5 | 8) {
                    after_dock_reset(uc, pipe, sender == 8, &expired);
                }
            } else {
                assert!(
                    byte(uc, STAGE) == 0 && byte(uc, LINK) != 0,
                    "unexpected dock restart"
                );
            }
        }
    }
    for (sender, enabled, connected) in [
        (5, true, true),
        (5, true, false),
        (7, true, true),
        (7, true, false),
        (5, false, false),
        (8, true, true),
    ] {
        uc.write(RAM, &snapshot);
        uc.write(STAGE + 0x16, &[u8::from(enabled)]);
        uc.write(LINK, &[u8::from(connected)]);
        let switched = sender == 8;
        attach(uc, switched, sender);
        assert_eq!(byte(uc, CABLE), 1, "stock cable attached");
        call(uc, 0x15c80, MSG);
        assert_eq!(
            (byte(uc, MSG), byte(uc, RECONFIGURE)),
            (1, 0),
            "stock cable sender"
        );
        assert_eq!(
            (byte(uc, ROLE), byte(uc, RELAY)),
            (1 + u8::from(switched), u8::from(switched)),
            "cable role"
        );
        uc.write(CABLE_SPI + 0x2c, &[1]);
        call(uc, 0x12dbc, CABLE_SPI);
        assert_eq!(byte(uc, CABLE_SPI), 9, "stock cable poll");
        status.set(0xff);
        call(uc, 0x12dbc, CABLE_SPI);
        assert!(
            byte(uc, CABLE_SPI) == 9 && byte(uc, CABLE) != 0,
            "premature cable loss"
        );
        expired.set(true);
        call(uc, 0x12dbc, CABLE_SPI);
        assert_eq!(byte(uc, CABLE_SPI), 13, "stock cable retry");
        let restart = switched || !enabled;
        assert_eq!(
            (byte(uc, CABLE), byte(uc, ROLE)),
            (0, 1),
            "stock cable detached"
        );
        reconfigure(uc, restart);
        if !restart {
            assert_eq!(
                (byte(uc, STAGE), byte(uc, LINK)),
                (0, u8::from(connected)),
                "radio not retained"
            );
            assert_eq!(
                (byte(uc, handle(pipe) + 4), byte(uc, STAGE + 0x16)),
                (1, 1),
                "radio disabled"
            );
        }
    }
    uc.write(RAM, &snapshot);
}

pub fn stock_frames(package: &[u8]) {
    stock_radio_spi(package);
    for pipe in [1, 2] {
        stock_open_pipe(package, pipe);
        stock_pipe_events(package, pipe.into());
    }
    println!("Six combined stock cable and radio handshakes stayed connected");
    println!("Stock radio reply routing matched 16 input and 12 lighting cases");
    println!("Four stock role changes reset only the radio SPI link");
    println!("Stock SPI cable detection matched all 1,024 status cases");
    println!(
        "Stock cable return retained enabled RF in eight cases and requested reconfiguration in four"
    );
    println!(
        "Both stock hands kept the rejected address in simulated flash without an immediate retry"
    );
    for (offset, pipe, expected) in [
        (0x2340, 0, "4453010008004c68"),
        (0x2450, 0, "44530400080009d4"),
        (0x24d8, 0, "445305000800bda2"),
        (0x2c0c, 0, "445325000800f395"),
        (0x2e2c, 0, "445322000800dec4"),
        (0x2c94, 0, "445321000800025f"),
        (0x27f8, 1, "44531700130044500a0305ce010000000079aa"),
        (0x27f8, 2, "44531800130044500a0405b70100000000cd3f"),
        (0x2958, 1, "44531f000800b1d1"),
        (0x2958, 2, "4453110208008b1d"),
    ] {
        let mut uc = scanner(package);
        uc.write(RAM, &ring(RAM + 256, 0));
        if pipe != 0 {
            let payload = routed_slot(10, pipe + 2, &[1, 0, 0, 0, 0], 9);
            uc.write(RAM + 32, &ring(RAM + 512, payload.len()));
            uc.write(RAM + 512, &payload);
            uc.put(RAM + 64, pipe.into());
            uc.put(RAM + 68, RAM + 32);
            uc.write(RAM + 72, &[0, 0]);
            uc.set(R1, RAM + 64);
        }
        uc.set(R0, RAM);
        uc.set(LR, FLASH + 1);
        hooks(&mut uc, &[0xa970], copy_memory);
        execute(&mut uc, 0x5000 + offset, 0, 3000);
        assert_eq!(uc.reg(R0), 0, "frame builder");
        assert_eq!(
            hex(&uc, RAM + 256, half_word(&uc, RAM + 14)),
            expected,
            "stock coprocessor frame"
        );
    }
    println!(
        "Stock ARM address handling, startup, link events and frames matched on both radio pipes"
    );
}
