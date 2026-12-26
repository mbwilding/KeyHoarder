use dygma_half_loader::{Bus, Error, Image, backup, restore, verify_installed};
use dygma_protocol::Side;
use settings_store::crc32;

fn sample() -> Vec<u8> {
    let mut bytes = vec![0; 4608];
    bytes[0] = 1;
    bytes[4] = 28;
    bytes[13] = 0x60;
    bytes[17] = 2;
    bytes[4352..4360].copy_from_slice(&[0, 32, 4, 32, 247, 97, 0, 16]);
    let program = crc32(&bytes[4096..]);
    bytes[20..24].copy_from_slice(&program.to_le_bytes());
    let seal = crc32(&bytes[..28]);
    bytes[8..12].copy_from_slice(&seal.to_le_bytes());
    bytes
}

#[derive(Default)]
struct Loader {
    address: u8,
    command: u8,
    info: [u32; 11],
    flash: Vec<u8>,
    cursor: usize,
    write_offset: usize,
    sealed: bool,
    damage_seal: bool,
    fail: u8,
    read_offset: usize,
    damage: Option<usize>,
    jumped: bool,
    operations: usize,
    cut: Option<(usize, bool)>,
}

impl Loader {
    fn modify(&mut self, at: usize, size: usize, data: Option<&[u8]>) -> Result<(), Error> {
        let stop = self.cut.filter(|&(op, _)| op == self.operations);
        self.operations += 1;
        let n = if matches!(stop, Some((_, true))) {
            size / 2
        } else {
            size
        };
        let dst = &mut self.flash[at..at + n];
        if let Some(src) = data {
            assert!(dst.iter().all(|&b| b == 255));
            dst.copy_from_slice(&src[..n]);
        } else {
            dst.fill(255);
        }
        if stop.is_some() {
            Err(Error::Transfer)
        } else {
            Ok(())
        }
    }

    fn new(address: u8, n: usize) -> Self {
        Self {
            address,
            flash: vec![0; n.next_multiple_of(4096)],
            info: [
                0,
                0,
                0,
                0,
                0x5000,
                0x5000,
                0x6000,
                n.next_multiple_of(4096) as u32,
                4096,
                256,
                256,
            ],
            ..Self::default()
        }
    }
}
impl Bus for Loader {
    fn write(&mut self, address: u8, data: &[u8]) -> Result<(), Error> {
        assert_eq!(address, self.address);
        match data.len() {
            1 => self.command = data[0],
            8 => {
                let at = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize - 0x5000;
                let n = u32::from_le_bytes(data[4..].try_into().unwrap()) as usize;
                match self.command {
                    b'R' if n == 28 => assert_eq!((at, self.cursor), (0, 0)),
                    b'R' => assert_eq!((at, n), (self.read_offset, 256)),
                    b'E' => {
                        assert_eq!(at, self.cursor);
                        assert_eq!((at % 4096, n), (0, 4096));
                        self.modify(at, n, None)?;
                    }
                    b'W' => {
                        assert!(!self.sealed);
                        assert_eq!(n, 256);
                        if at == 0 {
                            assert!(self.cursor >= 4096);
                            assert_eq!(self.read_offset, self.cursor.next_multiple_of(4096));
                        } else {
                            assert_eq!(self.read_offset, 256);
                            assert_eq!(at, self.cursor.max(256));
                        }
                        self.write_offset = at;
                    }
                    _ => panic!(),
                }
            }
            256 => {
                assert_eq!(self.command, b'W');
                self.modify(self.write_offset, 256, Some(data))?;
                if self.write_offset == 0 {
                    self.sealed = true;
                    self.read_offset = 0;
                } else {
                    self.cursor = self.write_offset + 256;
                }
            }
            4 => {
                assert_eq!(self.command, b'J');
                assert_eq!(data, 0x6000u32.to_le_bytes());
                self.jumped = true;
            }
            _ => panic!(),
        }
        Ok(())
    }

