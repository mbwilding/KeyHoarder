use super::{
    IO, fail, get, print, put,
    radio::{COMMIT, EEPROM, IMAGE, commit, no},
    redirect,
};
use core::ptr::{read_volatile, write_volatile};

#[path = "../../../crates/focus-protocol/src/image/ble.rs"]
#[rustfmt::skip]
mod ble;

const SIZE: usize = 8192;
const START: usize = 1661;
const KEYSCAN: usize = 1895;
pub(super) const MANAGER: usize = 0x2000fdf0;
pub(super) const RECORDS: usize = MANAGER + 0x5a;
const MASK: usize = IO + 64;
const COUNT: usize = IO + 65;
const IDS: usize = IO + 66;

const fn offset(slice: usize) -> usize {
    assert!(slice == 7);
    START
}

fn word(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

extern "C" fn allocate(bytes: u32) -> u32 {
    if bytes != 234 {
        fail(b"BLE slice size\0")
    }
    START as u32
}
extern "C" fn led(_: usize, index: u32, on: u32) {
    if index >= 5 || on > 1 {
        fail(b"LED index\0")
    }
    put(MASK, get(MASK) | ((on as u8) << index));
}
extern "C" fn count() -> u32 {
    get(COUNT) as u32
}
extern "C" fn list(ids: *mut u16, len: *mut u32) -> u32 {
    if unsafe { read_volatile(len) } != count() {
        fail(b"peer count\0")
    }
    for i in 0..count() as usize {
        unsafe { write_volatile(ids.add(i), read_volatile((IDS + 2 * i) as *const u16)) }
    }
    0
}

fn install() {
    for (at, target) in [
        (0x482b0, allocate as *const ()),
        (0x3f640, commit as *const ()),
        (0x4230c, no as *const ()),
        (0x427b4, led as *const ()),
        (0x402fc, no as *const ()),
        (0x40314, no as *const ()),
        (0x3d16c, no as *const ()),
        (0x3db5e, no as *const ()),
        (0x31f74, no as *const ()),
        (0x31ef4, no as *const ()),
        (0x375cc, count as *const ()),
        (0x37604, list as *const ()),
    ] {
        redirect(at, target);
    }
    super::word(EEPROM, IMAGE as u32);
    super::word(EEPROM + 4, SIZE as u32);
    unsafe { core::arch::asm!("dsb", "isb") };
}

fn check(image: &[u8; SIZE], commits: usize) {
    if get(COMMIT) as usize != commits {
        fail(b"BLE commit count\0")
    }
    for i in START..KEYSCAN {
        if get(IMAGE + i) != image[i] || get(RECORDS + i - START) != image[i] {
            fail(b"BLE metadata\0")
        }
    }
    if get(IMAGE + START - 1) != 0xab || get(IMAGE + KEYSCAN) != 0xcd {
        fail(b"BLE bounds\0")
    }
}

fn load(image: &mut [u8; SIZE]) {
    put(MASK, 0);
    put(COMMIT, 0);
    for i in START..KEYSCAN {
        put(IMAGE + i, image[i])
    }
    let setup: extern "C" fn(usize) -> u32 = unsafe { core::mem::transmute(0x427e1usize) };
    if setup(MANAGER) != 0 {
        fail(b"BLE startup\0")
    }
    let state = ble::replay(image).unwrap();
    let mask = state
        .referenced
        .into_iter()
        .enumerate()
        .fold(0, |mask, (i, active)| mask | ((active as u8) << i));
    if get(MASK) != mask {
        fail(b"BLE LED mask\0")
    }
    check(image, usize::from(state.initialised));
}

fn compare(image: &mut [u8; SIZE], peers: &[u16]) {
    put(COMMIT, 0);
    put(COUNT, peers.len() as u8);
    for (i, &id) in peers.iter().enumerate() {
        unsafe { write_volatile((IDS + 2 * i) as *mut u16, id) }
    }
    let init: extern "C" fn(usize) = unsafe { core::mem::transmute(0x421d5usize) };
    init(MANAGER);
    let mut queued = *image;
    let mut pending = ble::Pending::default();
    pending
        .queue(
            image,
            ble::Edit::Peers {
                expected: peers.len(),
                ids: Some(peers),
            },
        )
        .unwrap();
    pending.apply(&mut queued);
    let result = ble::reconcile(image, peers);
    if queued != *image {
        fail(b"pending peer resets\0");
    }
    check(image, result.commit_requests);
}

fn saved_records(image: &mut [u8; SIZE]) {
    const ADDRESS: usize = 0x2000a935;
    const NAME: usize = 0x2000a93b;
    const ID: usize = 0x2000adec;
    let save_connection: extern "C" fn(usize) = unsafe { core::mem::transmute(0x423b1usize) };
    let save_name: extern "C" fn(usize) = unsafe { core::mem::transmute(0x425c1usize) };
    for channel in 0..5 {
        let start = START + channel * 40;
        for difference in 0..=40 {
            image[1893] = channel as u8;
            let mut record = core::array::from_fn::<_, 40, _>(|i| (i + channel) as u8);
            record[10] = 0;
            image[start..start + 40].copy_from_slice(&record);
            load(image);
            if difference < 40 {
                record[difference] ^= 0x80;
            }
            for (i, byte) in record.iter().copied().enumerate() {
                put(
                    match i {
                        0..=1 => ID + i,
                        2..=7 => ADDRESS + i - 2,
                        _ => NAME + i - 8,
                    },
                    byte,
                );
            }
            let mut pending = ble::Pending::default();
            for pass in 0..2 {
                for (save, edit, changed) in [
                    (
                        save_connection,
                        ble::Edit::Connection {
                            id: u16::from_le_bytes([record[0], record[1]]),
                            address: record[2..8].try_into().unwrap(),
                        },
                        difference < 8,
                    ),
                    (
                        save_name,
                        ble::Edit::Name(record[8..].try_into().unwrap()),
                        (8..40).contains(&difference),
                    ),
                ] {
                    put(COMMIT, 0);
                    put(EEPROM + 9, 0);
                    save(MANAGER);
                    let expected = pass == 0 && changed;
                    assert_eq!(pending.queue(image, edit).unwrap(), expected);
                    pending.apply(image);
                    check(image, expected as usize);
                    assert_eq!(get(EEPROM + 9), expected as u8);
                }
            }
        }
    }
    print(b"peers matched 820 connection and name saves\n\0");
}

#[path = "peers/names.rs"]
mod names;

pub fn exercise() {
    install();
    put(IMAGE + START - 1, 0xab);
    put(IMAGE + KEYSCAN, 0xcd);
    let mut image = [0xff; SIZE];
    load(&mut image);
    load(&mut image);
    let set_force: extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x43091usize) };
    for force in [true, true, false, false] {
        put(COMMIT, 0);
        put(EEPROM + 9, 0);
        let changed = image[1894] != u8::from(force);
        set_force(MANAGER, force as u32);
        let mut pending = ble::Pending::default();
        pending
            .queue(&image, ble::Edit::Channel(image[1893]))
            .unwrap();
        pending.queue(&image, ble::Edit::Force(force)).unwrap();
        pending.apply(&mut image);
        check(&image, 1);
        if get(EEPROM + 9) != u8::from(changed) {
            fail(b"BLE force dirty\0")
        }
    }
    names::exercise(&mut image);
    saved_records(&mut image);
    let mut cases = 0;
    for occupied in 0..32u8 {
        for retained in 0..32u8 {
            if retained & !occupied != 0 {
                continue;
            }
            let keep = retained.count_ones() as usize;
            for added in 0..=5 - keep {
                let mut ids = [0u16; 5];
                let mut used = 0;
                for i in 0..5 {
                    let slot = START + i * 40;
                    let id = (i + 1) as u16;
                    image[slot..slot + 40].fill(10 + i as u8);
                    let present = occupied & (1 << i) != 0;
                    image[slot..slot + 2]
                        .copy_from_slice(&if present { id } else { u16::MAX }.to_le_bytes());
                    if retained & (1 << i) != 0 {
                        ids[used] = id;
                        used += 1;
                    }
                }
                for i in 0..added {
                    ids[used + i] = 0x100 + i as u16;
                }
                image[1893] = occupied % 5;
                image[1894] = retained & 1;
                load(&mut image);
                for _ in 0..3 {
                    compare(&mut image, &ids[..used + added]);
                }
                cases += 1;
            }
        }
    }
    if cases != 1053 {
        fail(b"BLE coverage\0")
    }
    print(b"peers passed 1055 startup checks and 3159 reconciliation passes\n\0");
}

