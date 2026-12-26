use crate::cpu::*;
use firmware_tools::sha256;
use settings_store::crc32;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub const CLK: u32 = 0x40008000;
pub const RESET: u32 = 0x4000c000;
pub const SYS: u32 = 0x40028000;
pub const USB: u32 = 0x4002c000;
pub const TIMER: u32 = 0x40054028;
pub const WD: u32 = 0x40058000;
pub const SPI: u32 = 0x4003c000;
pub const SIO: u32 = 0xd0000000;
pub const DMA: u32 = 0x50000000;
pub const PIO: u32 = 0x50200000;
pub const MASK: u32 = 0x1fbeda3;
pub const KEY_LED_CURRENT: u8 = 12;
pub const STRIP_LIMIT: u8 = 4;
pub const FULL: u8 = 255;

pub fn key_current(strip: u8) -> u8 {
    match strip {
        64 => 37,
        FULL => FULL,
        _ => KEY_LED_CURRENT,
    }
}

pub fn read_file(path: &Path, digest: &str) -> Vec<u8> {
    let data = fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(sha256(&data), digest, "unexpected file {}", path.display());
    data
}

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}

pub fn loader_image(path: &Path) -> Vec<u8> {
    let data = read_file(
        path,
        "d4f81277d51ab507fc41bfee44a31b54a478a6647ab232d3d9432ce3e4df37b6",
    );
    let mut image = Vec::with_capacity(74 * 256);
    assert_eq!(data.len(), 74 * 512);
    for (index, block) in data.as_chunks::<512>().0.iter().enumerate() {
        let i = index as u32;
        let expected = [
            0x0a324655,
            0x9e5d5157,
            0x2000,
            FLASH + i * 256,
            256,
            i,
            74,
            0xe48bff56,
        ];
        assert_eq!(
            std::array::from_fn(|j| u32_at(block, j * 4)),
            expected,
            "UF2 block {i}"
        );
        assert_eq!(u32_at(block, 508), 0x0ab16f30, "UF2 trailer");
        image.extend_from_slice(&block[32..288]);
    }
    image
}

pub fn execute(uc: &mut Cpu, start: u32, stop: u32, count: usize) {
    uc.run(FLASH + (start | 1), FLASH + stop, count);
    assert_eq!(
        uc.reg(PC),
        FLASH + stop,
        "did not reach {stop:#x} from {start:#x}"
    );
}

fn step(uc: &mut Cpu, start: u32, stop: u32) {
    execute(uc, start, stop, 200);
}

fn resume_to(uc: &mut Cpu, stop: u32) {
    let start = uc.reg(LR) - FLASH;
    step(uc, start, stop);
}

fn read_region(uc: &mut Cpu, offset: u32, expected: &[u8]) {
    let saved_sp = uc.reg(SP);
    let dispatch = 0x910 + 2 * u32::from(uc.read(FLASH + 0x910 + u32::from(b'R' - b'B'), 1)[0]);
    step(uc, dispatch, 0x354);
    assert_eq!(uc.reg(R1), 8, "region request size");
    let addr = uc.reg(R0);
    uc.put(addr, 0x5000 + offset);
    uc.put(addr + 4, expected.len() as u32);
    resume_to(uc, 0x39ac);
    let src = uc.reg(R1);
    let size = uc.reg(R2) as usize;
    assert_eq!(
        (src, size),
        (FLASH + 0x5000 + offset, expected.len()),
        "read extent"
    );
    uc.write(uc.reg(R0), &uc.read(src, size));
    resume_to(uc, 0x4b0);
    assert_eq!(uc.reg(R1) as usize, expected.len(), "read reply size");
    assert_eq!(uc.read(uc.reg(R0), size), expected, "read reply");
    uc.set(SP, saved_sp);
}

#[derive(Clone, Copy, Debug)]
pub enum Damage {
    Erased,
    Byte(usize),
}

#[derive(Clone, Copy)]
pub enum Validator {
    Historical,
    Service,
}

pub fn validate(uc: &mut Cpu, package: &[u8]) {
    validate_with(uc, package, None, 0, 256, Validator::Historical);
}

