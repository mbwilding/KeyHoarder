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

fn check_open(api: &dygma_rf_gateway::Gateway, active: bool) {
    let pipe_open = |id| unsafe { (api.open)(id) };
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

pub(super) fn exercise(api: &mut dygma_rf_gateway::Gateway) {
    redirect(0x282f4, begin as *const ());
    redirect(0x28c54, stop as *const ());
    unsafe { core::arch::asm!("dsb", "isb") };
    let enable = || unsafe { (api.enable)() };
    let disable = || unsafe { (api.disable)() };
    let poll = || unsafe { (api.poll)() };
    reset();
    put(ERROR, 1);
    if enable() != 1 || get(HOST) != 0 {
        fail(b"gateway failed start\0");
    }
    reset();
    check_open(api, false);
    if enable() != 0 {
        fail(b"enable before open\0");
    }
    check_open(api, true);
    poll();
    check_open(api, true);
    if disable() != 0 {
        fail(b"disable before open\0");
    }
    check_open(api, true);
    poll();
    check_open(api, false);
    put(DRIVER + 1, 0);
    poll();
    check_open(api, false);
    poll();
    check_open(api, false);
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
    for running in 0..=32 {
        for waiting in 0..=32 {
            reset();
            if unsafe { (api.enable)() } != 0
                || unsafe { (api.open)(1) } != 0
                || unsafe { (api.open)(2) } != 0
            {
                fail(b"Rust gateway enable\0");
            }
            let mut radio = unsafe { dygma_rf_gateway::Radio::new(api) };
            for _ in 0..running {
                radio.poll();
            }
            let mut stopping = radio
                .stop()
                .unwrap_or_else(|_| fail(b"Rust gateway disable\0"));
            for _ in 0..waiting {
                stopping.poll();
            }
            if get(STOPS) != 1 || get(CLOSED) != 0 || get(CALLS) != running + 1 {
                fail(b"Rust gateway pending\0");
            }
            put(DRIVER + 1, 0);
            for _ in 0..4 {
                stopping.poll();
            }
            if get(HOST) != 0
                || get(STOPS) != 1
                || get(CLOSED) != 1
                || get(CALLS) != running + 1
                || get(RESTARTS) != 0
            {
                fail(b"Rust gateway inactive\0");
            }
        }
    }
    print(b"poll matched 1089 Rust gateway shutdowns\n\0");
    print(b"poll matched 1056 delayed gateway stops and 7168 pipe opens\n\0");
}