pub(super) fn delayed(
    current: u8,
    next: u8,
    flags: u8,
    peer: u8,
    address: u8,
    label: u8,
) -> ([u8; 200], u8) {
    let mut image = [0xff; SIZE];
    ble::replay(&mut image).unwrap();
    image[1893] = current;
    for (i, slot) in image[START..START + 200]
        .as_chunks_mut::<40>()
        .0
        .iter_mut()
        .enumerate()
    {
        slot[..2].copy_from_slice(&(i as u16).to_le_bytes());
        slot[2..].fill(i as u8 + 1);
    }
    let mut pending = ble::Pending::default();
    pending.queue(&image, ble::Edit::Channel(next)).unwrap();
    pending.apply(&mut image);
    let mut commits = 0;
    if flags & 1 != 0 {
        commits += pending
            .queue(
                &image,
                ble::Edit::Connection {
                    id: peer.into(),
                    address: [address + 1; 6],
                },
            )
            .unwrap() as u8;
    }
    if flags & 2 != 0 {
        commits += pending
            .queue(&image, ble::Edit::Name(&[label + 1; 32]))
            .unwrap() as u8;
    }
    pending.apply(&mut image);
    (image[START..START + 200].try_into().unwrap(), commits)
}

pub fn seed(force: bool) {
    put(COUNT, 5);
    for i in 0..5 {
        let id = (i + 1) as u16;
        unsafe { write_volatile((IDS + 2 * i) as *mut u16, id) };
        for (j, byte) in id.to_le_bytes().into_iter().enumerate() {
            put(IMAGE + START + 40 * i + j, byte);
            put(RECORDS + 40 * i + j, byte);
        }
    }
    put(super::FORCE, force as u8);
    put(IMAGE + 1894, force as u8);
}