pub fn validate_with(
    uc: &mut Cpu,
    package: &[u8],
    damage: Option<Damage>,
    resume: u32,
    written: usize,
    validator: Validator,
) {
    let (entry, crc, log) = match validator {
        Validator::Historical => (0x610, 0x374, 0x3bf4),
        Validator::Service => (0x5d0, 0x324, 0x3bec),
    };
    let mut data = package.to_vec();
    data[written..256].fill(0xff);
    match damage {
        Some(Damage::Erased) => data[..4096].fill(0xff),
        Some(Damage::Byte(i)) => data[i] ^= 1,
        None => {}
    }
    uc.write(FLASH + 0x5000, &data);
    uc.set(LR, FLASH + resume + 1);
    step(uc, entry, crc);
    let incomplete = matches!(damage, Some(Damage::Byte(12) | Damage::Erased)) || written < 28;
    for (i, size) in [28, u32_at(package, 16)].into_iter().enumerate() {
        let address = uc.reg(R0);
        assert_eq!(uc.reg(R1), size, "CRC extent");
        if i > 0 {
            assert_eq!(address, FLASH + 0x6000, "CRC program address");
        }
        uc.set(R0, crc32(&uc.read(address, size as usize)));
        if incomplete {
            break;
        }
        resume_to(uc, if i == 0 { crc } else { log });
    }
    resume_to(uc, resume);
    let accepted = damage.is_none() && written >= 28;
    assert_eq!(
        uc.reg(R0),
        u32::from(accepted),
        "validation with {written} bytes and damage {damage:?}"
    );
}

pub fn service_loader(archive: &Path, images: &[PathBuf]) {
    let output = Command::new("unzip")
        .arg("-p")
        .arg(archive)
        .arg("Sides loader Defy/Defy_bldr_upgrade_v0.1.1/keyscanner.bin")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let data = output.stdout;
    assert_eq!(data.len(), 140800, "service image size");
    assert_eq!(
        sha256(&data),
        "417373f0b95723725dea3fc69fe90fb138c9a0d71d3b3e42fb3187656f7f4feb",
        "unknown service scanner"
    );
    let mut uc = cpu();
    uc.write(FLASH, &data[0x184c8..0x184c8 + 0x49d0]);
    for path in images {
        let package = fs::read(path).unwrap();
        let length = u32_at(&package, 16) as usize;
        assert!(
            length > 0 && length + 4096 <= package.len(),
            "service validation extent"
        );
        for written in 0..=256 {
            validate_with(&mut uc, &package, None, 0, written, Validator::Service);
        }
        for damage in [
            Damage::Erased,
            Damage::Byte(12),
            Damage::Byte(4096),
            Damage::Byte(4356),
            Damage::Byte(4096 + length - 1),
        ] {
            validate_with(&mut uc, &package, Some(damage), 0, 256, Validator::Service);
        }
        println!(
            "{}: service loader checked 257 seal lengths and five damaged images",
            path.display()
        );
    }
}

pub fn interrupted_seal(loader: &[u8], package: &[u8]) {
    let mut uc = cpu();
    uc.write(FLASH, loader);
    for written in 0..=256 {
        validate_with(&mut uc, package, None, 0, written, Validator::Historical);
    }
    println!("Loader rejected all 28 incomplete seals and accepted 229 complete seals");
}

pub fn jump(uc: &mut Cpu, offset: u32, stop: u32) {
    uc.put(uc.reg(SP) + 4, offset);
    step(uc, 0x68a, stop);
    assert_eq!(uc.word(0xe000ed08), FLASH + offset + 0x100, "command VTOR");
}

fn loader_timer(uc: &mut Cpu, start: u32, micros: u32) {
    uc.put(TIMER, micros);
    step(uc, start, 0x2ce6);
    assert_eq!(
        (uc.word(SIO + 0x60), uc.word(SIO + 0x64)),
        (micros, 1000),
        "timer division"
    );
    uc.put(SIO + 0x70, micros / 1000);
    uc.put(SIO + 0x74, micros % 1000);
}

fn dispatch(uc: &mut Cpu, command: u8) -> u32 {
    step(uc, 0x8e4, 0x354);
    assert_eq!(uc.reg(R1), 1, "loader command size");
    uc.write(uc.reg(R0), &[command]);
    step(uc, 0x904, 0x4168);
    0x910 + 2 * u32::from(uc.read(FLASH + 0x910 + uc.reg(R0), 1)[0])
}

fn loader_command(uc: &mut Cpu, command: u8, resume: u32) {
    let target = dispatch(uc, command);
    uc.ctl_flush_tb().unwrap();
    step(uc, target, resume);
    uc.ctl_flush_tb().unwrap();
}

