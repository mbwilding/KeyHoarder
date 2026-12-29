use super::{IO, Packet, fail, get, print, put, redirect, word};
use dygma_protocol::{BATTERY_UNAVAILABLE, Side};
use dygma_split_link::battery::{Battery, policy, reading};

const NOW: usize = 0x20011eb0;
const STATUS: usize = 0x20009b90;
const LEVEL: usize = STATUS + 2;
const CONTROL: [usize; 2] = [STATUS + 4, STATUS + 24];
const REFRESH: usize = IO + 4096;
const RESPONSE: usize = REFRESH + 1;
const COUNT: usize = REFRESH + 2;
const MINIMUM: usize = REFRESH + 3;
extern "C" fn signal(_: usize, packet: Packet) -> u32 {
    if packet.0[0] != 41 || packet.0[1..] != [0; 7] {
        fail(b"battery request frame\0")
    }
    put(REFRESH, get(REFRESH) + 1);
    1
}
extern "C" fn yes() -> u32 {
    1
}
extern "C" fn value(v: u32) {
    put(RESPONSE, v as u8);
    put(COUNT, get(COUNT) + 1);
}
extern "C" fn minimum(v: u32) {
    put(MINIMUM, v as u8);
}
fn read_status(i: usize, battery: &mut Battery, now: u32) {
    let focus: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x41d25usize) };
    let command = if i == 0 {
        c"wireless.battery.left.status"
    } else {
        c"wireless.battery.right.status"
    };
    word(NOW, now);
    put(COUNT, 0);
    focus(0, command.as_ptr().cast());
    if get(COUNT) != 1
        || get(RESPONSE) != battery.request_status(now).unwrap_or(BATTERY_UNAVAILABLE)
    {
        fail(b"battery focus\0")
    }
}
fn event(model: &mut [Battery; 2], i: usize, device: u8, cmd: u8, sample: u8, now: u32) {
    let addr = match cmd {
        3 => 0x41be9usize,
        40 => 0x41c5d,
        41 => 0x41fb5,
        _ => unreachable!(),
    };
    let callback: extern "C" fn(usize, *const u8) = unsafe { core::mem::transmute(addr) };
    let mut bytes = [0u8; 32];
    bytes[0] = cmd;
    bytes[1] = device;
    bytes[2] = match cmd {
        40 => 3,
        41 => 1,
        _ => 0,
    };
    bytes[4] = sample;
    word(NOW, now);
    callback(0, bytes.as_ptr());
    match cmd {
        3 => model[i].disconnected(now),
        40 => model[i].level_sample(sample, 0),
        _ => model[i].status_sample(policy([Side::Left, Side::Right][i]), reading(sample)),
    }
    if cmd != 41 && get(MINIMUM) != model[0].level.min(model[1].level) {
        fail(b"battery minimum\0")
    }
    if cmd == 41 && sample == BATTERY_UNAVAILABLE {
        if model[i].readings().1.is_some() {
            fail(b"battery unavailable\0")
        }
    } else {
        check(model);
    }
}
fn check(model: &[Battery; 2]) {
    for (i, b) in model.iter().enumerate() {
        if b.level != get(LEVEL + i) || b.status.unwrap_or(BATTERY_UNAVAILABLE) != get(STATUS + i) {
            fail(b"battery sample\0")
        }
    }
}
fn tick(model: &mut [Battery; 2], now: u32) {
    let run: extern "C" fn(usize) -> u32 = unsafe { core::mem::transmute(0x41ea9usize) };
    word(NOW, now);
    put(REFRESH, 0);
    run(0);
    let request = model[0].tick(policy(Side::Left), now) | model[1].tick(policy(Side::Right), now);
    if get(REFRESH) != u8::from(request) {
        fail(b"battery refresh\0")
    }
    check(model);
}
pub fn exercise() {
    for (addr, target) in [
        (0x41bbc, yes as *const ()),
        (0x41b80, value as *const ()),
        (0x32364, minimum as *const ()),
        (0x4b9ac, signal as *const ()),
    ] {
        redirect(addr, target);
    }
    unsafe { core::arch::asm!("dsb", "isb") };
    let mut cases = 0;
    for device in [1, 2, 3, 4, 9, 10] {
        let i = usize::from(device % 2 == 0);
        for sample in 0..=255 {
            for now in [100u32, u32::MAX - 1499, u32::MAX - 3000] {
                for interrupt in [0, 3, 40, 41] {
                    for late in [0, 1] {
                        let mut model = [Battery::default(), Battery::default()];
                        for (j, &at) in CONTROL.iter().enumerate() {
                            put(STATUS + j, 4);
                            put(LEVEL + j, 100);
                            for k in 0..20 {
                                put(at + k, 0);
                            }
                            put(at, 4);
                        }
                        for n in 1..=5 {
                            event(&mut model, i, device, 41, sample, now);
                            if sample == BATTERY_UNAVAILABLE {
                                let expected = if n < 5 - i { 4 } else { sample };
                                if get(STATUS + i) != expected {
                                    fail(b"stock unavailable filter\0")
                                }
                            }
                        }
                        event(&mut model, i, device, 40, sample, now);
                        read_status(i, &mut model[i], now);
                        tick(&mut model, now.wrapping_add(1499 + late));
                        if interrupt != 0 {
                            event(
                                &mut model,
                                i,
                                device,
                                interrupt,
                                19,
                                now.wrapping_add(1499 + late),
                            );
                        }
                        tick(&mut model, now.wrapping_add(1500 + late));
                        let now = now.wrapping_add(1501 + late);
                        event(&mut model, i, device, 3, 0, now);
                        tick(&mut model, now.wrapping_add(2999 + late));
                        if interrupt != 0 {
                            event(
                                &mut model,
                                i,
                                device,
                                interrupt,
                                11,
                                now.wrapping_add(2999 + late),
                            );
                        }
                        tick(&mut model, now.wrapping_add(3000 + late));
                        tick(&mut model, now.wrapping_add(6000));
                        cases += 1;
                    }
                }
            }
        }
    }
    if cases != 36864 {
        fail(b"battery count\0")
    }
    print(b"battery passed 36864 status, grace and Focus sequences\n\0");
    saving()
}

