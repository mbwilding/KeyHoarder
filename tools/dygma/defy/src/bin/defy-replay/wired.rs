use crate::{board::*, cpu::*, loader::*, matrix::stock_matrix, stock::*};
use defy_tools::{
    file,
    scanner::{VERSION, inspect},
};
use std::{
    cell::RefCell,
    fs,
    io::{Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    rc::Rc,
    time::{Duration, Instant},
};

fn compare_matrix(mask: u32, loader: &[u8], elf: &[u8], package: &[u8]) {
    for (name, switches, stock, rust) in [
        ("idle", &[][..], &[][..], &[][..]),
        ("ordinary", &[(30, 70)], &[30, 70], &[30, 70]),
        ("short", &[(30, 45)], &[30, 51], &[30, 45]),
        ("bounce", &[(30, 31), (33, 70)], &[30, 70], &[33, 70]),
        ("pulse", &[(30, 31)], &[30, 51], &[]),
        (
            "double",
            &[(30, 40), (50, 60)],
            &[30, 60],
            &[30, 40, 50, 60],
        ),
    ] {
        let inputs: Vec<_> = switches.iter().map(|&(a, b)| (a, b, 1)).collect();
        let edges = stock_matrix(package, &inputs, 100);
        let expected: Vec<_> = stock
            .iter()
            .enumerate()
            .map(|(i, &t)| (t, 1 - i as u32 % 2))
            .collect();
        assert_eq!(edges, expected, "stock {name}");
        let mut board = Replay::new(mask, "", false, false);
        board.switches = Some(
            switches
                .iter()
                .map(|&(a, b)| (a * 1000, b * 1000, 0, 0))
                .collect(),
        );
        let b = limited(board, loader, elf, 0);
        let rows: Vec<_> = (0..=rust.len())
            .map(|i| [(i % 2) as u8, 0, 0, 0, 0])
            .collect();
        assert_eq!(b.rows, rows, "wired {name}");
        for (i, (&sent, t)) in b.edges[1..].iter().zip(rust).enumerate() {
            let min = if name == "bounce" && i == 0 {
                4000
            } else {
                3000
            };
            assert!(
                (min..min + 3000).contains(&(sent - t * 1000)),
                "{name} {:?}",
                b.edges
            );
        }
    }
    for gap in [1, 20] {
        let inputs: Vec<_> = (200..2200)
            .step_by(200)
            .flat_map(|t| [(t, t + 40, 1), (t + 40 + gap, t + 80 + gap, 2)])
            .collect();
        let edges = stock_matrix(package, &inputs, 2400);
        let expected: Vec<_> = inputs
            .iter()
            .flat_map(|&(a, b, key)| [(a, key), (b, 0)])
            .collect();
        assert_eq!(edges, expected);
    }
    println!("Matrix debounce and alternating key comparisons passed");
}

fn limited(mut b: Replay, loader: &[u8], elf: &[u8], strip: u8) -> Replay {
    b.limit = Some(100000);
    let mut session = Board::new(b, ()).start(loader, elf, false, strip, false);
    session.run(30_000_000);
    let b = std::mem::take(&mut session.state.borrow_mut().b);
    assert_eq!(Some(b.ticks), b.limit);
    b
}

struct PairedHalf {
    active: bool,
    peer: Rc<RefCell<Child>>,
    pwm: Vec<(u32, [u8; 4])>,
    layer: u8,
    matrix: u16,
}

impl Hooks for PairedHalf {
    fn read(&mut self, b: &mut Replay, addr: u32) -> Option<u32> {
        if addr != SIO + 4 {
            return None;
        }
        let pressed = self.active && (50000..70000).contains(&b.ticks) && b.pins & 256 == 0;
        Some((u32::from(b.right) << 25) | (255 - u32::from(pressed)))
    }
    fn finish(&mut self, b: &mut Replay) -> bool {
        if b.selected == Some(19) {
            if b.tx.starts_with(&[80, 1]) {
                assert_eq!(b.tx.len(), 200);
                self.pwm.push((b.ticks, b.tx[2..6].try_into().unwrap()));
            }
            return false;
        }
        let mut peer = self.peer.borrow_mut();
        let stdin = peer.stdin.as_mut().unwrap();
        stdin.write_all(&(b.ticks / 1000).to_le_bytes()).unwrap();
        stdin
            .write_all(&[b.right.into(), b.tx.len().try_into().unwrap()])
            .unwrap();
        stdin.write_all(&b.tx).unwrap();
        stdin.flush().unwrap();
        let stdout = peer.stdout.as_mut().unwrap();
        let mut header = [0; 4];
        stdout.read_exact(&mut header).unwrap();
        self.layer = header[0];
        self.matrix = u16::from_le_bytes([header[2], header[3]]);
        b.reply.resize(header[1].into(), 0);
        stdout.read_exact(&mut b.reply).unwrap();
        b.selected = None;
        true
    }
}

fn paired(loader: &[u8], elf: &[u8], binary: &Path, strip: u8, active: bool, keys_only: bool) {
    let peer = Rc::new(RefCell::new(
        Command::new(binary)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    ));
    let mut sessions = [false, true].map(|right| {
        let mut b = Replay::new(MASK, "", right, keys_only);
        b.press = (right == active).then_some(50000);
        let h = PairedHalf {
            active: right == active,
            peer: peer.clone(),
            pwm: vec![],
            matrix: 0,
            layer: 0,
        };
        Board::new(b, h).start(loader, elf, false, strip, false)
    });
    for time in (100..=95000).step_by(100) {
        for session in &mut sessions {
            session.advance(time);
        }
        if !matches!(time, 45000 | 65000 | 90000) {
            continue;
        }
        let held = time == 65000;
        for session in &sessions {
            let s = session.state.borrow();
            assert_eq!(s.h.matrix, u16::from(held) << (15 * u16::from(active)));
            assert_eq!(s.h.layer, u8::from(held));
            if keys_only {
                continue;
            }
            assert_eq!(
                s.h.pwm.last().unwrap().1,
                if held { [0, 204, 0, 0] } else { [204, 0, 0, 0] }
            );
            if strip != 0 {
                let expected = u32::from(strip / 2) << if held { 24 } else { 16 };
                assert_eq!(
                    *s.b.strips.last().unwrap(),
                    expected.to_le_bytes().repeat(53)
                );
            }
        }
    }
    peer.borrow_mut().stdin.take();
    let start = Instant::now();
    loop {
        if let Some(status) = peer.borrow_mut().try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        if start.elapsed() > Duration::from_secs(5) {
            let mut child = peer.borrow_mut();
            let _ = child.kill();
            let _ = child.wait();
            panic!("Controller did not exit");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    for session in &sessions {
        let s = session.state.borrow();
        if keys_only {
            assert!(s.b.pages.is_empty() && s.b.strips.is_empty());
            continue;
        }
        let changes: Vec<_> = s.h.pwm.iter().filter(|(t, _)| *t >= 45000).collect();
        assert_eq!(changes.len(), 2);
        for ((t, _), edge) in changes.into_iter().zip([54000, 74000]) {
            assert!((edge..edge + 5000).contains(t));
        }
    }
    println!(
        "Paired ARM press and release passed, active right={active}, strip={strip}, keys only={keys_only}"
    );
}

fn run(
    b: Replay,
    loader: &[u8],
    elf: &[u8],
    expected: u32,
    inject: bool,
    strip: u8,
    command: bool,
) -> Replay {
    let session = Board::new(b, ()).run(loader, elf, expected, inject, strip, command);
    std::mem::take(&mut session.state.borrow_mut().b)
}

fn recovery(loader: &[u8], elf: &[u8], right: bool) {
    let start = |fault| Replay::new(MASK, fault, right, false);
    let failed = run(start("spi"), loader, elf, 8, false, 0, false);
    for (fault, expected) in [("spi", 8), ("", 0)] {
        let mut retry = start(fault);
        failed.watchdog_restart(loader, &mut retry);
        let retry = run(retry, loader, elf, expected, false, 0, false);
        let mut blocked = start("");
        retry.watchdog_restart(loader, &mut blocked);
        let blocked = run(blocked, loader, elf, 1, false, 0, false);
        assert!(blocked.loads.is_empty() && blocked.writes == 0);
    }
    let cold = run(start(""), loader, elf, 0, false, 0, false);
    assert_eq!(cold.reg[&(WD + 28)].to_le_bytes(), *b"DFY1");
}

fn damaged_metadata(elf: &[u8]) {
    let metadata = inspect(elf).unwrap().metadata.unwrap();
    let start = metadata.as_ptr() as usize - elf.as_ptr() as usize;
    let sh = u32::from_le_bytes(elf[32..36].try_into().unwrap()) as usize;
    let sections = u16::from_le_bytes(elf[48..50].try_into().unwrap()) as usize;
    let header = (sh..sh + 40 * sections)
        .step_by(40)
        .find(|&i| {
            elf[i + 16..i + 20] == (start as u32).to_le_bytes()
                && elf[i + 20..i + 24] == (metadata.len() as u32).to_le_bytes()
        })
        .unwrap();
    for (pos, mask) in (0..51).map(|i| (start + i * 4, 1)).chain([
        (header + 8, 2),
        (header + 12, FLASH),
        (header + 20, 4),
    ]) {
        let mut damaged = elf.to_vec();
        for (dst, byte) in damaged[pos..].iter_mut().zip(mask.to_le_bytes()) {
            *dst ^= byte;
        }
        assert!(
            inspect(&damaged).is_err(),
            "accepted damaged metadata at {pos:#x}"
        );
    }
    println!("54 malformed inspection records rejected");
}

fn matrix_sweep(loader: &[u8], elf: &[u8], right: bool, strip: u8) {
    for column in 0..8 {
        let mut board = Replay::new(MASK, "", right, strip == 0);
        let mut switches = vec![];
        let mut expected = vec![vec![0; 5]];
        for row in 0..5 {
            let start = 12000 + row * 17000;
            switches.push((start, start + 8000, row, column));
            expected.push((1u64 << (8 * row + column)).to_le_bytes()[..5].to_vec());
            expected.push(vec![0; 5]);
        }
        board.switches = Some(switches);
        let b = limited(board, loader, elf, strip);
        assert_eq!(b.rows, expected);
        let edges = b
            .switches
            .unwrap()
            .into_iter()
            .flat_map(|(down, up, _, _)| [down, up]);
        assert_eq!(b.edges.len(), 11);
        for (&sent, t) in b.edges[1..].iter().zip(edges) {
            assert!((3000..6000).contains(&(sent - t)));
        }
    }
}
fn keys_test(loader: &[u8], elf: &[u8], binary: &Path) -> Vec<u8> {
    let image = inspect(elf).unwrap().build(0, 0).unwrap();
    check_seal(loader, &image);
    for right in [false, true] {
        let mut idle = Replay::new(MASK, "", right, true);
        idle.press = None;
        let idle = run(idle, loader, elf, 0, false, 0, false);
        assert!((1..=24).contains(&idle.idle_headers) && idle.longest > 6000);
        for strip in [0, 64] {
            let mut b = Replay::new(MASK, "", right, true);
            b.press = Some(35000);
            b.sleep_case = true;
            let b = run(b, loader, elf, 0, true, strip, false);
            if strip == 0 {
                assert_eq!(b.package, image);
            }
        }
        matrix_sweep(loader, elf, right, 0);
        paired(loader, elf, binary, 0, right, true);
    }
    image
}

fn check_seal(loader: &[u8], image: &[u8]) {
    interrupted_seal(loader, image);
    loader_decision(loader, image, 200000);
    decide(loader, image, 50000, None, true, Some(90_000_000));
}

fn recovery_decisions(loader: &[u8], package: &[u8], wired: &[u8]) {
    interrupted_seal(loader, package);
    interrupted_seal(loader, wired);
    let geometry = version_reply(loader, package, 0x01000000);
    assert_eq!(version_reply(loader, wired, VERSION), geometry);
    assert_eq!(version_reply(loader, &[255; 4096], u32::MAX), geometry);
    let end = wired.iter().rposition(|&b| b != 0).unwrap();
    for damage in
        std::iter::once(None).chain([12, 4096, 4356, 4544, end].map(|i| Some(Damage::Byte(i))))
    {
        decide(loader, wired, 200000, damage, false, None);
    }
    for image in [package, wired] {
        decide(loader, image, 50000, None, true, Some(199999));
        for t in [200000, 90_000_000] {
            for damage in [
                None,
                Some(Damage::Byte(12)),
                Some(Damage::Byte(4096)),
                Some(Damage::Erased),
            ] {
                decide(loader, image, 50000, damage, true, Some(t));
            }
        }
    }
    println!("18 Begin and Finish cases passed");
}

pub fn replay(elf: &Path, keys: &Path, binary: &Path, out: &Path) {
    let elf = &fs::read(elf).unwrap();
    damaged_metadata(elf);
    let loader = &loader_image(&file("ks_bootloader_1.0.0.uf2").unwrap());
    loader_lighting(loader);
    let package = &defy_tools::scanner().unwrap();
    decide(loader, package, 50000, None, true, None);
    loader_decision(loader, package, 199999);
    for damage in [None, Some(Damage::Byte(12)), Some(Damage::Byte(4096))] {
        decide(loader, package, 200000, damage, false, None);
    }
    stock_frames(package);
    stock_strip_power(package);
    stock_brightness(package);
    let mask = handoff(loader, package);
    compare_matrix(mask, loader, elf, package);
    let layout = inspect(elf).unwrap();
    let wired = layout.build(KEY_LED_CURRENT, 0).unwrap();
    let lit = layout.build(KEY_LED_CURRENT, STRIP_LIMIT).unwrap();
    assert_eq!((lit.len(), wired.len()), (16_128, 16_128));
    assert_eq!(lit[28..4545], wired[28..4545]);
    assert_eq!(lit[4546..], wired[4546..]);
    let bright = layout.build(key_current(FULL), FULL).unwrap();
    assert_eq!(bright[28..4544], lit[28..4544]);
    assert_eq!(bright[4546..], lit[4546..]);
    assert_eq!(bright[4544..4546], [255; 2]);
    check_seal(loader, &bright);
    check_seal(loader, &lit);
    recovery_decisions(loader, package, &wired);
    for extra in 1..8 {
        let b = Replay::new(mask | (extra << 2), "", extra & 1 != 0, false);
        let b = run(b, loader, elf, 0, false, 0, false);
        assert_eq!(b.reg[&RESET] & 0x1c, (extra << 2) & 0x18);
    }
    for right in [false, true] {
        let new = || Replay::new(mask, "", right, false);
        let mut idle = new();
        idle.press = None;
        run(idle, loader, elf, 0, false, 0, false);
        let mut switches = new();
        switches.switches = Some(vec![
            (15000, 15500, 0, 0),
            (17500, 31000, 0, 0),
            (23500, 41000, 1, 0),
        ]);
        run(switches, loader, elf, 0, false, 0, false);
        let mut sleep = new();
        sleep.press = Some(35000);
        sleep.sleep_case = true;
        run(sleep, loader, elf, 0, false, 0, false);
    }
    let mut handlers = 0;
    for start in [mask, 0] {
        for right in [false, true] {
            for strip in [0, STRIP_LIMIT, 64, FULL] {
                for command in [false, true] {
                    let b = Replay::new(start, "", right, false);
                    let b = run(b, loader, elf, 0, true, strip, command);
                    if strip == FULL {
                        assert_eq!(b.package, bright);
                    }
                    if strip == STRIP_LIMIT {
                        assert_eq!(b.package, lit);
                    }
                    handlers += b.handler_count;
                }
            }
        }
    }
    let failures = [
        ("watchdog", 1),
        ("crystal", 1),
        ("reference", 2),
        ("reset", 3),
        ("usb_pll", 4),
        ("sys_pll", 4),
        ("system", 5),
        ("tick", 6),
        ("stopped", 6),
        ("io", 7),
        ("spi", 8),
    ];
    for (fault, expected) in failures {
        run(
            Replay::new(mask, fault, false, false),
            loader,
            elf,
            expected,
            false,
            0,
            false,
        );
    }
    assert_eq!(handlers, 32 * 2 * 38);
    println!(
        "32 runtime cases, {handlers} handler entries and {} failures passed",
        failures.len()
    );
    for right in [false, true] {
        recovery(loader, elf, right);
        matrix_sweep(loader, elf, right, STRIP_LIMIT);
        matrix_sweep(loader, elf, right, FULL);
    }
    for strip in [0, STRIP_LIMIT, 64, FULL] {
        for active in [false, true] {
            paired(loader, elf, binary, strip, active, false);
        }
    }
    let keys = keys_test(loader, &fs::read(keys).unwrap(), binary);
    for (name, image) in [
        ("keys", keys),
        ("bright", bright),
        ("strip", lit),
        ("wired", wired),
    ] {
        let path = out.join(format!("defy-{name}-lab.bin"));
        fs::File::create_new(path)
            .unwrap()
            .write_all(&image)
            .unwrap();
    }
}
