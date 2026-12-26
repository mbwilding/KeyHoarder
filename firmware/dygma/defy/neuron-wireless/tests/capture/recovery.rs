#[path = "recovery/paged.rs"]
mod paged;
use super::{Cdc, Lines};
use defy_half_loader::{
    Bus, Error, Image,
    backup::SIZE,
    rescue::{Boundary, KEYS_LEN, Mode, Recovery, Side, WINDOW, client::Plan},
};
use dygma_neuron_wireless::recovery;
use embassy_usb::driver::Event;
use std::{
    cell::Cell,
    future::poll_fn,
    pin::pin,
    task::{Context, Poll, Waker},
};
use usb_sim::MockDriver;

#[derive(Default)]
struct Loader {
    gate: Option<Boundary>,
    rehearsal: Option<usize>,
    bytes: Vec<u8>,
    command: u8,
    at: usize,
    erase: usize,
    writes: usize,
    before: usize,
    after: usize,
    validated: bool,
    corrupt_after: bool,
    finished: bool,
    wrong_id: bool,
    fail: u8,
    cut: Option<(usize, bool)>,
}

impl Loader {
    fn mutate(&mut self, size: usize, data: Option<&[u8]>) -> Result<(), Error> {
        let cut = self.cut.filter(|(n, _)| *n == self.erase + self.writes);
        let size = if matches!(cut, Some((_, true))) {
            size / 2
        } else {
            size
        };
        let target = &mut self.bytes[self.at..self.at + size];
        match data {
            Some(bytes) => target.copy_from_slice(&bytes[..size]),
            None => target.fill(255),
        }
        if cut.is_some() {
            return Err(Error::Transfer);
        }
        Ok(())
    }
}

impl recovery::ScannerBus for Loader {
    fn select_side(&mut self, side: Side) {
        self.rehearsal = None;
        self.gate = Some(Boundary::new(side));
    }

    fn authorise(&mut self, side: Side, span: usize) {
        (self.erase, self.writes) = (0, 0);
        self.rehearsal = Some(span);
        self.gate = Some(Boundary::span(side, span));
    }
}

