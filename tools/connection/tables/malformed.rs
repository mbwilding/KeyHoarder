use super::*;
use core::{
    ffi::CStr,
    sync::atomic::{AtomicU32, Ordering::Relaxed},
};

#[derive(Clone, Copy)]
enum Tail {
    Delimiter,
    Mode(u8),
    Silence,
    Delayed(u32, u8),
    Queries,
}
use Tail::*;

const MODE_ZERO: &[u8; 11] = b"led.mode 0\n";
const MODE_FIVE: &[u8; 11] = b"led.mode 5\n";
const TIMEOUT: u32 = 1000;
const QUERY_LIMIT: u32 = 12;
static WAITS: AtomicU32 = AtomicU32::new(0);
static ARRIVAL: AtomicU32 = AtomicU32::new(0);
static CLOCK: AtomicU32 = AtomicU32::new(0);
static LIMIT: AtomicU32 = AtomicU32::new(0);

extern "C" fn millis() -> u32 {
    CLOCK.load(Relaxed)
}

extern "C" fn resume() {
    let waits = WAITS.fetch_add(1, Relaxed) + 1;
    assert_eq!(read(INDEX), read(LENGTH));
    assert_eq!(read(OUTPUT), 0);
    assert!(waits <= SIZE as u32);
    let arrival = ARRIVAL.load(Relaxed);
    let now = millis();
    if now < arrival {
        let next = (now + TIMEOUT).min(arrival);
        CLOCK.store(next, Relaxed);
        if next == arrival {
            word(LENGTH, read(LENGTH) as u32 + MODE_FIVE.len() as u32);
        }
    } else {
        CLOCK.store(now + TIMEOUT + 1, Relaxed);
    }
    if waits == LIMIT.load(Relaxed) {
        let end = read(LENGTH);
        put(RX + end, b'\n');
        word(LENGTH, end as u32 + 1);
    }
}

const CRC_LINE: &[u8] = b"settings.crc\n";
const BRIGHTNESS_LINE: &[u8] = b"led.brightness\n";

extern "C" fn readback() {
    let waits = WAITS.fetch_add(1, Relaxed) + 1;
    assert_eq!(read(INDEX), read(LENGTH));
    assert_eq!(read(OUTPUT), 0);
    assert!(waits <= SIZE as u32);
    CLOCK.store(waits * TIMEOUT, Relaxed);
    let line = match waits {
        5 => CRC_LINE,
        10 => BRIGHTNESS_LINE,
        _ if waits == LIMIT.load(Relaxed) => b"\n",
        _ => return,
    };
    let end = read(LENGTH);
    for (i, &b) in line.iter().enumerate() {
        put(RX + end + i, b);
    }
    word(LENGTH, (end + line.len()) as u32);
}

fn queue(parts: &[&[u8]]) -> usize {
    let mut len = 0;
    for part in parts {
        assert!(len + part.len() < LENGTH - RX);
        for &b in *part {
            put(RX + len, b);
            len += 1;
        }
    }
    word(INDEX, 0);
    word(LENGTH, len as u32);
    word(OUTPUT, 0);
    len
}

fn query(focus: &mut Focus, name: &CStr) {
    let end = queue(&[name.to_bytes(), b"\n"]);
    feed(focus, name.to_bytes());
    frame(focus, name, end);
}

fn edit(focus: &mut Focus, name: &CStr, args: &str) {
    feed(focus, name.to_bytes());
    feed(focus, b" ");
    feed(focus, args.as_bytes());
}

