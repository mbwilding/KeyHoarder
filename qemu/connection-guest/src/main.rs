#![no_std]
#![no_main]

mod battery;
mod brightness;
mod broadcast;
mod callbacks;
mod channels;
mod gateway;
mod hands;
mod hardware;
mod interrupts;
mod link;
mod peers;
mod pipe;
mod poll;
mod radio;
mod tables;
mod timings;
use connection::{Action, Ble, Phase, Selector, Signals};
use core::arch::asm;
use core::ptr::{read_volatile, write_volatile};
use dygma_connection as connection;

const PHASE: usize = 0x20009bf8;
const HOST: usize = 0x200163de;
const HOST_REQUEST: usize = 0x200163df;
const MODE_REQUEST: usize = 0x200163f8;
const FORCE: usize = 0x2000fdf0 + 0x143;
const GUARD: usize = 0x20011ed8;
const LAST: usize = 0x200163f4;
const DENIED: usize = 0x200163f0;
const FORCE_CACHE: usize = 0x200163f1;
const NOTIFIED: usize = 0x200163f2;

fn put(address: usize, value: u8) {
    unsafe { write_volatile(address as *mut u8, value) }
}
fn get(address: usize) -> u8 {
    unsafe { read_volatile(address as *const u8) }
}
fn word(address: usize, value: u32) {
    unsafe { write_volatile(address as *mut u32, value) }
}

const IO: usize = 0x20030000;
const NOW: usize = IO + 32;
const ACTION: usize = IO + 36;
const MODE: usize = IO + 37;
const REPORT: usize = IO + 38;
const PAYLOAD: usize = IO + 40;

extern "C" fn millis() -> u32 {
    unsafe { read_volatile(NOW as *const u32) }
}
extern "C" fn acquire() -> u32 {
    1
}
extern "C" fn release() {
    put(GUARD, 1)
}
extern "C" fn ignore() {}
extern "C" fn ble() {
    put(ACTION, 2)
}
extern "C" fn reset() {
    put(ACTION, 3)
}
extern "C" fn mode() {
    put(MODE, get(MODE) + 1)
}
#[repr(C)]
struct Packet([u32; 8]);

extern "C" fn report(_: usize, packet: Packet) -> u32 {
    if packet.0[0].to_le_bytes() != [52, 0, 4, 0] || packet.0[2..] != [0; 6] {
        fail(b"packet framing\0");
    }
    word(PAYLOAD, packet.0[1]);
    put(REPORT, get(REPORT) + 1);
    1
}

fn getters() {
    // Each Thumb getter returns one byte from the simulated inputs.
    for (i, address) in [
        0x41f44, 0x41f50, 0x4408c, 0x4407c, 0x32358, 0x434d4, 0x4b97c, 0x3234c, 0x31f04, 0x42758,
        0x3f008,
    ]
    .into_iter()
    .enumerate()
    {
        word(address + 4, 0xbf004770);
        word(address + 8, (IO + i) as u32);
        word(address, 0x78004801);
    }
}

fn install() {
    radio::install();
    for (address, target) in [
        (0x2e718, millis as *const ()),
        (0x4c982, acquire as *const ()),
        (0x4c99a, release as *const ()),
        (0x31f74, ble as *const ()),
        (0x4bfa4, ignore as *const ()),
        (0x490e8, mode as *const ()),
        (0x4b9ac, report as *const ()),
        (0x4bfb4, ignore as *const ()),
        (0x3ed38, reset as *const ()),
        (0x3d464, ignore as *const ()),
    ] {
        redirect(address, target);
    }
    unsafe { asm!("dsb", "isb") };
}

