use super::{IO, fail, get, print, put, redirect, word};

const HOST: usize = 0x20007a34;
const ENGINE: usize = 0x20007a40;
const DRIVER: usize = 0x20007a24;
const TABLE: usize = IO + 1100;
const CALLS: usize = TABLE + 48;
const STOPS: usize = CALLS + 1;
const CLOSED: usize = CALLS + 2;
const RESTARTS: usize = CALLS + 3;
const ERROR: usize = CALLS + 4;

extern "C" fn begin(mode: u32) -> u32 {
    if mode != 1 {
        fail(b"gateway mode\0");
    }
    if get(ERROR) != 0 {
        return 1;
    }
    put(ENGINE, 1);
    word(ENGINE + 4, TABLE as u32);
    put(DRIVER + 1, 1);
    0
}
extern "C" fn open(id: u32) -> u32 {
    put(ERROR + 1, id as u8);
    u32::from(get(ERROR))
}

fn check_open(active: bool) {
    let pipe_open: extern "C" fn(u32) -> u32 = unsafe { core::mem::transmute(0x273e5usize) };
    for result in 0..4 {
        put(ERROR, result);
        for id in 0..=255u8 {
            let routed = active && (1..=7).contains(&id);
            put(ERROR + 1, 0);
            if pipe_open(id.into()) != if routed { result.into() } else { 1 }
                || get(ERROR + 1) != if routed { id } else { 0 }
            {
                fail(b"pipe open routing\0");
            }
        }
    }
    put(ERROR, 0);
}

extern "C" fn service() {
    put(CALLS, get(CALLS) + 1);
}
extern "C" fn stop() {
    put(STOPS, get(STOPS) + 1);
}
extern "C" fn close() {
    put(CLOSED, get(CLOSED) + 1);
}
extern "C" fn restart() {
    put(RESTARTS, get(RESTARTS) + 1);
}

fn reset() {
    for at in [HOST, ENGINE, ENGINE + 4, ENGINE + 8, DRIVER, CALLS, ERROR] {
        word(at, 0);
    }
    put(HOST + 2, 1);
    word(TABLE, restart as *const () as u32);
    word(TABLE + 12, close as *const () as u32);
    word(TABLE + 24, open as *const () as u32);
    word(TABLE + 40, service as *const () as u32);
    word(0x20007ab4, 0);
}

pub(super) fn exercise() {
    redirect(0x282f4, begin as *const ());
    redirect(0x28c54, stop as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    let enable: extern "C" fn() -> u32 = unsafe { core::mem::transmute(0x28429usize) };
    let disable: extern "C" fn() -> u32 = unsafe { core::mem::transmute(0x27451usize) };
    let poll: extern "C" fn() = unsafe { core::mem::transmute(0x28379usize) };
    reset();
    put(ERROR, 1);
    if enable() != 1 || get(HOST) != 0 {
        fail(b"gateway failed start\0");
    }
    reset();
    check_open(false);
    if enable() != 0 {
        fail(b"enable before open\0");
    }
    check_open(true);
    poll();
    check_open(true);
    if disable() != 0 {
        fail(b"disable before open\0");
    }
    check_open(true);
    poll();
    check_open(false);
    put(DRIVER + 1, 0);
    poll();
    check_open(false);
    poll();
    check_open(false);
    for running in 1..=32 {
        for waiting in 0..=32 {
            reset();
            if enable() != 0 || get(HOST) != 1 || enable() != 1 || disable() != 1 {
                fail(b"gateway pre poll\0");
            }
            for count in 1..=running {
                poll();
                if get(HOST) != 2 || get(HOST + 1) != 1 || get(CALLS) != count {
                    fail(b"gateway running\0");
                }
            }
            if disable() != 0 || get(HOST) != 3 || disable() != 1 || enable() != 1 {
                fail(b"gateway stopping\0");
            }
            poll();
            for _ in 0..waiting {
                poll();
            }
            if get(HOST) != 3
                || get(ENGINE) != 2
                || get(STOPS) != 1
                || get(CALLS) != running
                || get(CLOSED) != 0
            {
                fail(b"gateway delayed stop\0");
            }
            put(DRIVER + 1, 0);
            poll();
            if get(HOST) != 3 || get(ENGINE) != 0 || get(CLOSED) != 1 || get(RESTARTS) != 0 {
                fail(b"gateway close\0");
            }
            poll();
            if get(HOST) != 0 || get(HOST + 1) != 0 || get(CLOSED) != 1 || get(CALLS) != running {
                fail(b"gateway stopped\0");
            }
        }
    }
    print(b"poll matched 1056 delayed gateway stops and 7168 pipe opens\n\0");
}