    fn read_exact(&mut self, address: u8, data: &mut [u8]) -> Result<(), Error> {
        assert_eq!(address, self.address);
        match self.command {
            b'I' => {
                for (word, buf) in self.info.iter().zip(data.as_chunks_mut::<4>().0.iter_mut()) {
                    buf.copy_from_slice(&word.to_le_bytes());
                }
            }
            b'R' if data.len() == 28 => data.copy_from_slice(&self.flash[..28]),
            b'R' => {
                let region = self.read_offset..self.read_offset + data.len();
                data.copy_from_slice(&self.flash[region.clone()]);
                if let Some(index) = self.damage.filter(|i| region.contains(i)) {
                    data[index - self.read_offset] ^= 1;
                }
                if self.sealed && self.damage_seal {
                    data[0] ^= 1;
                }
                self.read_offset = region.end;
            }
            b'E' => data[0] = 1,
            b'V' => {
                assert!(self.sealed);
                assert_eq!(self.read_offset, 256);
                let length =
                    4096 + u32::from_le_bytes(self.flash[16..20].try_into().unwrap()) as usize;
                data[0] =
                    self.flash
                        .get(..length.next_multiple_of(256))
                        .is_some_and(|bytes| Image::parse(bytes).is_ok()) as u8;
            }
            b'W' => data.copy_from_slice(
                &crc32(&self.flash[self.write_offset..self.write_offset + 256]).to_le_bytes(),
            ),
            _ => panic!(),
        }
        if self.command == self.fail {
            data[0] ^= 1;
        }
        Ok(())
    }
}

const PUBLISHED: [u32; 11] = [
    0x4b534352, 1, 1, 0x01000000, 0x5000, 0x5000, 0x5100, 0x1fb000, 4096, 256, 1024,
];

#[test]
fn published_capacity_includes_the_pairing_sector_but_a_restore_must_exclude_it() {
    let limit = 0x1ff000 - 0x5000;
    let mut bytes = sample();
    bytes.resize(limit + 256, 0);
    bytes[8..12].fill(0);
    let len = (bytes.len() - 4096) as u32;
    bytes[16..20].copy_from_slice(&len.to_le_bytes());
    let program = crc32(&bytes[4096..]);
    bytes[20..24].copy_from_slice(&program.to_le_bytes());
    let seal = crc32(&bytes[..28]);
    bytes[8..12].copy_from_slice(&seal.to_le_bytes());
    let image = Image::parse(&bytes).unwrap();
    let mut loader = Loader::new(0x5a, PUBLISHED[7] as usize);
    loader.info = PUBLISHED;
    loader.flash[limit..].fill(0x5a);
    assert_eq!(restore(&mut loader, Side::Left, &image), Err(Error::Layout));
    assert_eq!(loader.operations, 0);
    let small = sample();
    restore(&mut loader, Side::Left, &Image::parse(&small).unwrap()).unwrap();
    assert!(loader.flash[limit..].iter().all(|&b| b == 0x5a));
}

#[test]
fn alternate_offset_requires_the_exact_published_profile() {
    let bytes = sample();
    let image = Image::parse(&bytes).unwrap();
    for i in (0..3).chain(4..11) {
        let mut loader = Loader::new(0x5a, bytes.len());
        loader.info = PUBLISHED;
        loader.info[i] ^= 1;
        assert_eq!(restore(&mut loader, Side::Left, &image), Err(Error::Layout));
        assert_eq!(loader.operations, 0);
        assert!(!loader.jumped);
    }
}

#[test]
fn program_version_is_not_loader_geometry() {
    let bytes = sample();
    let image = Image::parse(&bytes).unwrap();
    for version in [0u32, 1, 0x01000000, 0x12345678, u32::MAX] {
        let mut loader = Loader::new(0x5b, bytes.len());
        loader.info = PUBLISHED;
        loader.info[3] = version;
        loader.flash[24..28].copy_from_slice(&version.to_le_bytes());
        restore(&mut loader, Side::Right, &image).unwrap();
        assert!(loader.jumped);
    }
}