fn call(model: &mut Selector, now: u32, s: Signals) {
    for (i, v) in [
        s.battery_status[0],
        s.battery_status[1],
        s.connectors[0] as u8,
        s.connectors[1] as u8,
        (s.ble != Ble::Off) as u8,
        s.rf_started as u8,
        s.usb_ready as u8,
        (s.ble == Ble::Connected) as u8,
        (s.ble == Ble::Advertising) as u8,
        s.pairing_pressed as u8,
        s.wireless_board as u8,
    ]
    .into_iter()
    .enumerate()
    {
        put(IO + i, v);
    }
    if s.request_host {
        put(HOST_REQUEST, 1)
    }
    if s.request_mode {
        put(MODE_REQUEST, 1)
    }
    word(NOW, now);
    word(ACTION, 0);
    put(radio::COMMIT, 0);
    let stock: extern "C" fn() = unsafe { core::mem::transmute(0x4baa1usize) };
    stock();
    let effects = model.step(now, s);
    if get(ACTION) == 1 {
        radio::check();
    }
    if get(FORCE_CACHE) != model.force as u8
        || get(DENIED) != model.denied as u8
        || get(HOST) != model.host as u8
        || get(NOTIFIED) != model.notified as u8
        || get(HOST_REQUEST) != model.host_requested as u8
        || get(MODE_REQUEST) != model.mode_requested as u8
    {
        fail(b"flags\0")
    }
    if unsafe { read_volatile(LAST as *const u32) } != model.last_check {
        fail(b"timer\0")
    }
    let phase = match model.phase() {
        Phase::Idle => 0,
        Phase::SetTimer => 1,
        Phase::CheckForce => 2,
        Phase::InitialiseBle => 3,
        Phase::CheckUsb => 4,
        Phase::Board => 5,
        Phase::Timeout => 6,
        Phase::Connectors => 7,
        Phase::Reset => 8,
        Phase::Notify => 9,
        Phase::Pairing => 10,
    };
    if unsafe { read_volatile(PHASE as *const u32) } != phase {
        fail(b"phase\0")
    }
    let action = match effects.action {
        None => 0,
        Some(Action::StartRf) => 1,
        Some(Action::StartBleAndClearForce) => 2,
        Some(Action::Reset) => 3,
    };
    if get(ACTION) != action {
        fail(b"action\0")
    }
    if get(radio::COMMIT) != (action == 2) as u8 || get(FORCE) != get(radio::IMAGE + 1894) {
        fail(b"force\0")
    }
    if get(REPORT) != effects.notify_host.is_some() as u8 {
        fail(b"report\0")
    }
    if let Some(host) = effects.notify_host {
        let sent = unsafe { read_volatile(PAYLOAD as *const u32) };
        if sent.to_le_bytes() != s.host_status(host) {
            fail(b"payload\0")
        }
    }
    if get(MODE) != effects.refresh_mode {
        fail(b"mode\0")
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn start() -> ! {
    if cfg!(feature = "irq-replay") {
        word(0xe000ed08, 0x27000);
        unsafe { asm!("dsb", "isb") };
        if unsafe { dygma_rf_gateway::Api::bind() }.is_err() {
            fail(b"direct RF vectors\0");
        }
        interrupts::exercise();
        exit(0);
    }
    for (base, first, second) in [
        (0x2e000, 0x1000, 0x27000),
        (0, 0x77000, 0x27000),
        (0, 0x1000, 0x2e000),
    ] {
        word(0xe000ed08, base);
        word(0x20000000, first);
        word(0x20000004, second);
        unsafe { asm!("dsb", "isb") };
        if !matches!(
            unsafe { dygma_rf_gateway::Api::bind() },
            Err(dygma_rf_gateway::Error::Forwarding)
        ) {
            fail(b"unexpected RF vector route\0")
        }
    }
    word(0x20000004, 0x27000);
    let mut api = unsafe { dygma_rf_gateway::Api::bind() }.unwrap_or_else(|_| fail(b"RF tables\0"));
    callbacks::exercise(&api);
    getters();
    broadcast::exercise();
    link::exercise();
    peers::install();
    install();
    radio::exercise(&mut api);
    peers::pairing_key();
    let mut stalled = 0;
    let mut packets = 0;
    let mut turns = 0;
    for case in 0..4096u32 {
        let bit = |n: u32| case & (1u32 << n) != 0;
        for addr in [GUARD, HOST, HOST_REQUEST, MODE_REQUEST, DENIED, NOTIFIED] {
            put(addr, 0)
        }
        word(LAST, 0);
        word(PHASE, 1);
        peers::seed(bit(0));
        let mut model = Selector::new(bit(0));
        let mut s = Signals {
            connectors: [bit(1), bit(2)],
            battery_status: [(case >> 3 & 3) as u8, (case >> 5 & 3) as u8],
            usb_ready: bit(7),
            wireless_board: bit(8),
            ..Signals::default()
        };
        let mut stored_force = bit(0);
        let mut held = false;
        for time in [
            0, 0, 1, 249, 250, 250, 250, 250, 499, 500, 501, 502, 503, 504, 505, 750, 751, 752,
            753, 754, 755, 1001, 1002, 1003, 1004, 1005,
        ]
        .into_iter()
        .chain([u32::MAX, 0, 249, 250])
        {
            if time == 499 {
                s.request_host = bit(9);
                s.request_mode = bit(10);
            }
            if time == 501 {
                s.request_host = false;
                s.request_mode = false;
            }
            if time == 750 {
                s.connectors = [true, false];
                s.battery_status = [0, 4];
                s.usb_ready = false;
            }
            if time == 1001 {
                s.usb_ready = true;
                s.pairing_pressed = bit(11);
                s.request_host = true;
            }
            if time == 1003 {
                s.request_host = false;
                if model.phase() == Phase::Connectors && model.denied {
                    if !model.host_requested || model.host {
                        fail(b"denial\0")
                    }
                    stalled += 1;
                    held = true;
                }
                s.connectors = [false, false];
            }
            call(&mut model, time, s);
            if held && time == 1003 && model.phase() != Phase::Pairing {
                fail(b"connector exit\0")
            }
            if held && time == 1005 {
                let expected = if s.pairing_pressed {
                    Phase::Idle
                } else {
                    Phase::Notify
                };
                if model.phase() != expected {
                    fail(b"connector recovery\0")
                }
            }
            packets += u32::from(get(REPORT));
            turns += 1;
            if get(FORCE) != u8::from(stored_force && get(ACTION) != 2) {
                fail(b"stored force\0")
            }
            if get(ACTION) == 1 {
                s.rf_started = true;
            }
            if get(ACTION) == 2 {
                stored_force = false;
                s.ble = if bit(10) {
                    Ble::Initialised
                } else if bit(9) {
                    Ble::Connected
                } else {
                    Ble::Advertising
                };
            }
        }
    }
    if stalled != 448 || packets != 10432 || turns != 122880 {
        fail(b"missing coverage\0")
    }
    print(b"selector packets and delayed requests\0");
    number(packets);
    number(stalled);
    print(b"\n\0");
    print(b"selector passed 4096 scenarios, 122880 turns\n\0");
    channels::exercise();
    pipe::exercise();
    gateway::exercise(&mut api.gateway);
    hands::exercise();
    battery::exercise();
    hardware::exercise();
    timings::exercise();
    brightness::exercise();
    poll::exercise(&mut api.gateway);
    tables::exercise();
    exit(0)
}

fn number(mut value: u32) {
    let mut buf = [0u8; 12];
    let mut pos = 11;
    while value != 0 {
        pos -= 1;
        buf[pos] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    buf[pos - 1] = b' ';
    print(&buf[pos - 1..]);
}

fn print(text: &[u8]) {
    unsafe { asm!("bkpt 0xab",inout("r0") 4u32=>_,in("r1")text.as_ptr()) }
}
fn exit(code: u32) -> ! {
    let args = [0x20026u32, code];
    unsafe { asm!("bkpt 0xab",in("r0")0x20u32,in("r1")args.as_ptr(),options(noreturn)) }
}
fn fail(message: &[u8]) -> ! {
    print(message);
    exit(1)
}
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    if let Some(location) = info.location() {
        for byte in location.file().bytes().chain([b' ']) {
            print(&[byte, 0]);
        }
        let mut line = location.line();
        let mut text = [0; 11];
        let mut pos = 10;
        loop {
            pos -= 1;
            text[pos] = b'0' + (line % 10) as u8;
            line /= 10;
            if line == 0 {
                break;
            }
        }
        print(&text[pos..]);
        print(b" \0");
    }
    fail(b"panic\0")
}

fn redirect(address: usize, target: *const ()) {
    if address % 4 == 2 {
        unsafe { write_volatile(address as *mut u16, 0xbf00) };
    }
    let address = (address + 3) & !3;
    // Branch through a literal without disturbing the packet arguments in r0..r3.
    word(address, 0xf000f8df);
    word(address + 4, target as u32);
}

fn with_hooks<const N: usize>(hooks: [(usize, *const ()); N], test: impl FnOnce()) {
    let saved = hooks.map(|(at, _)| core::array::from_fn::<_, 10, _>(|i| get(at + i)));
    for (at, target) in hooks {
        redirect(at, target);
    }
    unsafe {
        asm!("dsb", "isb");
    }
    test();
    for ((at, _), bytes) in hooks.into_iter().zip(saved) {
        for (i, b) in bytes.into_iter().enumerate() {
            put(at + i, b);
        }
    }
    unsafe {
        asm!("dsb", "isb");
    }
}