const SAVING: usize = 0x2000fde6;
const HEADER: usize = REFRESH + 4;
extern "C" fn capture(_: usize, packet: Packet) -> u32 {
    word(HEADER, packet.0[0]);
    put(RESPONSE, packet.0[1] as u8);
    put(COUNT, get(COUNT) + 1);
    1
}
fn check_frame(device: u8, more: u8, mode: u8) {
    if get(COUNT) != 1
        || get(RESPONSE) != mode
        || get(HEADER) != 42
        || get(HEADER + 1) != device
        || get(HEADER + 2) != 1 | more
    {
        fail(b"battery saving frame\0")
    }
}
fn saving() {
    use super::radio::{COMMIT, EEPROM, IMAGE, NUMBER, no};
    const OFFSET: usize = 1659;
    let callback: extern "C" fn(usize, *const u8) = unsafe { core::mem::transmute(0x41aadusize) };
    let focus: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x41d25usize) };
    redirect(0x4b9ac, capture as *const ());
    redirect(0x41bbc, no as *const ());
    redirect(0x3f640, super::radio::commit as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    word(EEPROM, IMAGE as u32);
    word(EEPROM + 4, 8192);
    word(SAVING + 2, OFFSET as u32);
    for input in 0..=u16::MAX {
        let mode = input as u8;
        word(NUMBER, input.into());
        let old = if input & 256 == 0 { mode } else { !mode };
        put(IMAGE + OFFSET, old);
        put(EEPROM + 9, 0);
        put(COMMIT, 0);
        put(COUNT, 0);
        focus(0, c"wireless.battery.savingMode".as_ptr().cast());
        check_frame(0, 0, mode);
        if get(COMMIT) != 1
            || get(SAVING) != mode
            || get(IMAGE + OFFSET) != mode
            || get(EEPROM + 9) != u8::from(mode != old)
        {
            fail(b"battery saving write\0")
        }
        if input > 255 {
            continue;
        }
        for device in [1, 2, 3, 4, 9, 10] {
            for more in [0, 128] {
                let mut packet = [0u8; 32];
                packet[..3].copy_from_slice(&[2, device, more]);
                put(COUNT, 0);
                callback(0, packet.as_ptr());
                check_frame(device, more, mode);
            }
        }
    }
    print(b"battery matched 65536 saving edits and 3072 connections\n\0")
}