fn check(bytes: &[u8]) {
    let image = Image::parse(bytes).unwrap();
    for (side, address) in [(Side::Left, 0x5a), (Side::Right, 0x5b)] {
        for published in [false, true] {
            let mut loader = Loader::new(address, bytes.len());
            if published {
                loader.info = PUBLISHED;
            }
            restore(&mut loader, side, &image).unwrap();
            assert!(loader.jumped);
            assert_eq!(&loader.flash[..bytes.len()], bytes);
            assert!(loader.flash[bytes.len()..].iter().all(|&v| v == 255));
        }
    }
}
#[test]
fn both_addresses_and_failure_stops() {
    let bytes = sample();
    check(&bytes);
    let image = Image::parse(&bytes).unwrap();
    for i in 4..11 {
        let mut loader = Loader::new(0x5a, bytes.len());
        loader.info[i] = 0;
        assert_eq!(restore(&mut loader, Side::Left, &image), Err(Error::Layout));
        assert!(loader.flash.iter().all(|&v| v == 0));
    }
    for (cmd, error) in [
        (b'E', Error::Erase),
        (b'W', Error::Write),
        (b'V', Error::Validate),
    ] {
        let mut loader = Loader::new(0x5a, bytes.len());
        loader.fail = cmd;
        assert_eq!(restore(&mut loader, Side::Left, &image), Err(error));
        assert_eq!(loader.command, cmd);
        assert!(!loader.jumped);
    }
}
#[test]
fn damaged_packages_are_rejected() {
    let mut bytes = sample();
    for i in [0, 4, 8, 12, 16, 20, 24, 28, 4096, 4352, 4607] {
        bytes[i] ^= 1;
        assert!(Image::parse(&bytes).is_err());
        bytes[i] ^= 1;
    }
    for n in 0..bytes.len() {
        assert!(Image::parse(&bytes[..n]).is_err());
    }
}
#[test]
#[ignore = "requires DEFY_TEST_DATA/keyscanner.bin"]
fn released_package() {
    let bytes = defy_tools::scanner().unwrap();
    assert_eq!(bytes.len(), 220928);
    check(&bytes);
    let image = Image::parse(&bytes).unwrap();
    for (side, address) in [(Side::Left, 0x5a), (Side::Right, 0x5b)] {
        let mut loader = published(address, bytes.clone());
        verify_installed(&mut loader, side, &image).unwrap();
        assert_eq!(loader.read_offset, bytes.len());
        assert_eq!(loader.flash, bytes);
        assert_eq!(loader.operations, 0);
        assert!(!loader.jumped);
    }
}

#[test]
fn installed_comparison_checks_every_block_and_leaves_the_tail_alone() {
    let bytes = sample();
    let image = Image::parse(&bytes).unwrap();
    let mut flash = bytes.clone();
    flash.resize(8192, 0xa5);
    let mut loader = published(0x5a, flash.clone());
    verify_installed(&mut loader, Side::Left, &image).unwrap();
    assert_eq!(loader.read_offset, bytes.len());
    assert_eq!(loader.flash, flash);
    assert_eq!(loader.command, b'R');
    for index in (255..bytes.len()).step_by(256).chain([0, 27, 28, 4356]) {
        let mut loader = published(0x5a, flash.clone());
        loader.flash[index] ^= 1;
        assert_eq!(
            verify_installed(&mut loader, Side::Left, &image),
            Err(Error::Readback)
        );
        let stop = if index < 28 {
            0
        } else {
            (index + 1).next_multiple_of(256)
        };
        assert_eq!(loader.read_offset, stop);
        assert_eq!(loader.command, b'R');
        assert_eq!(loader.operations, 0);
        assert!(!loader.jumped);
    }
}

#[test]
fn restore_rewrites_torn_headers_even_when_the_program_crc_matches() {
    let bytes = sample();
    let image = Image::parse(&bytes).unwrap();
    for (side, address, written) in [(Side::Right, 0x5b, 23), (Side::Left, 0x5a, 24)] {
        let mut flash = bytes.clone();
        flash.resize(bytes.len().next_multiple_of(4096), 0xff);
        flash[written..256].fill(0xff);
        assert_eq!(flash[20..24] == bytes[20..24], written == 24);
        let mut loader = published(address, flash);
        assert_eq!(
            verify_installed(&mut loader, side, &image),
            Err(Error::Readback)
        );
        assert_eq!(loader.operations, 0);
        restore(&mut loader, side, &image).unwrap();
        assert!(loader.sealed && loader.jumped);
        assert_eq!(&loader.flash[..bytes.len()], bytes);
        assert!(loader.flash[bytes.len()..].iter().all(|&byte| byte == 0xff));
    }
}

#[test]
fn probing_reads_the_seal_without_changing_flash() {
    let mut loader = Loader::new(0x5b, 8192);
    let bytes = sample();
    loader.flash[..bytes.len()].copy_from_slice(&bytes);
    let before = loader.flash.clone();
    let probe = dygma_half_loader::probe(&mut loader, Side::Right).unwrap();
    assert_eq!(probe.installed_seal, bytes[..28]);
    assert_eq!(loader.flash, before);
    assert!(!loader.jumped);
}

