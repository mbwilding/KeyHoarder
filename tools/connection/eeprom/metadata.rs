use super::{
    CLOCK, EEPROM, IMAGE, STATE, commit, get,
    model::{Eeprom, Metadata},
    print, put, sample, services, word,
};

const MANAGER: usize = 0x20038000;
const SAVES: usize = STATE + 20;
const CONNECTION: usize = MANAGER + 338;

pub(super) extern "C" fn connection(manager: usize) {
    assert_eq!(manager, MANAGER);
    assert_eq!(get(SAVES), 0);
    put(SAVES, 1);
}

pub(super) extern "C" fn name(manager: usize) {
    assert_eq!(manager, MANAGER);
    assert!(get(SAVES) < 2);
    put(SAVES, get(SAVES) | 2);
}

fn cycle(model: &mut Eeprom, now: u32, flags: u8) {
    let run_connection: extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x42525usize) };
    let run_name: extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x426c1usize) };
    word(CLOCK, now);
    put(SAVES, 0);
    put(CONNECTION, flags & 1);
    put(MANAGER, (flags >> 1) & 1);
    run_connection(MANAGER, 2000);
    run_name(MANAGER, 2000);
    let due = model.metadata_cycle(
        now,
        Metadata {
            connection: flags & 1 != 0,
            name: flags & 2 != 0,
        },
    );
    assert_eq!(get(SAVES), due.connection as u8 | (due.name as u8) << 1);
    assert_eq!((get(CONNECTION), get(MANAGER)), (0, 0));
    super::check(model);
    sample(model, now, false, 0);
}

pub(super) fn exercise() {
    services::configure(0);
    put(STATE + 4, 0);
    for case in 0..128u8 {
        let base: u32 = if case & 64 == 0 { 0 } else { u32::MAX - 1500 };
        unsafe {
            core::ptr::write_bytes(MANAGER as *mut u8, 0, 352);
        }
        let mut model = super::initial();
        let mut image = *model.buffer();
        image[1896] = 42;
        put(IMAGE + 1896, 42);
        put(EEPROM + 9, 1);
        model.put(&image);
        commit(&mut model, base);
        for elapsed in [
            0, 500, 1000, 1001, 1500, 1501, 2000, 2001, 2500, 2501, 3000, 3001, 3002, 3501, 3502,
            4001, 4002,
        ] {
            let triggers = match elapsed {
                0 => case,
                500 => case >> 2,
                1000 => case >> 4,
                _ => 0,
            };
            cycle(&mut model, base.wrapping_add(elapsed), triggers);
        }
        assert!(!model.pending());
        assert!(model.pages() == &image);
    }
    print(b"eeprom matched 128 BLE timer schedules\n\0");
}
