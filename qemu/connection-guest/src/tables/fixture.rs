pub(super) const TABLES: [(&core::ffi::CStr, usize, u8); 6] = [
    (c"macros.map", 2048, 1),
    (c"keymap.custom", 800, 1),
    (c"superkeys.map", 774, 2),
    (c"combos.map", 289, 33),
    (c"palette", 64, 1),
    (c"colormap.map", 1780, 1),
];

fn value(table: usize, i: usize) -> u16 {
    match table {
        0 if i + 2 >= 2048 => 0,
        0 => 11,
        1 => [53980, 4, 53981, 65535, 0x104, 0x48e9][i % 6],
        2 => [4, 224, 1, 1, 1, 1][i % 6],
        3 if i == 0 => 32,
        3 => [1, 2, 0, 0, 0, 0, 0, 0, 4][(i - 1) % 9],
        4 => (i * 17) as u8 as u16,
        _ => (i * 7 % 16) as u16,
    }
}

pub(super) fn arguments(index: usize, len: usize, bound: bool, args: &mut [u8]) -> usize {
    let mut used = 0;
    for i in 0..len {
        if i != 0 {
            args[used] = b' ';
            used += 1;
        }
        used += decimal(
            &mut args[used..],
            if index == 1 && !bound {
                4
            } else {
                value(index, i)
            },
        );
    }
    used
}
pub(super) fn input(name: &str, args: &mut [u8]) -> usize {
    if let Some(i) = TABLES
        .iter()
        .position(|entry| entry.0.to_bytes() == name.as_bytes())
    {
        return arguments(i, TABLES[i].1, true, args);
    }
    let value: &[u8] = match name {
        "keymap.onlyCustom" | "capsword.enabled" | "autoshift.enabled" => b"0",
        "idleleds.true_sleep" | "wireless.battery.savingMode" => b"1",
        "wireless.rf.power" => b"2",
        "settings.defaultLayer" | "capsword.continuation" => b"3",
        "mouse.speedDelay" | "mouse.accelDelay" | "mouse.wheelDelay" | "qukeys.holdTimeout" => {
            b"91 1"
        }
        "superkeys.overlap" => b"61",
        "autoshift.timeout" | "superkeys.timeout" | "superkeys.holdstart" => b"301",
        _ => b"37",
    };
    args[..value.len()].copy_from_slice(value);
    value.len()
}
pub(super) fn decimal(out: &mut [u8], value: u16) -> usize {
    let mut pos = if value < 10 {
        0
    } else {
        decimal(out, value / 10)
    };
    out[pos] = b'0' + (value % 10) as u8;
    pos += 1;
    pos
}

pub(super) fn aligned<'a>(
    name: &str,
    packets: usize,
    digits: usize,
    buffer: &'a mut [u8],
) -> (&'a str, usize) {
    let tail = match name {
        "macros.map" => b"8 123 0 0",
        "keymap.custom" => b"4 260 5 6",
        _ => unreachable!(),
    };
    let split = packets * 64 - name.len() - 1;
    let padding = split - 2 - digits;
    let mut used = 0;
    for i in 0..padding / 3 {
        if i < padding % 3 {
            buffer[used] = b'0';
            used += 1;
        }
        buffer[used..used + 3].copy_from_slice(b"11 ");
        used += 3;
    }
    assert_eq!(used, padding);
    buffer[used..used + tail.len()].copy_from_slice(tail);
    (
        core::str::from_utf8(&buffer[..used + tail.len()]).unwrap(),
        split,
    )
}