fn transfer(
    focus: &mut Focus,
    rust: &mut Eeprom,
    name: &CStr,
    args: &str,
    accepted: bool,
    missing: u32,
    tail: Tail,
) -> bool {
    let next = match tail {
        Mode(n) | Delayed(_, n) => Some(n),
        _ => None,
    };
    let queued = next.is_some();
    let line = if next == Some(5) {
        MODE_FIVE
    } else {
        MODE_ZERO
    };
    let consumed = queued && missing > 0;
    let waits = if matches!(tail, Delayed(..)) {
        missing
    } else if consumed && !matches!(name.to_bytes(), b"palette" | b"colormap.map") {
        0
    } else {
        missing - u32::from(consumed)
    };
    WAITS.store(0, Relaxed);
    CLOCK.store(0, Relaxed);
    ARRIVAL.store(0, Relaxed);
    let probing = matches!(tail, Queries);
    let delimiter =
        waits != 0 && (matches!(tail, Delimiter | Mode(_)) || (probing && waits == QUERY_LIMIT));
    LIMIT.store(if delimiter { waits } else { 0 }, Relaxed);
    let end = queue(&[
        name.to_bytes(),
        b" ",
        args.as_bytes(),
        b"\n",
        if queued { line } else { b"" },
    ]);
    if let Delayed(ms, _) = tail {
        ARRIVAL.store(ms, Relaxed);
        word(LENGTH, (end - line.len()) as u32);
    }
    let unread = if queued && !consumed { line.len() } else { 0 };
    let extra = if probing {
        CRC_LINE.len() + BRIGHTNESS_LINE.len()
    } else {
        0
    };
    let cursor = end - unread + usize::from(delimiter) + extra;
    edit(focus, name, args);
    eeprom::set_time(2);
    crate::with_hooks(
        [
            (0x2e718, millis as *const ()),
            (
                0x3ecf4,
                if probing {
                    readback as *const ()
                } else {
                    resume as *const ()
                },
            ),
        ],
        || frame(focus, name, cursor),
    );
    assert_eq!(WAITS.load(Relaxed), waits);
    if !args.is_empty() {
        assert_eq!(read(OUTPUT), 5);
    }
    assert_eq!(rust.capture(focus, 2).unwrap(), accepted);
    if probing {
        for (cmd, reply) in [
            (c"settings.crc", b"7418/7418\r\n.\r\n".as_slice()),
            (c"led.brightness", b"17 \r\n.\r\n"),
        ] {
            feed(focus, cmd.to_bytes());
            assert_eq!(focus.push_stream(b'\n').unwrap().next_packet(64), reply);
            query(focus, cmd);
        }
    }
    if queued {
        feed(focus, &line[..line.len() - 1]);
        if consumed {
            ack(focus);
        } else {
            frame(focus, c"led.mode", end);
        }
        assert!(!rust.capture(focus, 2).unwrap());
        feed(focus, b"led.mode");
        assert_eq!(
            focus.push_stream(b'\n').unwrap().next_packet(64),
            if next == Some(5) {
                b"5 \r\n.\r\n"
            } else {
                b"0 \r\n.\r\n"
            }
        );
    }
    assert_eq!(get(MODE), if consumed { 3 } else { next.unwrap_or(3) });

    consumed
}

#[inline(never)]
fn run(
    pages: &[u8; image::SIZE],
    name: &CStr,
    args: &str,
    expected: &str,
    accepted: bool,
    missing: u32,
    tail: Tail,
) -> (usize, usize) {
    load(pages);
    put(MODE, 3);
    let mut stock = Eeprom::begin(*pages);
    let mut rust = Eeprom::begin(*pages);
    let mut focus = image::restore(pages).unwrap();
    eeprom::begin_upload(&stock);
    eeprom::poll_upload(&mut stock, 0);
    assert_eq!(rust.poll(0), Operation::Idle);
    eeprom::set_time(1);
    let end = queue(&[b"led.brightness 17\n"]);
    feed(&mut focus, b"led.brightness 17");
    frame(&mut focus, c"led.brightness", end);
    assert!(rust.capture(&mut focus, 1).unwrap());
    stock.put(rust.buffer());
    stock.commit(1);
    eeprom::check(&stock);
    let before = *rust.buffer();
    let consumed = transfer(&mut focus, &mut rust, name, args, accepted, missing, tail);
    if !accepted {
        assert_eq!(rust.buffer(), &before);
    }

    let mut reference = image::restore(&before).unwrap();
    if !args.is_empty() {
        edit(&mut reference, name, expected);
        ack(&mut reference);
        assert!(stock.capture(&mut reference, 2).unwrap());
    }
    for (i, &b) in stock.buffer().iter().enumerate() {
        assert_eq!(get(IMAGE + i), b);
    }
    assert_eq!(
        stock.buffer() == rust.buffer(),
        (accepted && !consumed) || args.is_empty()
    );
    eeprom::check(&stock);
    query(&mut reference, name);
    query(&mut reference, c"led.brightness");

    let due = stock.timer_start().unwrap() + 1001;
    eeprom::poll_upload(&mut stock, due - 1);
    assert_eq!(stock.pages(), pages);
    eeprom::poll_upload(&mut stock, due);
    assert_eq!(stock.pages(), stock.buffer());
    assert_eq!(rust.poll(1003), Operation::Erase);
    assert_eq!(rust.finish(Outcome::Completed), Operation::Write);
    assert_eq!(rust.finish(Outcome::Completed), Operation::Idle);
    assert_eq!(rust.pages(), rust.buffer());

    load(stock.pages());
    let mut cold = image::restore(stock.pages()).unwrap();
    query(&mut cold, name);
    query(&mut cold, c"led.brightness");
    let mut restored = image::restore(rust.pages()).unwrap();
    feed(&mut restored, b"led.brightness");
    assert_eq!(
        restored.push_stream(b'\n').unwrap().next_packet(64),
        b"17 \r\n.\r\n"
    );
    for cmd in [name, c"led.brightness"] {
        feed(&mut focus, cmd.to_bytes());
        feed(&mut restored, cmd.to_bytes());
        let mut live = focus.push_stream(b'\n').unwrap();
        let mut saved = restored.push_stream(b'\n').unwrap();
        loop {
            let packet = live.next_packet(64);
            assert_eq!(packet, saved.next_packet(64));
            if packet.len() < 64 {
                break;
            }
        }
    }
    (
        usize::from(consumed),
        usize::from(stock.pages() != rust.pages()),
    )
}