fn check_interrupted(loader: &Loader, bytes: &[u8], operations: usize) {
    assert!(!loader.jumped);
    if loader.operations < operations {
        assert_eq!(loader.flash[..256], [255; 256]);
    } else {
        assert_eq!(loader.flash[..28], bytes[..28]);
        assert_eq!(loader.flash[256..bytes.len()], bytes[256..]);
    }
}

fn interruptions(side: Side, address: u8, initial: &[u8], bytes: &[u8]) {
    let image = Image::parse(bytes).unwrap();
    let operations = bytes.len().div_ceil(4096) + bytes.len() / 256;
    for op in 0..operations {
        for torn in [true, false] {
            let mut loader = published(address, initial.to_vec());
            loader.cut = Some((op, torn));
            assert_eq!(restore(&mut loader, side, &image), Err(Error::Transfer));
            assert_eq!(loader.operations, op + 1);
            check_interrupted(&loader, bytes, operations);

            let mut reboot = published(address, loader.flash);
            restore(&mut reboot, side, &image).unwrap();
            assert!(reboot.jumped);
            assert_eq!(reboot.operations, operations);
            assert_eq!(&reboot.flash[..bytes.len()], bytes);
            assert!(reboot.flash[bytes.len()..].iter().all(|&b| b == 255));
        }
    }
}

#[test]
fn restart_after_partial_changes_and_lost_replies() {
    interruptions(Side::Left, 0x5a, &[0x5a; 8192], &sample());
}

#[test]
#[ignore = "requires DEFY_TEST_DATA/keyscanner.bin and a release build"]
fn interrupted_release_restore() {
    let bytes = defy_tools::scanner().unwrap();
    assert_eq!(bytes.len(), 220928);
    interruptions(Side::Left, 0x5a, &vec![0x5a; backup::SIZE], &bytes);
}

fn published(address: u8, flash: Vec<u8>) -> Loader {
    let mut info = PUBLISHED;
    info[3] = u32::from_le_bytes(flash[24..28].try_into().unwrap());
    Loader {
        address,
        info,
        flash,
        ..Loader::default()
    }
}

fn rollback(stock: &[u8], candidate: &[u8]) {
    let new = Image::parse(candidate).unwrap();
    let extent = candidate.len().next_multiple_of(4096);
    let operations = extent / 4096 + candidate.len() / 256;
    assert!(extent < stock.len());
    let captures = std::env::var_os("DEFY_HALF_BACKUPS").map(std::path::PathBuf::from);
    for (side, address, file) in [
        (Side::Left, 0x5a, "left.bin"),
        (Side::Right, 0x5b, "right.bin"),
    ] {
        let original = match &captures {
            Some(dir) => std::fs::read(dir.join(file)).unwrap(),
            None => {
                let mut flash = stock.to_vec();
                flash.resize(backup::SIZE, 255);
                flash
            }
        };
        let old = backup::verify(&original, stock).unwrap();
        for state in 0..=2 * operations {
            let mut loader = published(address, original.clone());
            if state == 2 * operations {
                restore(&mut loader, side, &new).unwrap();
                assert!(loader.jumped);
                assert_eq!(&loader.flash[..candidate.len()], candidate);
                assert!(
                    loader.flash[candidate.len()..extent]
                        .iter()
                        .all(|&b| b == 255)
                );
                if captures.is_some() {
                    interruptions(side, address, &loader.flash, &original[..stock.len()]);
                    println!("{side:?} captured stock restored after each interrupted rollback");
                }
            } else {
                loader.cut = Some((state / 2, state % 2 == 0));
                assert_eq!(restore(&mut loader, side, &new), Err(Error::Transfer));
                assert_eq!(loader.operations, state / 2 + 1);
                check_interrupted(&loader, candidate, operations);
            }
            assert_eq!(loader.flash[extent..], original[extent..]);
            let mut reboot = published(address, loader.flash);
            restore(&mut reboot, side, &old).unwrap();
            assert!(reboot.jumped);
            assert_eq!(reboot.flash, original);
        }
    }
    println!(
        "{} interrupted installs and two complete installs rolled back",
        4 * operations
    );
}

#[test]
#[ignore = "requires DEFY_TEST_DATA/keyscanner.bin, optionally set DEFY_HALF_CANDIDATE to the wired test package"]
fn rollback_to_stock() {
    let stock = defy_tools::scanner().unwrap();
    let candidate = std::env::var_os("DEFY_HALF_CANDIDATE")
        .map_or_else(sample, |path| std::fs::read(path).unwrap());
    rollback(&stock, &candidate);
}