fn enable_commands(uc: &mut Cpu) {
    uc.put(RAM + 0x468, 0x40044000);
    uc.map(0x40044000, 4096, Prot::ALL);
    uc.put(0x40044078, 1);
}

pub fn loader_lighting(loader: &[u8]) {
    let mut uc = cpu();
    uc.write(FLASH, loader);
    uc.map(SIO, 4096, Prot::ALL);
    step(&mut uc, 0x3c2e, 0xd9c);
    assert_eq!(uc.reg(R0), 15, "loader LED enable pin");
    step(&mut uc, 0x3c36, 0x3c44);
    for offset in [36, 20] {
        assert_eq!(uc.word(SIO + offset), 1 << 15, "loader enable high");
    }
    let pwm = (1..=161).map(|i| [80, i, 0]);
    let scaling = (1..=161).map(|i| [81, i, 255]);
    let settings = [[0x52, 2, 0x80], [0x52, 1, 0xff], [0x52, 0, 0x29]];
    for (i, expected) in pwm.chain(scaling).chain(settings).enumerate() {
        step(&mut uc, if i == 0 { 0x3c44 } else { 0x3c1e }, 0x3e04);
        assert_eq!(uc.reg(R2), 3, "loader register length");
        assert_eq!(
            uc.read(uc.reg(R1), 3),
            expected,
            "loader lighting write {i}"
        );
    }
    step(&mut uc, 0x3c1e, 0x3c84);
    for command in *b"EW" {
        let mut uc = cpu();
        uc.write(FLASH, loader);
        enable_commands(&mut uc);
        let target = dispatch(&mut uc, command);
        step(&mut uc, target, 0x39a0);
        assert_eq!(uc.read(RAM + 0x932, 1), [1], "loader pulse enabled");
        for (rising, target) in [(0, 0x7e8), (1, 0x72c)] {
            uc.write(uc.word(FLASH + 0x8dc), &[rising]);
            step(&mut uc, 0x92a, target);
            assert_eq!(uc.reg(R0), 0x80000080, "loader pulse channels");
        }
    }
}

pub fn loader_decision(loader: &[u8], package: &[u8], micros: u32) {
    decide(loader, package, micros, None, false, None)
}

pub fn decide(
    loader: &[u8],
    package: &[u8],
    micros: u32,
    damage: Option<Damage>,
    begin: bool,
    finish_at: Option<u32>,
) {
    let mut uc = cpu();
    uc.write(FLASH, loader);
    uc.map(TIMER & !4095, 4096, Prot::ALL);
    uc.map(SIO, 4096, Prot::ALL);
    step(&mut uc, 0x970, 0x3cf0);
    step(&mut uc, 0x97a, 0x3c2e);
    loader_timer(&mut uc, 0x984, micros);
    if micros < 200_000 {
        step(&mut uc, 0x2ce6, 0x8e4);
        if !begin {
            return;
        }
        enable_commands(&mut uc);
        loader_command(&mut uc, b'B', 0x988);
        assert_eq!(uc.read(RAM + 0x933, 1), [1], "Begin latch");
        uc.put(TIMER, finish_at.filter(|&v| v != 0).unwrap_or(3_000_000));
        step(&mut uc, 0x988, 0x8e4);
        let Some(end) = finish_at else {
            return;
        };
        loader_command(&mut uc, b'F', 0x988);
        assert_eq!(uc.read(RAM + 0x932, 2), [0, 0], "Finish clears latch");
        loader_timer(&mut uc, 0x988, end);
        if end < 200_000 {
            step(&mut uc, 0x2ce6, 0x8e4);
            return;
        }
    }
    step(&mut uc, 0x2ce6, 0x3c88);
    step(&mut uc, 0x9c4, 0x610);
    validate_with(&mut uc, package, damage, 0x9c8, 256, Validator::Historical);
    if damage.is_none() {
        step(&mut uc, 0x9c8, 0x9cc);
        if finish_at.is_some() {
            uc.map(0xe000e000, 4096, Prot::ALL);
            uc.map(RESET + 0x2000, 4096, Prot::ALL);
            let entry = u32_at(package, 0x1104);
            step(&mut uc, 0x9cc, (entry & !1) - FLASH);
            assert_eq!(uc.reg(SP), u32_at(package, 0x1100), "Finish MSP");
            assert_eq!(uc.word(0xe000ed08), FLASH + 0x6100, "Finish VTOR");
        }
    } else {
        step(&mut uc, 0x9c8, 0x3c88);
        step(&mut uc, 0xa0a, 0x8e4);
        if finish_at.is_some() {
            loader_command(&mut uc, b'B', 0x9e8);
            assert_eq!(uc.read(RAM + 0x933, 1), [1], "recovery Begin");
            uc.write(FLASH + 0x5000, package);
            step(&mut uc, 0x9e8, 0x8e4);
            loader_command(&mut uc, b'F', 0x9e8);
            assert_eq!(uc.read(RAM + 0x932, 2), [0, 0], "recovery Finish");
            step(&mut uc, 0x9e8, 0x8e4);
        }
    }
}

