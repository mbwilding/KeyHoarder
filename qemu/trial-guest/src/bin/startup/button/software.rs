use super::{PAGE, flash::boot, patch, read, write};
use crate::rf::replace;

const RUST_PAGE: usize = 0x300000;

const PLUGIN: usize = 0x20050000;
const PHASE: usize = PLUGIN + 0x100;
const SIDES: usize = PHASE + 4;
const REPLY: usize = SIDES + 4;
const SETTINGS: usize = 0x75000;
const MARK: u32 = 0x12345678;

fn advance(n: u32) {
    assert_eq!(read(PHASE), n);
    write(PHASE, n + 1);
}

extern "C" fn sides() -> u32 {
    read(SIDES)
}

extern "C" fn info(_: usize, dst: usize) {
    write(dst + 12, 1);
}

extern "C" fn erase_settings(_: usize, at: usize, pages: usize, context: usize) -> u32 {
    advance(0);
    assert_eq!((at, pages, context), (SETTINGS, 2, 0));
    for addr in (at..at + pages * 4096).step_by(4) {
        write(addr, u32::MAX);
    }
    write(0x2000cdf8, 1);
    0
}

extern "C" fn detach() {
    advance(1);
}

extern "C" fn erase_request(at: usize) {
    advance(2);
    assert_eq!(at, PAGE);
    for addr in (PAGE..PAGE + 4096).step_by(4) {
        write(addr, u32::MAX);
    }
}

extern "C" fn programme(at: usize, src: usize, words: usize) {
    advance(3);
    assert_eq!((at, words), (PAGE, 4));
    for i in (0..16).step_by(4) {
        assert_eq!(read(at + i), u32::MAX);
        write(at + i, read(src + i));
    }
}

extern "C" fn delay(ms: u32) {
    advance(4);
    assert_eq!(ms, 100);
}

extern "C" fn disable() {
    advance(5);
}

extern "C" fn boolean(_: usize, text: *const core::ffi::c_char) {
    let value = unsafe { core::ffi::CStr::from_ptr(text) };
    assert_eq!(read(REPLY), 0);
    write(
        REPLY,
        match value.to_bytes() {
            b"true" => 1,
            b"false" => 2,
            _ => panic!(),
        },
    );
}

extern "C" fn separator(_: usize, byte: u32) {
    assert_eq!(byte, 32);
    assert!(matches!(read(REPLY), 1 | 2));
    write(REPLY, read(REPLY) + 2);
}

fn hook(at: usize, original: u32, function: *const ()) {
    let delta = (function as usize & !1).checked_sub(at + 4).unwrap();
    assert!(delta < 1 << 22);
    let delta = delta as u32;
    let call =
        (0xb800f000 | (original & 0x40000000)) | (delta >> 12) | (((delta >> 1) & 0x7ff) << 16);
    replace(at, original, call);
}

fn prepare() {
    for (at, before, target) in [
        (0x486ea, 0xbf28f7f4, boolean as *const ()),
        (0x413dc, 0xb8b7f7fc, separator as *const ()),
        (0x41694, 0xfe58f7ff, sides as *const ()),
        (0x416a6, 0xfe4ff7ff, sides as *const ()),
        (0x416e0, 0xfd70f7ff, info as *const ()),
        (0x3f6ae, 0xff71f7fa, erase_settings as *const ()),
        (0x4172c, 0xfa17f7fc, detach as *const ()),
        (0x43570, 0xfd02f7f9, erase_request as *const ()),
        (0x43586, 0xfd0ff7f9, programme as *const ()),
        (0x4173a, 0xfff1f7ec, delay as *const ()),
        (0x4173e, 0xffa7f7f9, disable as *const ()),
    ] {
        hook(at, before, target);
    }
    // Stub help, HID, reset pins, side validation, live traffic, storage busy and logging.
    for (at, original, result) in [
        (0x486d8, 0xff78f7ff, 0),
        (0x413c6, 0xffc7f7f0, 0),
        (0x41620, 0xf83ef007, 0),
        (0x4165e, 0xff65f7ff, 0),
        (0x41664, 0xff72f7ff, 0),
        (0x4166a, 0xfef1f7ff, 0),
        (0x416f8, 0xfeaaf7ff, 0),
        (0x416bc, 0xfe28f7ff, 1),
        (0x416d4, 0xfe1cf7ff, 1),
        (0x416e6, 0xfebdf7ff, 1),
        (0x3f66c, 0xf818f7fb, 0),
        (0x3f694, 0xfd6af7fd, 0),
    ] {
        replace(at, original, 0xbf002000 | result);
    }
    replace(0x3f45a, 0x5380f04f, 0x1300f44f);
    // Return 3 at the reset boundary.
    patch(0x41742, 0xf7fd, 0x2003);
    patch(0x41744, 0xfaf9, 0xe770);
}

fn focus(line: &core::ffi::CStr) -> u32 {
    let dispatch: unsafe extern "C" fn(usize, *const core::ffi::c_char) -> u32 =
        unsafe { core::mem::transmute(0x41615usize) };
    unsafe { dispatch(PLUGIN, line.as_ptr()) }
}