pub fn pairing_key() {
    use super::{ACTION, connection::Signals};
    redirect(0x31f10, no as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    let handler: extern "C" fn(usize, *mut u16, u32, u32) -> u32 =
        unsafe { core::mem::transmute(0x42c75usize) };
    let mut requests = 0;
    for mask in 0..8 {
        let s = Signals {
            wireless_board: mask & 4 != 0,
            connectors: [mask & 1 != 0, mask & 2 != 0],
            ..Signals::default()
        };
        put(IO + 2, s.connectors[0] as u8);
        put(IO + 3, s.connectors[1] as u8);
        put(IO + 4, 0);
        put(IO + 8, 0);
        put(IO + 10, s.wireless_board as u8);
        for code in [0xd35c, 0xd35d, 0xd35e] {
            for state in 0..=u8::MAX {
                seed(false);
                put(MANAGER + 1, 0);
                put(MANAGER + 0x14a, 0);
                put(ACTION, 0);
                put(COMMIT, 0);
                let mut key = code;
                handler(MANAGER, &mut key, 0x34, u32::from(state));
                let expected = s.requests_ble_restart(code, state) as u8;
                if get(ACTION) != 3 * expected
                    || get(COMMIT) != expected
                    || get(MANAGER + 1) != expected
                    || get(super::FORCE) != expected
                    || get(IMAGE + 1894) != expected
                {
                    fail(b"pairing key\0")
                }
                requests += u32::from(expected);
            }
        }
    }
    if requests != 192 {
        fail(b"pairing request count\0")
    }
    print(b"peers passed 6144 pairing key cases and 192 simulated reset requests\n\0");
}