fn loader_info(uc: &mut Cpu, count: usize) -> [u32; 11] {
    execute(uc, 0x6d8, 0x716, count);
    let ptr = uc.reg(R0);
    std::array::from_fn(|i| uc.word(ptr + 4 * i as u32))
}

pub fn version_reply(loader: &[u8], package: &[u8], expected: u32) -> Vec<u32> {
    let mut uc = cpu();
    uc.write(FLASH, loader);
    uc.write(FLASH + 0x5000, package);
    let mut info = loader_info(&mut uc, 200).to_vec();
    assert_eq!(info.remove(3), expected, "program version");
    info
}

pub fn handoff(loader: &[u8], package: &[u8]) -> u32 {
    let mut uc = cpu();
    uc.write(FLASH, loader);
    uc.write(FLASH + 0x5000, package);
    uc.map(0xe000e000, 4096, Prot::ALL);
    uc.map(RESET + 0x2000, 4096, Prot::ALL);
    uc.put(0xe000e010, 7);
    let info = loader_info(&mut uc, 100);
    assert_eq!(
        info,
        [
            0x4b534352, 1, 1, 0x01000000, 0x5000, 0x5000, 0x5100, 0x1fb000, 4096, 256, 1024
        ],
        "loader info"
    );
    let mut seal = package[..28].to_vec();
    seal[8..12].fill(0);
    assert_eq!(crc32(&seal), uc.word(FLASH + 0x5008), "seal CRC");
    assert_eq!(
        crc32(&package[4096..4096 + 216804]),
        0x16736873,
        "release CRC"
    );
    read_region(&mut uc, 0, &package[..28]);
    for (i, block) in package.chunks(256).enumerate() {
        read_region(&mut uc, i as u32 * 256, block);
    }
    let sector = 0x101ff000;
    uc.map(sector, 4096, Prot::READ);
    let data: Vec<_> = (0..1024u32).flat_map(u32::to_le_bytes).collect();
    uc.write(sector, &data);
    for (i, block) in data.chunks(256).enumerate() {
        read_region(&mut uc, sector - FLASH - 0x5000 + i as u32 * 256, block);
    }
    println!("Loader read all 16 simulated pairing pages");
    for damage in [Some(Damage::Byte(12)), Some(Damage::Byte(4096)), None] {
        validate_with(&mut uc, package, damage, 0, 256, Validator::Historical);
    }
    jump(&mut uc, info[6], 0x4ec);
    assert_eq!((uc.reg(R0), uc.reg(R1)), (0, 0), "padding vectors");
    let offset = uc.word(FLASH + 0x500c);
    jump(&mut uc, offset, 0x61f6);
    assert_eq!(uc.reg(SP), RAM + 0x42000, "command MSP");
    println!("Loader validation accepted stock and rejected seal and program damage");
    uc.put(0xe000e010, 7);
    for address in [RESET + 0x2000, 0xe000e180, 0xe000e280] {
        uc.put(address, 0);
    }
    execute(&mut uc, 0x9cc, 0x61f6, 100);
    assert_eq!(uc.reg(SP), RAM + 0x42000, "stock MSP");
    assert_eq!(uc.word(0xe000ed08), FLASH + 0x6100, "VTOR");
    assert_eq!(uc.word(0xe000e010), 6, "SysTick still enabled");
    assert_eq!(
        (uc.word(0xe000e180), uc.word(0xe000e280)),
        (u32::MAX, u32::MAX),
        "interrupt state"
    );
    assert_eq!(uc.reg(PRIMASK), 0, "loader PRIMASK");
    let mask = uc.word(RESET + 0x2000) & 0x1ffffff;
    assert_eq!(mask, MASK, "loader reset mask");
    println!(
        "Loader info {info:?}, reset mask {mask:#x}, PRIMASK {}",
        uc.reg(PRIMASK)
    );
    mask
}