#[test]
fn any_readback_mismatch_stops_before_validation_and_jump() {
    let bytes = sample();
    let image = Image::parse(&bytes).unwrap();
    for damage in [0, 27, 28, 4095, 4096, 4356, 4607, 4608, 8191] {
        let mut loader = Loader::new(0x5a, bytes.len());
        loader.damage = Some(damage);
        assert_eq!(
            restore(&mut loader, Side::Left, &image),
            Err(Error::Readback)
        );
        assert_eq!(loader.command, b'R');
        assert_eq!(loader.flash[..256], [255; 256]);
        assert!(!loader.sealed);
        assert!(!loader.jumped);
    }
    let mut loader = Loader::new(0x5a, bytes.len());
    loader.damage_seal = true;
    assert_eq!(
        restore(&mut loader, Side::Left, &image),
        Err(Error::Readback)
    );
    assert!(loader.sealed);
    assert_eq!(loader.command, b'R');
    assert!(!loader.jumped);
}

#[cfg(all(feature = "host", feature = "rescue"))]
mod paged {
    use super::*;
    use dygma_half_loader::paged::Plan;
    const PAGE: usize = 4096;

    fn candidate(len: usize) -> Vec<u8> {
        let mut data = sample();
        data.resize(len, 0x35);
        data[8..12].fill(0);
        data[16..20].copy_from_slice(&((len - PAGE) as u32).to_le_bytes());
        let crc = crc32(&data[PAGE..]);
        data[20..24].copy_from_slice(&crc.to_le_bytes());
        let crc = crc32(&data[..28]);
        data[8..12].copy_from_slice(&crc.to_le_bytes());
        data
    }

    pub(super) fn send(
        plan: &Plan,
        loader: &mut Loader,
        side: Side,
        data: &[u8],
    ) -> Result<(), Error> {
        let mut tx = plan.begin(loader, side)?;
        for (i, page) in data.chunks(PAGE).enumerate() {
            tx = tx.push(i * PAGE, page)?;
        }
        tx.finish()
    }

    #[test]
    fn malformed_or_missing_pages_never_publish_a_seal() {
        let data = candidate(40704);
        let plan = Plan::from_image(&Image::parse(&data).unwrap()).unwrap();
        for (i, page) in data.chunks(PAGE).enumerate() {
            let mut changed = data.clone();
            changed[i * PAGE + page.len() - 1] ^= 1;
            for input in [
                &changed[..],
                &data[..i * PAGE],
                &data[..i * PAGE + page.len() - 1],
            ] {
                let mut loader = published(0x5a, vec![0; backup::SIZE]);
                assert_eq!(
                    send(&plan, &mut loader, Side::Left, input),
                    Err(Error::Image)
                );
                assert!(!loader.sealed && !loader.jumped);
                assert!(loader.flash[i * PAGE..].iter().all(|&b| b == 0));
            }
        }
        let mut loader = published(0x5a, vec![0; backup::SIZE]);
        assert!(
            plan.begin(&mut loader, Side::Left)
                .unwrap()
                .push(PAGE, &data[PAGE..2 * PAGE])
                .is_err()
        );
        assert_eq!(loader.operations, 0);
        loader.damage = Some(data.len() + 1);
        assert_eq!(
            send(&plan, &mut loader, Side::Left, &data),
            Err(Error::Readback)
        );
        assert!(!loader.sealed && !loader.jumped);
    }