fn approve_with_key() {
    let key: unsafe extern "C" fn(usize, u32, u32, u32) =
        unsafe { core::mem::transmute(0x414b9usize) };
    let poll: unsafe extern "C" fn(usize) = unsafe { core::mem::transmute(0x414f5usize) };
    let tick = read(0x414f0) as usize;
    assert_eq!(tick, 0x20011eb0);
    write(PLUGIN + 0x64, 1 << 16);
    write(tick, 0xffff);
    for (pos, flags) in [(1, 2), (0, 0x82), (0, 1), (0, 3)] {
        unsafe { key(PLUGIN, 0, pos, flags) };
        assert_eq!(read(PLUGIN + 0x64), 1 << 16);
    }
    unsafe { key(PLUGIN, 0, 0, 2) };
    assert_eq!(read(PLUGIN + 0x64), (1 << 16) | 1);
    write(tick, 0x10000);
    unsafe { poll(PLUGIN) };
    assert_eq!(focus(c"upgrade.neuron"), 2);
    write(tick, 0x10001);
    unsafe { poll(PLUGIN) };
    assert_eq!(read(PLUGIN + 0x64), (1 << 16) | 0x100);
}

fn stock_stream(connected: bool) {
    let stream: &[u8] = if connected {
        include_bytes!(concat!(env!("TRIAL_DIR"), "/stock-key.entry"))
    } else {
        include_bytes!(concat!(env!("TRIAL_DIR"), "/stock-auto.entry"))
    };
    let commands = stream
        .strip_prefix(b"hardware.version\nversion\nhardware.firmware\n")
        .unwrap();
    let mut stage = 0;
    for line in commands.split_inclusive(|&b| b == b'\n') {
        let command = line.strip_suffix(b"\n").unwrap();
        let mut buf = [0; 32];
        buf[..command.len()].copy_from_slice(command);
        let name = core::ffi::CStr::from_bytes_until_nul(&buf).unwrap();
        match (stage, command) {
            (0, b"upgrade.start") => {
                assert_eq!(focus(name), 1);
                assert_eq!(read(PHASE), 0);
                stage = 1;
            }
            (1 | 2, b"upgrade.isReady") => {
                write(REPLY, 0);
                assert_eq!(focus(name), 0);
                if connected && stage == 1 {
                    assert_eq!(read(REPLY), 4);
                    assert_eq!(focus(c"upgrade.neuron"), 2);
                    approve_with_key();
                    stage = 2;
                } else {
                    assert_eq!(read(REPLY), 3);
                    stage = 3;
                }
            }
            (3, b"upgrade.neuron") => {
                assert_eq!(focus(name), 3);
                stage = 4;
            }
            _ => panic!(),
        }
    }
    assert_eq!(stage, 4);
}

#[cfg(not(feature = "bounded"))]
fn rust_stream() {
    let stream = include_bytes!(concat!(env!("TRIAL_DIR"), "/rust.entry"));
    for enabled in [false, true] {
        let mut parser = focus_protocol::Focus::default();
        parser.set_bootloader_available(enabled);
        let mut count = 0;
        for &byte in stream {
            if let Some(mut reply) = parser.push_stream(byte) {
                let expected: &[u8] = match count {
                    0 => b"Defy-wireless \r\n.\r\n",
                    1 => include_bytes!(concat!(env!("TRIAL_DIR"), "/rust-version.reply")),
                    2 if enabled => b"ready \r\n.\r\n",
                    3 if enabled => b"\r\n.\r\n",
                    2 | 3 => b"unavailable \r\n.\r\n",
                    _ => panic!(),
                };
                assert_eq!(reply.next_packet(64), expected);
                assert!(reply.next_packet(64).is_empty());
                count += 1;
            }
            assert_eq!(parser.take_bootloader_request(), enabled && count == 4);
        }
        assert_eq!(count, 4);
        assert!(!parser.take_bootloader_request());
    }
}

pub fn exercise() {
    prepare();
    write(0xff8, 0x77000);
    write(0xffc, 0x7e000);
    for connected in [1, 0] {
        for at in (PLUGIN..=PHASE).step_by(4) {
            write(at, 0);
        }
        write(SIDES, connected);
        for (i, value) in [1, 16, 0x4ecb3738, 0].into_iter().enumerate() {
            write(PAGE + i * 4, value);
        }
        for at in (SETTINGS..SETTINGS + 8192).step_by(4) {
            write(at, MARK);
        }
        assert_eq!(focus(c"upgrade.neuron"), 2);
        stock_stream(connected == 1);
        assert_eq!(read(PHASE), 6);
        for at in (SETTINGS..SETTINGS + 8192).step_by(4) {
            assert_eq!(read(at), u32::MAX);
        }
        for offset in (0..4096).step_by(4) {
            assert_eq!(read(PAGE + offset), read(RUST_PAGE + offset));
        }
        boot(false, 1, true);
        boot(false, 0, false);
    }
    for at in (SETTINGS..SETTINGS + 8192).step_by(4) {
        write(at, MARK);
    }
    #[cfg(not(feature = "bounded"))]
    rust_stream();
    for offset in (0..4096).step_by(4) {
        write(PAGE + offset, read(RUST_PAGE + offset));
    }
    boot(false, 1, true);
    boot(false, 0, false);
    for at in (SETTINGS..SETTINGS + 8192).step_by(4) {
        assert_eq!(read(at), MARK);
    }
}
