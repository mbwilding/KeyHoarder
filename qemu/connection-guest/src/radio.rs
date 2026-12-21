use super::{ACTION, IO, connection::radio_power_dbm, fail, get, print, put, word};

pub(super) const TABLE: usize = IO + 128;
pub(super) const EEPROM: usize = 0x20009b08;
pub(super) const IMAGE: usize = 0x20032000;
const POWER: usize = 0x2000ff59;
const INITIALISED: usize = POWER - 1;
const OFFSET: usize = 1660;
const STORED: usize = IO + 52;
const RESPONSE: usize = IO + 53;
const CALLS: usize = IO + 54;
pub(super) const COMMIT: usize = IO + 55;
const ADDRESS: u32 = 0x12345678;
pub(super) const NUMBER: usize = IO + 56;
const HOP: usize = 0x2000ff54;

pub(super) extern "C" fn no() -> u32 {
    0
}
pub(super) extern "C" fn number() -> u32 {
    unsafe { core::ptr::read_volatile(NUMBER as *const u32) }
}
extern "C" fn allocate(count: u32) -> u32 {
    if count != 1 {
        fail(b"RF allocation\0")
    }
    OFFSET as u32
}
pub(super) extern "C" fn commit() {
    put(COMMIT, get(COMMIT) + 1)
}

fn record(step: u8) -> u32 {
    if get(CALLS) != step || get(INITIALISED) != 1 {
        fail(b"RF order\0")
    }
    put(CALLS, step + 1);
    get(RESPONSE) as u32
}

extern "C" fn init() -> u32 {
    put(ACTION, 1);
    put(CALLS, 0);
    record(0)
}
extern "C" fn suggest() -> u32 {
    record(1);
    ADDRESS
}
extern "C" fn address(value: u32) -> u32 {
    if value != ADDRESS {
        fail(b"RF address\0")
    }
    record(2)
}
extern "C" fn power(value: u32) -> u32 {
    if radio_power_dbm(get(STORED)).map(u32::from) != Some(value) {
        fail(b"RF power\0")
    }
    record(3)
}
fn enable_index() -> u8 {
    3 + u8::from(radio_power_dbm(get(STORED)).is_some())
}
extern "C" fn enable() -> u32 {
    record(enable_index())
}
extern "C" fn open(pipe: u32) -> u32 {
    if !matches!(pipe, 1 | 2) {
        fail(b"RF pipe\0")
    }
    record(enable_index() + pipe as u8)
}
pub fn check() {
    if get(CALLS) != enable_index() + 3 {
        fail(b"RF incomplete\0")
    }
}

pub fn install() {
    word(0x2720c, TABLE as u32);
    for (offset, entry) in [
        (0x10, init as *const ()),
        (0x1c, suggest as *const ()),
        (0x20, power as *const ()),
        (0x28, address as *const ()),
        (0x30, enable as *const ()),
        (0x38, open as *const ()),
    ] {
        word(TABLE + offset, entry as u32);
    }
    for (at, entry) in [
        (0x486a0, no as *const ()),
        (0x4317c, no as *const ()),
        (0x3d6d4, number as *const ()),
        (0x482b0, allocate as *const ()),
        (0x3f640, commit as *const ()),
    ] {
        super::redirect(at, entry);
    }
    word(EEPROM, IMAGE as u32);
    word(EEPROM + 4, 8192);
}

const ALLOCATED: usize = IO + 60;
const LINKS: usize = IO + 61;
struct Host;

impl dygma_rf_gateway::Host for Host {
    fn millis() -> u32 {
        42
    }
    fn allocate() -> Option<u8> {
        let count = get(ALLOCATED);
        if count >= 3 {
            return None;
        }
        put(ALLOCATED, count + 1);
        Some(3 + count)
    }
    fn channels_ready() -> bool {
        get(ALLOCATED) == 3
    }
    fn connection(side: dygma_protocol::Side, online: bool) {
        let bit = if side == dygma_protocol::Side::Left {
            1
        } else {
            2
        };
        put(
            LINKS,
            if online {
                get(LINKS) | bit
            } else {
                get(LINKS) & !bit
            },
        );
    }
}