    #[test]
    #[ignore = "requires DEFY_TEST_DATA/keyscanner.bin and a release build"]
    fn interrupted_larger_images_return_to_stock() {
        let stock = defy_tools::scanner().unwrap();
        let mut original = stock.clone();
        original.resize(backup::SIZE, 255);
        let restore = Plan::from_image(&backup::verify(&original, &stock).unwrap()).unwrap();
        let dock = std::env::var_os("DEFY_DOCK_IMAGE").map_or_else(
            || candidate(51_968),
            |path| {
                let data = std::fs::read(path).unwrap();
                assert_eq!(data.len().div_ceil(PAGE), 13);
                data
            },
        );
        let mut installed = original.clone();
        for data in [23_808, 24_064, 24_320, 24_576, 40_960, 49_664]
            .into_iter()
            .map(candidate)
            .chain([dock])
        {
            let len = data.len();
            let plan = Plan::from_image(&Image::parse(&data).unwrap()).unwrap();
            let span = len.next_multiple_of(PAGE);
            let operations = span / PAGE + len / 256;
            for (side, address) in [(Side::Left, 0x5a), (Side::Right, 0x5b)] {
                for cut in 0..=2 * operations {
                    let mut loader = published(address, original.clone());
                    if cut < 2 * operations {
                        loader.cut = Some((cut / 2, cut % 2 == 0));
                        assert_eq!(send(&plan, &mut loader, side, &data), Err(Error::Transfer));
                    } else {
                        send(&plan, &mut loader, side, &data).unwrap();
                        assert_eq!(loader.flash[..len], data);
                        assert!(loader.flash[len..span].iter().all(|&byte| byte == 255));
                        installed.clone_from(&loader.flash);
                        assert!(loader.sealed);
                    }
                    assert!(!loader.jumped);
                    assert_eq!(loader.flash[span..], original[span..]);
                    let mut reboot = published(address, loader.flash);
                    send(&restore, &mut reboot, side, &stock).unwrap();
                    assert_eq!(reboot.flash, original);
                    assert!(reboot.sealed && !reboot.jumped);
                }
                println!(
                    "{side:?} {len} bytes: {} interrupted installs and one full install restored",
                    2 * operations
                );
            }
        }
        let operations = backup::SIZE / PAGE + stock.len() / 256;
        for (side, address) in [(Side::Left, 0x5a), (Side::Right, 0x5b)] {
            for cut in 0..2 * operations {
                let mut loader = published(address, installed.clone());
                loader.cut = Some((cut / 2, cut % 2 == 0));
                assert_eq!(
                    send(&restore, &mut loader, side, &stock),
                    Err(Error::Transfer)
                );
                assert_eq!(loader.operations, cut / 2 + 1);
                assert!(!loader.jumped);
                let mut reboot = published(address, loader.flash);
                send(&restore, &mut reboot, side, &stock).unwrap();
                assert_eq!(reboot.flash, original);
                assert!(reboot.sealed && !reboot.jumped);
            }
            println!(
                "{side:?} recovered {} interrupted stock restores",
                2 * operations
            );
        }
    }
}