pub(super) fn exercise(pages: &[u8; image::SIZE]) {
    let timeout = read(STREAM + 8);
    word(STREAM + 8, TIMEOUT);
    let mut count = 0;
    let mut swallowed = 0;
    let mut different = 0;
    let mut case = |name, args: &str, expected: &str, accepted, missing, next| {
        let (consumed, diverged) = run(pages, name, args, expected, accepted, missing, next);
        count += 1;
        swallowed += consumed;
        different += diverged;
    };
    for (name, fields, _) in TABLES {
        let palette = name == c"palette";
        let colours = name == c"colormap.map";
        let lighting = palette || colours;
        let width = if palette {
            4
        } else if colours {
            2
        } else {
            1
        };
        for next in [Delimiter, Mode(0)] {
            let mut check = |args, expected, accepted, missing| {
                case(name, args, expected, accepted, missing, next)
            };
            check("", "", false, 0);
            let single = width - 1;
            let (one, short, large) = match name.to_bytes() {
                b"palette" => ("1 0 0 0", "63 0 0 0", "231 0 0 0"),
                b"colormap.map" => ("1 0", "15 0", "7 0"),
                b"macros.map" => ("1", "63", "231"),
                _ => ("1", "63", "999"),
            };
            check("1", one, !lighting, single);
            check("63", short, !lighting, single);
            check("999", large, !lighting && name != c"macros.map", single);
            check(
                "3 bad 7",
                if palette { "3 7 0 0" } else { "3 7" },
                false,
                if palette { 2 } else { 0 },
            );
            check(
                "3 7 8",
                if lighting { "3 7 8 0" } else { "3 7 8" },
                !lighting,
                u32::from(lighting),
            );
            check("3 7 8 9", "3 7 8 9", true, 0);
            for bad in ["bad", "undefined", "null", "[object Object]"] {
                let zeros = if colours {
                    "0 0"
                } else if matches!(next, Mode(_)) && !palette {
                    "0"
                } else {
                    "0 0 0 0"
                };
                check(bad, zeros, false, if colours { 2 } else { 4 });
            }
        }
        let marker = if palette {
            "5 0 0 0"
        } else if colours {
            "5 0"
        } else {
            "5"
        };
        case(name, "bad", marker, false, width, Mode(5));
        if lighting {
            case(
                name,
                "63",
                if palette { "63 5 0 0" } else { "15 5" },
                false,
                width - 1,
                Mode(5),
            );
            let mut full = [b'0'; 2 * SIZE];
            for b in full.iter_mut().skip(1).step_by(2) {
                *b = b' ';
            }
            let zeros = core::str::from_utf8(&full[..2 * fields - 1]).unwrap();
            case(name, "bad", zeros, false, fields as u32, Silence);
            full[0] = b'7';
            let expected = core::str::from_utf8(&full[..2 * fields - 1]).unwrap();
            for n in [1, fields - 1] {
                case(
                    name,
                    &expected[..2 * n - 1],
                    expected,
                    false,
                    (fields - n) as u32,
                    Silence,
                );
            }
        }
    }
    case(c"led.fade", "[object Object]", "0", false, 4, Silence);
    case(c"led.fade", "[object Object]", "0", false, 1, Mode(0));
    assert_eq!(count, 148);
    assert_eq!(swallowed, 42);
    assert_eq!(different, 94);
    print(b"seal checked 148 malformed and partial restores with 42 consumed commands and 94 differences\n\0");
    separators(pages);
    delayed(pages);
    queries(pages);
    word(STREAM + 8, timeout as u32);
}