extern "C" fn connected(callback: extern "C" fn(u32)) {
    for id in 1..=7 {
        callback(id);
    }
}

extern "C" fn disconnected(callback: extern "C" fn(u32)) {
    callback(2);
    callback(1);
    if get(LINKS) != 0 {
        fail(b"disconnect callback\0")
    }
}

extern "C" fn initialise() -> u32 {
    super::callbacks::reserve();
    init()
}

pub fn exercise(device: &mut dygma_rf_gateway::Api) {
    use dygma_rf_gateway::StartError;
    let api = &mut device.gateway;
    let original = (
        api.connected,
        api.disconnected,
        api.init_host,
        api.suggest_address,
        api.set_address,
        api.set_power,
        api.enable,
        api.open,
    );
    api.connected = connected;
    api.disconnected = disconnected;
    api.init_host = initialise;
    api.suggest_address = suggest;
    api.set_address = address;
    api.set_power = power;
    api.enable = enable;
    api.open = open;
    let setup: extern "C" fn() -> u32 = unsafe { core::mem::transmute(0x431a9usize) };
    let start: extern "C" fn() = unsafe { core::mem::transmute(0x4323dusize) };
    for stored in 0..=255u8 {
        put(STORED, stored);
        put(IMAGE + OFFSET, stored);
        put(COMMIT, 0);
        put(EEPROM + 9, 0);
        let expected = if stored == 255 { 0 } else { stored };
        if setup() != 0
            || get(POWER) != expected
            || get(IMAGE + OFFSET) != expected
            || get(COMMIT) != u8::from(stored == 255)
            || get(EEPROM + 9) != get(COMMIT)
        {
            fail(b"RF setup\0")
        }
        for response in 0..=3 {
            put(RESPONSE, response);
            put(INITIALISED, 0);
            put(CALLS, 0);
            start();
            check();
            put(ALLOCATED, 0);
            put(LINKS, 3);
            let result = unsafe { device.start::<Host>(radio_power_dbm(stored)) };
            if get(LINKS) != 3 || get(ALLOCATED) != 3 {
                fail(b"RF host callbacks\0")
            }
            if response == 0 {
                if result.ok().and_then(|radio| radio.address())
                    != dygma_protocol::rf::Address::new(ADDRESS)
                {
                    fail(b"gateway startup\0")
                }
                check();
            } else if result.err() != Some(StartError::Host) || get(CALLS) != 1 {
                fail(b"accepted failed host\0")
            }
        }
    }
    put(RESPONSE, 0);
    let api = &mut device.gateway;
    api.init_host = init;
    put(ALLOCATED, 0);
    if unsafe { device.start::<Host>(None) }.err() != Some(StartError::Channels) || get(CALLS) != 1
    {
        fail(b"accepted missing PPI\0")
    }
    let api = &mut device.gateway;
    (
        api.connected,
        api.disconnected,
        api.init_host,
        api.suggest_address,
        api.set_address,
        api.set_power,
        api.enable,
        api.open,
    ) = original;
    setters();
    print(b"radio passed 256 stored power bytes and 1024 gateway sequences\n\0");
}

fn setters() {
    let focus: extern "C" fn(usize, *const u8) -> u32 =
        unsafe { core::mem::transmute(0x432b1usize) };
    put(INITIALISED, 0);
    let mut expected = 0;
    for value in 0..=u16::MAX {
        word(NUMBER, u32::from(value));
        put(COMMIT, 0);
        let valid = value as u8 <= 2;
        if valid {
            expected = value as u8;
        }
        focus(0, b"wireless.rf.power\0".as_ptr());
        if get(POWER) != expected
            || get(IMAGE + OFFSET) != expected
            || get(COMMIT) != u8::from(valid)
        {
            fail(b"power setter\0")
        }
        put(COMMIT, 0);
        focus(0, b"wireless.rf.channelHop\0".as_ptr());
        if unsafe { core::ptr::read_volatile(HOP as *const u16) } != value || get(COMMIT) != 0 {
            fail(b"hop setter\0")
        }
    }
    put(STORED, expected);
    print(b"radio passed 65536 numeric inputs per stock Focus setter\n\0");
}