impl Bus for Loader {
    fn write(&mut self, addr: u8, data: &[u8]) -> Result<(), Error> {
        self.gate.as_mut().unwrap().check(addr, data).unwrap();
        match data.len() {
            1 => {
                self.command = data[0];
                self.finished = self.command == b'F';
            }
            8 => {
                self.at = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize - 0x5000;
                if self.command == b'E' {
                    self.erase += 1;
                    assert!(self.at < self.rehearsal.unwrap_or(WINDOW));
                    self.mutate(4096, None)?;
                }
            }
            256 => {
                assert_eq!(self.command, b'W');
                assert!(self.at < self.rehearsal.unwrap_or(WINDOW));
                assert_eq!(&self.bytes[self.at..self.at + 256], &[255; 256]);
                self.writes += 1;
                self.mutate(256, Some(data))?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    fn read_exact(&mut self, addr: u8, data: &mut [u8]) -> Result<(), Error> {
        self.gate
            .as_ref()
            .unwrap()
            .check_read(addr, data.len())
            .unwrap();
        match self.command {
            b'I' => {
                let version = u32::from_le_bytes(self.bytes[24..28].try_into().unwrap());
                let info = [
                    0x4b534352, 1, 1, version, 0x5000, 0x5000, 0x5100, 0x1fb000, 4096, 256, 1024,
                ];
                for (dst, value) in data.as_chunks_mut::<4>().0.iter_mut().zip(info) {
                    *dst = value.to_le_bytes();
                }
                if self.wrong_id {
                    data[4] ^= 1;
                }
            }
            b'R' => {
                if data.len() == 256 {
                    if self.erase == 0 {
                        self.before += data.len();
                    } else if self.validated {
                        self.after += data.len();
                    }
                }
                data.copy_from_slice(&self.bytes[self.at..self.at + data.len()]);
            }
            b'E' => data[0] = 1,
            b'W' => {
                let crc = settings_store::crc32(&self.bytes[self.at..self.at + 256]);
                data.copy_from_slice(&crc.to_le_bytes());
            }
            b'V' => {
                let program = u32::from_le_bytes(self.bytes[16..20].try_into().unwrap()) as usize;
                let len = (4096 + program).next_multiple_of(256);
                let span = self.rehearsal.unwrap_or(WINDOW);
                assert!([0, len.min(span), span].contains(&(self.writes * 256)));
                Image::parse(&self.bytes[..len]).unwrap();
                self.validated = true;
                if self.corrupt_after {
                    self.bytes[SIZE - 1] ^= 1;
                }
                data[0] = 1;
            }
            _ => unreachable!(),
        }
        if self.command == self.fail {
            data[0] ^= 1;
        }
        Ok(())
    }
}

fn run(loader: &mut Loader, plan: &Plan<'_>) -> Option<Mode> {
    run_on(loader, plan, plan.side())
}

fn run_on(loader: &mut Loader, plan: &Plan<'_>, side: Side) -> Option<Mode> {
    let (outcome, pulses) = transact(loader, Recovery::Half(side), |port| plan.run(port).ok());
    assert_eq!(pulses, if side == plan.side() { 2 } else { 0 });
    outcome
}

fn transact<T>(
    loader: &mut impl recovery::ScannerBus,
    target: Recovery,
    client: impl FnOnce(&mut Cdc<'_>) -> Option<T>,
) -> (Option<T>, usize) {
    simulate(loader, target, None, client)
}

fn simulate<T>(
    loader: &mut impl recovery::ScannerBus,
    target: Recovery,
    catalogue: Option<&[defy_half_loader::paged::Approval]>,
    client: impl FnOnce(&mut Cdc<'_>) -> Option<T>,
) -> (Option<T>, usize) {
    let mut lines = Lines {
        pulses: 0,
        high: true,
        stuck: false,
    };
    let expired = Cell::new(false);
    let sleep = async |ms| {
        if ms > 50 {
            poll_fn(|_| {
                if expired.get() {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            })
            .await
        }
    };
    let driver = MockDriver::default();
    let io = driver.io();
    let outcome;
    {
        let mut buffers = Default::default();
        let mut task = pin!(async {
            if let Some(catalogue) = catalogue {
                let Recovery::Half(side) = target else {
                    panic!()
                };
                recovery::paged::run(
                    &mut buffers,
                    driver,
                    &mut lines,
                    loader,
                    side,
                    catalogue,
                    sleep,
                )
                .await;
            } else {
                recovery::run(&mut buffers, driver, &mut lines, loader, target, sleep).await;
            }
        });
        let mut pump = || {
            for _ in 0..8 {
                if task
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_ready()
                {
                    return true;
                }
            }
            false
        };
        io.set_vbus(true);
        assert!(!pump());
        io.event(Event::Reset);
        io.setup([0, 5, 1, 0, 0, 0, 0, 0], &[]);
        io.setup([0, 9, 1, 0, 0, 0, 0, 0], &[]);
        assert!(!pump());
        assert_eq!(io.control(), Some(Ok(vec![])));
        assert_eq!(io.control(), Some(Ok(vec![])));
        io.limit_in(0x82, 1);
        let mut port = Cdc {
            io: &io,
            pump: &mut pump,
            pending: Vec::new(),
        };
        outcome = client(&mut port);
        if io.pullup() {
            if outcome.is_none() {
                expired.set(true);
            }
            assert!(pump());
        }
        assert!(!io.pullup());
    }
    assert!(lines.high);
    (outcome, lines.pulses)
}

fn install_fixture(bytes: &mut [u8], package: &[u8]) {
    let len = package.len().min(WINDOW);
    bytes[..len].copy_from_slice(&package[..len]);
    bytes[len..WINDOW].fill(255);
}

fn verify_install(loader: &Loader, package: &[u8], stock: &[u8]) {
    assert_eq!((loader.erase, loader.writes), (4, package.len() / 256));
    assert_eq!(&loader.bytes[..package.len()], package);
    assert!(
        loader.bytes[package.len()..WINDOW]
            .iter()
            .all(|&b| b == 255)
    );
    assert_eq!(loader.bytes[WINDOW..], stock[WINDOW..]);
}

fn packages() -> (Vec<u8>, Vec<u8>) {
    let root = std::path::Path::new("../../../..");
    let mut stock = std::fs::read(
        root.join("official/Firmware-release/Defy/Wireless Neuron/2.6.0/keyscanner.bin"),
    )
    .unwrap();
    stock.resize(SIZE, 255);
    let keys = std::fs::read(root.join("target/half/defy-keys-lab.bin")).unwrap();
    (stock, keys)
}

#[test]
#[ignore = "requires the published stock package and the keys lab build"]
fn forced_restore_after_every_interrupted_erase_or_write() {
    let (stock, keys) = packages();
    let restore = Plan::new(Side::Right, &stock, Mode::Stock, None).unwrap();
    let trial = Plan::new(Side::Right, &stock, Mode::Keys, Some(&keys)).unwrap();
    let mut installed = stock.clone();
    installed[..KEYS_LEN].copy_from_slice(&keys);
    installed[KEYS_LEN..WINDOW].fill(255);
    cuts(&stock, &trial, KEYS_LEN, &stock);
    cuts(&installed, &restore, WINDOW, &stock);
}

fn cuts(source: &[u8], plan: &Plan<'_>, len: usize, stock: &[u8]) {
    let restore = Plan::new(plan.side(), stock, Mode::Stock, None).unwrap();
    let count = 4 + len / 256;
    for op in 1..=count {
        for partial in [true, false] {
            let mut loader = Loader {
                bytes: source.to_vec(),
                cut: Some((op, partial)),
                ..Default::default()
            };
            assert_eq!(run(&mut loader, plan), None);
            assert_eq!(loader.erase + loader.writes, op);
            assert!(!loader.finished);
            assert_eq!(loader.bytes[WINDOW..], stock[WINDOW..]);
            let mut restarted = Loader {
                bytes: loader.bytes,
                ..Default::default()
            };
            assert_eq!(run(&mut restarted, &restore), Some(Mode::Stock));
            assert_eq!(restarted.bytes, stock);
        }
    }
}

#[test]
#[ignore = "requires both pinned keys builds in target/half"]
fn keys_updates_in_both_directions_skip_stock_and_recover_after_interruption() {
    let (stock, keys) = packages();
    let previous = std::fs::read("../../../../target/half/defy-keys-verified.bin").unwrap();
    let leds = std::fs::read("../../../../target/half/defy-wired-lab.bin").unwrap();
    let light = Plan::new(Side::Right, &stock, Mode::KeyLeds, Some(&leds)).unwrap();
    let mut loader = Loader {
        bytes: stock.clone(),
        ..Default::default()
    };
    assert_eq!(run(&mut loader, &light), None);
    assert_eq!((loader.erase, loader.writes), (0, 0));
    for at in [8, 4096 + 448, 4096 + 449, leds.len() - 1] {
        let mut changed = leds.clone();
        changed[at] ^= 1;
        assert!(Plan::new(Side::Right, &stock, Mode::KeyLeds, Some(&changed)).is_err());
    }
    let check = Plan::new(Side::Right, &stock, Mode::Check, None).unwrap();
    for (old, new, mode) in [
        (&previous, &keys, Mode::Keys),
        (&keys, &previous, Mode::Previous),
        (&keys, &leds, Mode::KeyLeds),
        (&leds, &keys, Mode::Keys),
    ] {
        assert!(Plan::new(Side::Right, &stock, mode, Some(old)).is_err());
        let update = Plan::new(Side::Right, &stock, mode, Some(new)).unwrap();
        let mut bytes = stock.clone();
        bytes[..WINDOW].fill(255);
        bytes[..old.len()].copy_from_slice(old);
        cuts(&bytes, &update, new.len(), &stock);
        let mut loader = Loader {
            bytes,
            ..Default::default()
        };
        assert_eq!(run(&mut loader, &update), Some(mode));
        verify_install(&loader, new, &stock);
        assert_eq!(run(&mut loader, &check), Some(mode));
        assert_eq!(run(&mut loader, &update), None);
    }
}

#[test]
#[ignore = "requires the published stock package and the keys lab build"]
fn restores_right_even_when_the_installed_crc_matches() {
    let (stock, keys) = packages();
    let check = Plan::new(Side::Right, &stock, Mode::Check, None).unwrap();
    let restore = Plan::new(Side::Right, &stock, Mode::Stock, None).unwrap();
    let trial = Plan::new(Side::Right, &stock, Mode::Keys, Some(&keys)).unwrap();
    let mut candidate = stock.clone();
    candidate[..KEYS_LEN].copy_from_slice(&keys);
    candidate[KEYS_LEN..WINDOW].fill(255);
    let mut broken = stock.clone();
    broken[4356] ^= 1;
    let mut torn = stock.clone();
    torn[24..256].fill(255);
    let mut erased = stock.clone();
    erased[..WINDOW].fill(255);
    for bytes in [
        stock.clone(),
        candidate.clone(),
        broken.clone(),
        torn,
        erased,
    ] {
        let mut loader = Loader {
            bytes,
            ..Default::default()
        };
        assert_eq!(run(&mut loader, &restore), Some(Mode::Stock));
        assert_eq!(
            (loader.erase, loader.writes, loader.finished),
            (4, 64, true)
        );
        assert_eq!(loader.bytes, stock);
    }
    let mut loader = Loader {
        bytes: stock.clone(),
        ..Default::default()
    };
    assert_eq!(run(&mut loader, &trial), Some(Mode::Keys));
    assert_eq!(loader.bytes, candidate);
    assert_eq!((loader.erase, loader.writes), (4, KEYS_LEN / 256));
    for (bytes, mode) in [
        (stock.clone(), Mode::Stock),
        (candidate.clone(), Mode::Keys),
    ] {
        let mut loader = Loader {
            bytes,
            ..Default::default()
        };
        assert_eq!(run(&mut loader, &check), Some(mode));
        assert_eq!((loader.erase, loader.writes), (0, 0));
    }
    let mut outside = stock.clone();
    outside[WINDOW] ^= 1;
    for (bytes, plan, wrong_id) in [
        (candidate.clone(), &trial, false),
        (broken, &trial, false),
        (outside, &restore, false),
        (stock.clone(), &restore, true),
    ] {
        let mut loader = Loader {
            bytes,
            wrong_id,
            ..Default::default()
        };
        assert_eq!(run(&mut loader, plan), None);
        assert_eq!(
            (loader.erase, loader.writes, loader.finished),
            (0, 0, false)
        );
    }
    for fail in *b"EWV" {
        let mut loader = Loader {
            bytes: candidate.clone(),
            fail,
            ..Default::default()
        };
        assert_eq!(run(&mut loader, &restore), None);
        assert!(!loader.finished);
        let mut restarted = Loader {
            bytes: loader.bytes,
            ..Default::default()
        };
        assert_eq!(run(&mut restarted, &restore), Some(Mode::Stock));
        assert_eq!(restarted.bytes, stock);
    }
}

#[test]
fn restart_pulses_once_across_wrap_and_leaves_a_stuck_line_alone() {
    let mut restart = recovery::HalfRestart::default();
    let mut lines = Lines {
        pulses: 0,
        high: true,
        stuck: true,
    };
    assert!(!restart.tick(&mut lines, u32::MAX - 6, true));
    assert!(lines.high);
    lines.stuck = false;
    assert!(restart.tick(&mut lines, u32::MAX - 5, true));
    assert!(!lines.high);
    assert!(!restart.tick(&mut lines, 3, true));
    assert!(!lines.high);
    assert!(!restart.tick(&mut lines, 4, false));
    assert!(lines.high);
    assert!(!restart.tick(&mut lines, 5, false));
    assert_eq!(lines.pulses, 1);
}

#[test]
#[ignore = "requires the pinned stock and key LED packages"]
fn left_recovery_checks_both_directions_and_rejects_crossed_sessions() {
    let (stock, _) = packages();
    let leds = std::fs::read("../../../../target/half/defy-wired-lab.bin").unwrap();
    let install = Plan::new(Side::Left, &stock, Mode::KeyLeds, Some(&leds)).unwrap();
    let restore = Plan::new(Side::Left, &stock, Mode::Stock, None).unwrap();
    let check = Plan::new(Side::Left, &stock, Mode::Check, None).unwrap();
    let right = Plan::new(Side::Right, &stock, Mode::Stock, None).unwrap();
    let mut loader = Loader {
        bytes: stock.clone(),
        ..Default::default()
    };
    assert_eq!(run_on(&mut loader, &install, Side::Right), None);
    assert_eq!(run_on(&mut loader, &right, Side::Left), None);
    assert_eq!(run(&mut loader, &check), Some(Mode::Stock));
    assert_eq!((loader.erase, loader.writes), (0, 0));
    assert_eq!(run(&mut loader, &install), Some(Mode::KeyLeds));
    assert_eq!(run(&mut loader, &check), Some(Mode::KeyLeds));
    assert_eq!(run(&mut loader, &install), None);
    verify_install(&loader, &leds, &stock);
    cuts(&stock, &install, leds.len(), &stock);
    cuts(&loader.bytes, &restore, WINDOW, &stock);
    let mut loader = Loader {
        bytes: loader.bytes,
        ..Default::default()
    };
    assert_eq!(run(&mut loader, &restore), Some(Mode::Stock));
    assert_eq!(loader.bytes, stock);
}

#[test]
#[ignore = "requires the pinned key LED and underglow packages"]
fn underglow_upgrades_and_reverts_only_the_selected_scanner() {
    let (stock, keys) = packages();
    let leds = std::fs::read("../../../../target/half/defy-wired-lab.bin").unwrap();
    let strip = std::fs::read("../../../../target/half/defy-strip-lab.bin").unwrap();
    assert_eq!(leds.len(), Mode::KeyLeds.len_bytes());
    assert_eq!(strip.len(), Mode::Underglow.len_bytes());
    assert_eq!(&leds[28..4545], &strip[28..4545]);
    assert_eq!(&strip[4544..4546], &[12, 4]);
    assert_eq!(&leds[4546..], &strip[4546..]);
    for (side, other) in [(Side::Left, Side::Right), (Side::Right, Side::Left)] {
        let check = Plan::new(side, &stock, Mode::Check, None).unwrap();
        let install = Plan::new(side, &stock, Mode::Underglow, Some(&strip)).unwrap();
        let undo = Plan::new(side, &stock, Mode::KeyLeds, Some(&leds)).unwrap();
        let mut changed = strip.clone();
        changed[4545] += 1;
        assert!(Plan::new(side, &stock, Mode::Underglow, Some(&changed)).is_err());
        let mut loader = Loader {
            bytes: stock.clone(),
            ..Default::default()
        };
        assert_eq!(run(&mut loader, &install), None);
        loader.bytes[..WINDOW].fill(255);
        loader.bytes[..keys.len()].copy_from_slice(&keys);
        assert_eq!(run(&mut loader, &install), None);
        install_fixture(&mut loader.bytes, &leds);
        assert_eq!(run_on(&mut loader, &install, other), None);
        assert_eq!((loader.erase, loader.writes), (0, 0));
        for (plan, expected, mode) in [
            (&install, &strip, Mode::Underglow),
            (&undo, &leds, Mode::KeyLeds),
        ] {
            cuts(&loader.bytes, plan, expected.len(), &stock);
            loader = Loader {
                bytes: loader.bytes,
                ..Default::default()
            };
            assert_eq!(run(&mut loader, plan), Some(mode));
            assert_eq!(run(&mut loader, &check), Some(mode));
            assert_eq!(run(&mut loader, plan), None);
            verify_install(&loader, expected, &stock);
        }
    }
}

#[test]
#[ignore = "requires the first and current lab packages in target/half"]
fn installed_scanners_can_update_but_old_packages_are_never_write_targets() {
    let (stock, _) = packages();
    for (side, first, from, current, to) in [
        (Side::Right, "keys", Mode::Keys, "keys", Mode::Keys),
        (Side::Left, "wired", Mode::KeyLeds, "wired", Mode::KeyLeds),
        (Side::Left, "wired", Mode::KeyLeds, "strip", Mode::Underglow),
        (
            Side::Right,
            "strip",
            Mode::Underglow,
            "strip",
            Mode::Underglow,
        ),
    ] {
        let read = |name: &str, version: &str| {
            std::fs::read(format!("../../../../target/half/defy-{name}-{version}.bin")).unwrap()
        };
        let old = read(first, "first");
        let new = read(current, "lab");
        assert!(Plan::new(side, &stock, from, Some(&old)).is_err());
        let check = Plan::new(side, &stock, Mode::Check, None).unwrap();
        let update = Plan::new(side, &stock, to, Some(&new)).unwrap();
        let mut loader = Loader {
            bytes: stock.clone(),
            ..Default::default()
        };
        loader.bytes[..WINDOW].fill(255);
        loader.bytes[..old.len()].copy_from_slice(&old);
        loader.bytes[20] ^= 1;
        assert_eq!(run(&mut loader, &update), None);
        assert_eq!((loader.erase, loader.writes), (0, 0));
        loader.bytes[20] ^= 1;
        assert_eq!(run(&mut loader, &check), Some(from));
        cuts(&loader.bytes, &update, new.len(), &stock);
        assert_eq!(run(&mut loader, &update), Some(to));
        verify_install(&loader, &new, &stock);
        assert_eq!(run(&mut loader, &update), None);
    }
}

#[test]
#[ignore = "requires the installed strip package and the current lab packages"]
fn stock_levels_require_a_working_strip_and_allow_a_dim_rollback() {
    let (stock, _) = packages();
    let read =
        |name: &str| std::fs::read(format!("../../../../target/half/defy-{name}.bin")).unwrap();
    let installed = read("strip-spi");
    let previous = read("bright-levels");
    let rejoin = read("bright-rejoin");
    let retry = read("bright-retry");
    let timing = read("bright-timing");
    let blend = read("bright-fade");
    let dim = read("strip-lab");
    let bright = read("bright-lab");
    assert_eq!(&bright[4544..4546], &[255, 255]);
    assert_eq!(&bright[28..4544], &dim[28..4544]);
    assert_eq!(&bright[4546..], &dim[4546..]);
    for (side, other) in [(Side::Left, Side::Right), (Side::Right, Side::Left)] {
        let up = Plan::new(side, &stock, Mode::Bright, Some(&bright)).unwrap();
        let down = Plan::new(side, &stock, Mode::Underglow, Some(&dim)).unwrap();
        let check = Plan::new(side, &stock, Mode::Check, None).unwrap();
        for bytes in [
            &dim, &installed, &previous, &rejoin, &retry, &timing, &blend,
        ] {
            assert!(Plan::new(side, &stock, Mode::Bright, Some(bytes)).is_err());
        }
        for index in [8, 4544, 4545, bright.len() - 1] {
            let mut damaged = bright.clone();
            damaged[index] ^= 1;
            assert!(Plan::new(side, &stock, Mode::Bright, Some(&damaged)).is_err());
        }
        for image in [&stock, &read("wired-lab"), &read("strip-first"), &bright] {
            let mut loader = Loader {
                bytes: stock.clone(),
                ..Default::default()
            };
            install_fixture(&mut loader.bytes, image);
            assert_eq!(run(&mut loader, &up), None);
            assert_eq!((loader.erase, loader.writes), (0, 0));
        }
        for (source, plan, expected, mode) in [
            (&installed, &up, &bright, Mode::Bright),
            (&previous, &up, &bright, Mode::Bright),
            (&rejoin, &up, &bright, Mode::Bright),
            (&retry, &up, &bright, Mode::Bright),
            (&timing, &up, &bright, Mode::Bright),
            (&blend, &up, &bright, Mode::Bright),
            (&bright, &down, &dim, Mode::Underglow),
            (&dim, &up, &bright, Mode::Bright),
        ] {
            let mut loader = Loader {
                bytes: stock.clone(),
                ..Default::default()
            };
            install_fixture(&mut loader.bytes, source);
            if [&previous, &rejoin, &retry, &timing, &blend].contains(&source) {
                assert_eq!(run(&mut loader, &check), Some(Mode::Bright));
            }
            assert_eq!(run_on(&mut loader, plan, other), None);
            loader.bytes[4544] ^= 1;
            assert_eq!(run(&mut loader, plan), None);
            loader.bytes[4544] ^= 1;
            assert_eq!((loader.erase, loader.writes), (0, 0));
            cuts(&loader.bytes, plan, expected.len(), &stock);
            assert_eq!(run(&mut loader, plan), Some(mode));
            verify_install(&loader, expected, &stock);
            assert_eq!(run(&mut loader, &check), Some(mode));
        }
    }
}

struct Halves {
    right: Loader,
    left: Loader,
    active: Option<Side>,
}

impl Halves {
    fn selected(&mut self) -> &mut Loader {
        match self.active.unwrap() {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
        }
    }
}

impl Bus for Halves {
    fn write(&mut self, addr: u8, data: &[u8]) -> Result<(), Error> {
        self.selected().write(addr, data)
    }

    fn read_exact(&mut self, addr: u8, data: &mut [u8]) -> Result<(), Error> {
        self.selected().read_exact(addr, data)
    }
}

impl recovery::ScannerBus for Halves {
    fn select_side(&mut self, side: Side) {
        self.active = Some(side);
        self.selected().select_side(side);
        self.selected().writes = 0;
    }

    fn authorise(&mut self, side: Side, span: usize) {
        assert_eq!(self.active, Some(side));
        self.selected().authorise(side, span);
    }
}

fn sealed(pages: usize, fill: u8) -> Vec<u8> {
    let mut program = vec![fill; (pages - 1) * 4096 - 300];
    program[0x100..0x104].copy_from_slice(&0x2004_0000u32.to_le_bytes());
    program[0x104..0x108].copy_from_slice(&0x1000_6201u32.to_le_bytes());
    let mut words = [
        1,
        28,
        0,
        0x6000,
        program.len() as u32,
        settings_store::crc32(&program),
        0x10000,
    ];
    let bytes = |words: [u32; 7]| words.map(u32::to_le_bytes).concat();
    words[2] = settings_store::crc32(&bytes(words));
    let mut image = bytes(words);
    image.resize(4096, 0);
    image.extend(program);
    image.resize(image.len().next_multiple_of(256), 0);
    Image::parse(&image).unwrap();
    image
}

fn holding(image: &[u8]) -> Loader {
    let mut bytes = vec![0x33; SIZE];
    bytes[..image.len()].copy_from_slice(image);
    let end = image.len().next_multiple_of(4096);
    bytes[image.len()..end].fill(255);
    Loader {
        bytes,
        ..Default::default()
    }
}

fn update(pair: &mut Halves, image: &[u8]) -> Result<Vec<(Side, client::Step)>, client::Failure> {
    let mut steps = Vec::new();
    let mut result = Ok(());
    transact(pair, Recovery::Update, |port| {
        result = embassy_futures::block_on(client::run(
            &mut client::Blocking(port),
            image,
            |side, step| steps.push((side, step)),
        ));
        result.is_ok().then_some(())
    });
    result.map(|()| steps)
}

use defy_half_loader::update::client;

#[test]
fn one_update_installs_any_sealed_image_on_both_halves_and_skips_matches() {
    let old = sealed(4, 0x11);
    let new = sealed(13, 0x22);
    for (current, next) in [(&old, &new), (&new, &old)] {
        for same in 0..4 {
            let start = |bit: u8| holding(if same & bit == 0 { current } else { next });
            let mut pair = Halves {
                right: start(1),
                left: start(2),
                active: None,
            };
            let before = [pair.right.bytes.clone(), pair.left.bytes.clone()];
            let steps = update(&mut pair, next).unwrap();
            let span = next.len().next_multiple_of(4096);
            for (half, before, side, bit) in [
                (&pair.right, &before[0], Side::Right, 1),
                (&pair.left, &before[1], Side::Left, 2),
            ] {
                assert!(half.finished);
                assert_eq!(&half.bytes[..next.len()], next.as_slice());
                assert!(half.bytes[next.len()..span].iter().all(|&b| b == 255));
                assert_eq!(half.bytes[span..], before[span..]);
                let matched = same & bit != 0;
                assert_eq!(half.erase, if matched { 0 } else { span / 4096 });
                assert!(steps.contains(&(
                    side,
                    if matched {
                        client::Step::Current
                    } else {
                        client::Step::Updated
                    }
                )));
            }
        }
    }
}

#[test]
fn an_interrupted_half_never_keeps_a_seal_and_a_second_update_repairs_it() {
    let old = sealed(4, 0x11);
    let new = sealed(13, 0x22);
    let changes = new.len() / 256 + 13;
    for side in [Side::Right, Side::Left] {
        for cut in (1..=changes).step_by(7).chain([changes]) {
            for partial in [false, true] {
                let mut pair = Halves {
                    right: holding(&old),
                    left: holding(&old),
                    active: None,
                };
                pair.active = Some(side);
                pair.selected().cut = Some((cut, partial));
                // The cut hits the retry too, as a half that stays broken would.
                let result = update(&mut pair, &new);
                if cut == changes && !partial {
                    // Everything was written before the error, so the retry finds a match.
                    result.unwrap();
                    continue;
                }
                assert_eq!(result.unwrap_err().incomplete, Some(side));
                pair.active = Some(side);
                let broken = pair.selected();
                let sealed = Image::parse(&broken.bytes[..new.len()]).is_ok();
                assert!(!sealed, "{cut} {partial}");
                if side == Side::Right {
                    assert_eq!(pair.left.erase, 0);
                }
                pair.active = Some(side);
                pair.selected().cut = None;
                update(&mut pair, &new).unwrap();
                for half in [&pair.right, &pair.left] {
                    assert_eq!(&half.bytes[..new.len()], new.as_slice());
                }
            }
        }
    }
}

#[test]
fn a_wrong_loader_or_failed_check_stops_the_update() {
    let old = sealed(4, 0x11);
    let new = sealed(13, 0x22);
    for fault in 0..3 {
        let mut pair = Halves {
            right: holding(&old),
            left: holding(&old),
            active: None,
        };
        match fault {
            0 => pair.right.wrong_id = true,
            1 => pair.right.fail = b'V',
            _ => pair.right.fail = b'E',
        }
        let failure = update(&mut pair, &new).unwrap_err();
        assert_eq!(
            failure.incomplete,
            (fault != 0).then_some(Side::Right),
            "{fault}"
        );
        assert_eq!(pair.left.erase, 0);
        if fault == 0 {
            assert_eq!(pair.right.erase, 0);
            assert_eq!(&pair.right.bytes[..old.len()], old.as_slice());
        }
    }
    let mut pair = Halves {
        right: holding(&old),
        left: holding(&old),
        active: None,
    };
    let mut bad = new.clone();
    bad[5000] ^= 1;
    let (result, pulses) = transact(&mut pair, Recovery::Update, |port| {
        embassy_futures::block_on(client::run(&mut client::Blocking(port), &bad, |_, _| {})).ok()
    });
    assert_eq!((result, pulses), (None, 0));
}

#[test]
#[ignore = "requires the published stock package and the website build"]
fn the_website_scanner_replaces_stock_and_stock_replaces_it() {
    let root = std::path::Path::new("../../../..");
    let stock = std::fs::read(
        root.join("official/Firmware-release/Defy/Wireless Neuron/2.6.0/keyscanner.bin"),
    )
    .unwrap();
    let ours =
        std::fs::read(root.join("target/web-firmware/dygma-defy-neuron-wireless-keyscanner.bin"))
            .unwrap();
    let mut pair = Halves {
        right: holding(&stock),
        left: holding(&stock),
        active: None,
    };
    for image in [&ours, &stock, &ours] {
        update(&mut pair, image).unwrap();
        for half in [&pair.right, &pair.left] {
            assert_eq!(&half.bytes[..image.len()], image.as_slice());
        }
    }
}