fn delayed(pages: &[u8; image::SIZE]) {
    let mut count = 0;
    for (name, fields, _) in TABLES {
        let width = match name.to_bytes() {
            b"palette" => 4,
            b"colormap.map" => 2,
            _ => 1,
        };
        for ms in [4999, 5000, 5001] {
            for (input, mode) in [("bad", 5), ("bad", 0), ("63", 0)] {
                let short = input == "63";
                if short && width == 1 {
                    continue;
                }
                let zeros = ms / TIMEOUT as usize;
                let position = zeros + usize::from(short);
                let len = if (position + 1) % width == 0 {
                    position + 1
                } else {
                    fields
                };
                let mut expected = [b' '; 2 * SIZE];
                let mut used = 0;
                for field in 0..len {
                    let value = if field == position {
                        u16::from(mode)
                    } else if short && field == 0 {
                        if width == 4 { 63 } else { 15 }
                    } else {
                        0
                    };
                    used += decimal(&mut expected[used..], value) + 1;
                }
                let args = core::str::from_utf8(&expected[..used - 1]).unwrap();
                let waits = len - 1 - usize::from(short) + usize::from(ms % TIMEOUT as usize != 0);
                assert_eq!(
                    run(
                        pages,
                        name,
                        input,
                        args,
                        false,
                        waits as u32,
                        Delayed(ms as u32, mode)
                    ),
                    (1, 1)
                );
                count += 1;
            }
        }
    }
    assert_eq!(count, 42);
    print(b"seal confirmed 42 mode commands consumed around the client timeout\n\0");
}

fn queries(pages: &[u8; image::SIZE]) {
    let mut count = 0;
    for (name, fields, _) in TABLES {
        let lighting = name == c"palette" || name == c"colormap.map";
        let len = if lighting {
            fields
        } else {
            QUERY_LIMIT as usize
        };
        for input in ["bad", "63"] {
            if !lighting && input == "63" {
                continue;
            }
            let mut expected = [b' '; 2 * SIZE];
            let mut used = 0;
            for i in 0..len {
                let n = if i == 0 && input == "63" {
                    if name == c"palette" { 63 } else { 15 }
                } else {
                    0
                };
                used += decimal(&mut expected[used..], n) + 1;
            }
            let args = core::str::from_utf8(&expected[..used - 1]).unwrap();
            let waits = len - usize::from(input == "63");
            assert_eq!(
                run(pages, name, input, args, false, waits as u32, Queries),
                (0, 1)
            );
            count += 1;
        }
    }
    assert_eq!(count, 8);
    print(b"seal confirmed 16 readbacks consumed across 8 stalled setters\n\0");
}

fn separators(pages: &[u8; image::SIZE]) {
    let mut count = 0;
    for (name, fields, _) in TABLES {
        let mut full = [b' '; 2 * SIZE];
        full[..7].copy_from_slice(b"3 7 8 9");
        for byte in full[8..].iter_mut().step_by(2) {
            *byte = b'0';
        }
        let expected = core::str::from_utf8(&full[..fields * 2 - 1]).unwrap();
        let mut input = [0; 2 * SIZE + 4];
        for separator in [
            " ", "  ", "\t", ",", ";", "\r", "\u{a0}", "\u{feff}", "\u{85}",
        ] {
            let mut len = 0;
            for part in ["3", separator, &expected[2..]] {
                input[len..len + part.len()].copy_from_slice(part.as_bytes());
                len += part.len();
            }
            let args = core::str::from_utf8(&input[..len]).unwrap();
            let accepted = matches!(separator, " " | "  ");
            assert_eq!(
                run(pages, name, args, expected, accepted, 0, Mode(5)),
                (0, usize::from(!accepted))
            );
            count += 1;
        }
        let (after, width) = match name.to_bytes() {
            b"palette" => ("3 7 8 9 5 0 0 0", 4),
            b"colormap.map" => ("3 7 8 9 5 0", 2),
            _ => ("3 7 8 9 5", 1),
        };
        for suffix in [" ", "\t", "\r", "\u{85}"] {
            let mut raw = [0; 12];
            raw[..7].copy_from_slice(b"3 7 8 9");
            raw[7..7 + suffix.len()].copy_from_slice(suffix.as_bytes());
            let args = core::str::from_utf8(&raw[..7 + suffix.len()]).unwrap();
            assert_eq!(
                run(
                    pages,
                    name,
                    args,
                    after,
                    matches!(suffix, " " | "\r"),
                    width,
                    Mode(5)
                ),
                (1, 1)
            );
            count += 1;
        }
    }
    for (values, fields) in [(b"3 7 8 ".as_slice(), 16), (b"0 4 5 3 ".as_slice(), 16)] {
        let mut data = [0; 128];
        for chunk in data.chunks_exact_mut(values.len()).take(fields) {
            chunk.copy_from_slice(values);
        }
        let args = core::str::from_utf8(&data[..fields * values.len() - 1]).unwrap();
        assert_eq!(run(pages, c"palette", args, args, true, 0, Mode(5)), (0, 0));
    }
    assert_eq!(count, 78);
    print(b"seal checked 54 numeric separators, 24 untrimmed suffixes and 2 palette formats\n\0");
}