#[cfg(all(feature = "host", feature = "rescue"))]
#[test]
#[ignore = "cargo xtask scanner-budget --monitor supplies sealed ARM images"]
fn mixed_scanner_interruptions() {
    use dygma_half_loader::paged::{Approval, PAGE_SIZE};
    use sha2::{Digest, Sha256};
    let work = std::path::PathBuf::from(std::env::var_os("DEFY_SCANNER_WORK").unwrap());
    let read = |name| std::fs::read(work.join(name)).unwrap();
    let stock = read("scanner.stock");
    let mut wired = stock.clone();
    let prefix = read("scanner.wired");
    wired[..prefix.len()].copy_from_slice(&prefix);
    let data = match std::env::var("DEFY_SCANNER_PACKAGE").as_deref() {
        Ok("scanner.dock") => read("scanner.dock"),
        Ok("scanner.mixed-budget") | Err(std::env::VarError::NotPresent) => {
            read("scanner.mixed-budget")
        }
        _ => panic!("unexpected radio package"),
    };
    let digest = |bytes: &[u8]| Sha256::digest(bytes).into();
    let mut catalogue = Vec::new();
    let mut images = Vec::new();
    for bytes in [read("scanner.shared-spi"), data] {
        let mut installed = stock.clone();
        let span = bytes.len().next_multiple_of(PAGE_SIZE);
        installed[..span].fill(255);
        installed[..bytes.len()].copy_from_slice(&bytes);
        let install = Approval::install(
            &Image::parse(&bytes).unwrap(),
            digest(&wired),
            digest(&installed),
            digest(&bytes),
        )
        .unwrap();
        let restore = install.restore(&stock, digest(&stock)).unwrap();
        let mut damaged = wired.clone();
        damaged[span] ^= 1;
        assert!(matches!(
            install.wired_return(&damaged, &installed),
            Err(Error::Image)
        ));
        assert!(matches!(
            install.wired_return(&wired, &damaged),
            Err(Error::Readback)
        ));
        assert!(matches!(
            restore.wired_return(&wired, &installed),
            Err(Error::Image)
        ));
        catalogue.extend([install, restore]);
        images.push(installed);
    }
    for i in [0, 2] {
        catalogue.push(catalogue[i].wired(&wired).unwrap());
    }
    let mut radio_plan = dygma_half_loader::paged::client::preview_from_stock(
        &catalogue[2],
        &catalogue[3],
        &stock,
        &images[1],
    )
    .unwrap();
    let dock = std::env::var("DEFY_SCANNER_PACKAGE").as_deref() == Ok("scanner.dock");
    if dock {
        std::mem::swap(&mut catalogue[2], &mut radio_plan);
    }
    assert!(dygma_half_loader::paged::client::catalogue_matches(
        &catalogue,
        &read("catalogue.sha256")
    ));
    if dock {
        std::mem::swap(&mut catalogue[2], &mut radio_plan);
    }
    assert_eq!(catalogue[0].span(), 6 * PAGE_SIZE);
    for (side, address) in [(Side::Left, 0x5a), (Side::Right, 0x5b)] {
        let send = |plan: &Approval, loader: &mut Loader, bytes: &[u8]| {
            let mut tx = plan.begin(loader, side)?;
            for (index, page) in bytes[..plan.length()].chunks(PAGE_SIZE).enumerate() {
                tx = tx.push(index * PAGE_SIZE, page)?;
            }
            tx.finish()
        };
        for (i, installed) in images.iter().enumerate() {
            let install = &catalogue[i * 2];
            let restore = &catalogue[i * 2 + 1];
            let preview = |source: &[u8], target: &[u8]| {
                dygma_half_loader::paged::client::preview_from_stock(
                    install, restore, source, target,
                )
            };
            let direct = preview(&stock, installed).unwrap();
            assert!(preview(&wired, installed).is_err());
            assert!(preview(&stock, &wired).is_err());
            let audit = |source: &[u8]| {
                let mut check = direct.audit(false);
                for block in source.as_chunks::<256>().0 {
                    check.block(block);
                }
                check.finish()
            };
            assert!(audit(&stock).is_ok());
            assert_eq!(audit(&wired), Err(Error::Readback));
            let span = install.span();
            for (plan, start, target) in [
                (&direct, &stock, installed),
                (install, &wired, installed),
                (&catalogue[i * 2 + 1], installed, &stock),
                (&catalogue[4 + i], installed, &wired),
            ] {
                let cuts = 2 * (plan.span() / PAGE_SIZE + plan.length() / 256);
                for cut in 0..=cuts {
                    let mut loader = published(address, start.clone());
                    if cut != cuts {
                        loader.cut = Some((cut / 2, cut % 2 == 0));
                    }
                    let result = send(plan, &mut loader, target);
                    if cut == cuts {
                        result.unwrap();
                        assert_eq!(&loader.flash, target);
                    } else {
                        assert_eq!(result, Err(Error::Transfer));
                        assert_eq!(loader.operations, cut / 2 + 1);
                    }
                    assert!(!loader.jumped);
                    assert_eq!(loader.flash[span..], stock[span..]);
                    for (wide, expected) in [(&catalogue[5], &wired), (&catalogue[3], &stock)] {
                        let mut audit = wide.audit(false);
                        for block in loader.flash.as_chunks::<256>().0 {
                            audit.block(block);
                        }
                        let changed = audit.finish().unwrap();
                        let last_difference = loader
                            .flash
                            .as_chunks::<PAGE_SIZE>()
                            .0
                            .iter()
                            .zip(expected.as_chunks::<PAGE_SIZE>().0)
                            .rposition(|(actual, wanted)| actual != wanted)
                            .map_or(0, |index| (index + 1) * PAGE_SIZE);
                        assert_eq!(changed, last_difference);
                        if changed == 0 {
                            assert_eq!(&loader.flash, expected);
                            assert!(wide.narrow(&catalogue, changed).is_err());
                            continue;
                        }
                        let selected = wide.narrow(&catalogue, changed).unwrap();
                        let required = if changed <= catalogue[0].span() {
                            catalogue[0].span()
                        } else {
                            wide.span()
                        };
                        assert_eq!(selected.span(), required);
                        assert!(required <= span);
                        let mut retry = published(address, loader.flash.clone());
                        send(selected, &mut retry, expected).unwrap();
                        assert_eq!(&retry.flash, expected);
                        assert!(!retry.jumped);
                    }
                }
                println!(
                    "{side:?} {} pages recovered {cuts} interruptions and one complete transfer",
                    span / PAGE_SIZE
                );
            }
        }
    }
}
