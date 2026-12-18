use super::{IO, NOW, fail, get, millis, print, put, word};

const COPY: usize = 0x20007aa8;
const MASK: usize = 0x20007a80;
const CALLS: usize = IO + 512;
const CHANNELS: usize = CALLS + 8;
const FIRST: usize = CALLS + 12;
const STOP: usize = FIRST + 4;

#[repr(C)]
struct Config {
    start: Option<extern "C" fn()>,
    stop: Option<extern "C" fn()>,
    allocate: Option<extern "C" fn(*mut u8) -> u32>,
    postpone: Option<extern "C" fn()>,
    millis: Option<extern "C" fn() -> u32>,
}
const _: () = assert!(size_of::<Config>() == 20 && align_of::<Config>() == 4);

fn load(addr: usize) -> u32 {
    unsafe { core::ptr::read_volatile(addr as *const u32) }
}
extern "C" fn start() {
    put(CALLS, get(CALLS) + 1)
}
extern "C" fn stop() {
    put(CALLS + 1, get(CALLS + 1) + 1)
}
extern "C" fn postpone() {
    put(CALLS + 2, get(CALLS + 2) + 1)
}
extern "C" fn allocate(out: *mut u8) -> u32 {
    let n = get(CALLS + 3);
    if n == 0 {
        word(FIRST, out as u32);
    }
    if n >= 3 || out as u32 != load(FIRST) + u32::from(n) {
        fail(b"PPI output stride\0");
    }
    put(CALLS + 3, n + 1);
    if n == get(STOP) {
        return 1;
    }
    unsafe { out.write(get(CHANNELS + usize::from(n))) };
    0
}

fn install(bits: u8) {
    let init: extern "C" fn(&Config) -> u32 =
        unsafe { core::mem::transmute(load(load(0x27200) as usize + 16)) };
    let mut config = Config {
        start: (bits & 1 != 0).then_some(start),
        stop: (bits & 2 != 0).then_some(stop),
        allocate: (bits & 4 != 0).then_some(allocate),
        postpone: (bits & 8 != 0).then_some(postpone),
        millis: (bits & 16 != 0).then_some(millis),
    };
    let expected: [u32; 5] = unsafe { core::mem::transmute_copy(&config) };
    word(COPY - 4, 0x1234);
    word(COPY + 20, 0x4321);
    if init(&config) != 0 {
        fail(b"RF callback init\0");
    }
    unsafe { core::ptr::write_volatile(&mut config, core::mem::zeroed()) };
    if load(COPY - 4) != 0x1234
        || load(COPY + 20) != 0x4321
        || expected
            .into_iter()
            .enumerate()
            .any(|(i, p)| load(COPY + 4 * i) != p)
    {
        fail(b"RF callback copy\0");
    }
}

fn reserve() {
    let run: extern "C" fn() = unsafe { core::mem::transmute(0x27695usize) };
    put(CALLS + 3, 0);
    run();
}

fn caller() {
    let initialise: extern "C" fn() -> u32 = unsafe { core::mem::transmute(0x27e09usize) };
    let calls = [0x27e22, 0x27e44, 0x27e54, 0x27e66, 0x27e76];
    let read = |addr| unsafe { core::ptr::read_volatile(addr as *const u16) };
    let write = |addr, value| unsafe { core::ptr::write_volatile(addr as *mut u16, value) };
    let saved = calls.map(|addr: usize| [read(addr), read(addr + 2)]);
    let cleanup = load(0x27d8c);
    word(0x27d8c, 0xbf004770);
    for fail_at in 0..=3 {
        put(STOP, fail_at);
        for failed in 0..=calls.len() {
            for (i, addr) in calls.into_iter().enumerate() {
                // Replace only the five downstream calls with a boolean result.
                write(addr, 0x2000 | u16::from(i != failed));
                write(addr + 2, 0xbf00);
            }
            put(0x20007a24, 0);
            put(CALLS + 3, 0);
            let success = failed == calls.len();
            if initialise() != u32::from(!success)
                || get(0x20007a24) != u8::from(success)
                || get(CALLS + 3) != (fail_at + 1).min(3)
            {
                fail(b"PPI caller result\\0");
            }
        }
    }
    for (addr, [first, second]) in calls.into_iter().zip(saved) {
        write(addr, first);
        write(addr + 2, second);
    }
    word(0x27d8c, cleanup);
    put(0x20007a24, 0);
}

pub(super) fn exercise() {
    word(NOW, 0x123456);
    for bits in 0..32 {
        word(CALLS, 0);
        put(STOP, 0);
        install(bits);
        for (index, addr) in [0x28759usize, 0x28769, 0x27441].into_iter().enumerate() {
            let run: extern "C" fn() = unsafe { core::mem::transmute(addr) };
            run();
            if get(CALLS + index) != u8::from(bits & [1, 2, 8][index] != 0) {
                fail(b"clock or postpone\0");
            }
        }
        word(0x20007ac8, 0xabffffff);
        let time: extern "C" fn() = unsafe { core::mem::transmute(0x2793dusize) };
        time();
        if load(0x20007ac8) != 0xab000000 | if bits & 16 != 0 { millis() } else { 0 } {
            fail(b"RF millis\0");
        }
        reserve();
        if get(CALLS + 3) != u8::from(bits & 4 != 0) {
            fail(b"RF allocator\0");
        }
    }
    install(0b10111);
    for fail_at in 0..3 {
        put(STOP, fail_at);
        for i in 0..8 {
            word(MASK + 4 * i, 0xaaaaaaaa);
        }
        reserve();
        if get(CALLS + 3) != fail_at + 1 || (0..8).any(|i| load(MASK + 4 * i) != 0xaaaaaaaa) {
            fail(b"PPI partial allocation\0");
        }
    }
    put(STOP, 3);
    for a in 0..20 {
        for b in 0..20 {
            for c in 0..20 {
                if a == b || a == c || b == c {
                    continue;
                }
                put(CHANNELS, a);
                put(CHANNELS + 1, b);
                put(CHANNELS + 2, c);
                reserve();
                if get(CALLS + 3) != 3
                    || load(MASK) != (1 << a) | (1 << b)
                    || load(MASK + 4) != 1 << c
                {
                    fail(b"PPI masks\0");
                }
                for (i, ch) in [a, b, c].into_iter().enumerate() {
                    let endpoint = 0x4001f510 + 8 * u32::from(ch);
                    if load(MASK + 8 + 4 * i) != endpoint || load(MASK + 20 + 4 * i) != endpoint + 4
                    {
                        fail(b"PPI endpoints\0");
                    }
                }
            }
        }
    }
    caller();
    print(
        b"callbacks matched 32 configurations, 3 allocation failures, 6840 PPI assignments and 24 caller results\n\0",
    );
}
