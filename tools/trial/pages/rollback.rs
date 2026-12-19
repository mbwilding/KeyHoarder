use super::{APP, BASE, PAGE, RF, SOURCE, block, dispatch, read, run, write};
use crate::{EDATA, SDATA, SIDATA};

const RUST_END: usize = SIDATA + EDATA - SDATA;
const STOCK_END: usize = 0x52758;
const TOP: usize = STOCK_END.next_multiple_of(PAGE);
const FLASH: usize = 0x80000;
const STOCK: usize = 0x180000 - RF;
const RUST: usize = 0x280000;
const ORIGINAL: usize = 0x310000;
const BEFORE: usize = 0x380000;
const ACTIVE: usize = BASE + 0xe0;
const ERASES: usize = BASE + 0xe4;
const CEILING: usize = BASE + 0xe8;
pub(super) const PRIOR: &[u8] = include_bytes!(concat!(env!("TRIAL_DIR"), "/prior.bin"));

pub(super) fn seed_prior() {
    if PRIOR.is_empty() {
        return;
    }
    assert_eq!(PRIOR.len(), 98104);
    for (i, word) in PRIOR.as_chunks::<4>().0.iter().enumerate() {
        write(APP + i * 4, u32::from_le_bytes(*word));
    }
    for addr in (APP + PRIOR.len()..0x46000).step_by(4) {
        write(addr, u32::MAX);
    }
}

fn copy(dst: usize, src: usize, len: usize) {
    for i in (0..len).step_by(4) {
        write(dst + i, read(src + i));
    }
}

fn check(start: usize, end: usize, image: usize) {
    for addr in (start..end).step_by(4) {
        assert_eq!(read(addr), read(image + addr));
    }
}

pub fn prepare() {
    assert!(RUST_END.next_multiple_of(PAGE) <= TOP && TOP <= 0x6e000);
    check(RF, APP, STOCK);
    copy(RUST + APP, APP, RUST_END - APP);
    copy(APP, STOCK + APP, STOCK_END - APP);
    for addr in (STOCK_END..TOP).step_by(4) {
        write(addr, u32::MAX);
    }
    copy(ORIGINAL + 4, 4, FLASH - 4);
    write(ACTIVE, 0);
}

pub fn page(addr: usize, index: u32) {
    if read(ACTIVE) == 0 {
        return;
    }
    assert_eq!(addr, APP + index as usize * PAGE);
    assert!(addr + PAGE <= read(CEILING) as usize);
    if index < read(ERASES) {
        for i in (0..PAGE).step_by(4) {
            write(addr + i, u32::MAX);
        }
    }
}

pub fn program(addr: usize, src: usize, words: usize) {
    if read(ACTIVE) == 0 {
        return;
    }
    assert!(addr >= APP && addr + 4 * words <= read(CEILING) as usize);
    for i in (0..4 * words).step_by(4) {
        let word = read(src + i);
        assert_eq!(read(addr + i) & word, word);
        write(addr + i, word);
    }
}

fn verify_crc(image: usize, end: usize) {
    let mut crc = u32::MAX;
    for addr in (APP..end).step_by(4) {
        crc ^= read(image + addr);
        for _ in 0..32 {
            crc = (crc >> 1) ^ ((crc & 1).wrapping_neg() & 0xedb88320);
        }
    }
    for bit in [0, 1] {
        let args = [APP, end - APP, (!crc ^ bit) as usize];
        assert_eq!(dispatch(6, &args), bit);
    }
}

fn transfer(image: usize, end: usize, cut: usize) {
    let ceiling = end.next_multiple_of(PAGE);
    let pages = (ceiling - APP) / PAGE;
    assert!(end + 4 <= ceiling && end % 4 == 0);
    copy(BEFORE + APP, APP, TOP - APP);
    write(CEILING, ceiling as u32);
    write(ERASES, cut.min(pages) as u32);
    run(APP, Some(ceiling - APP), ceiling);
    for start in (APP..end).step_by(PAGE).take(cut.saturating_sub(pages)) {
        let last = (start + PAGE).min(end);
        copy(SOURCE, image + start, last - start);
        block(start, last);
    }
    let written = (APP + cut.saturating_sub(pages).min(pages) * PAGE).min(end);
    let erased = APP + cut.min(pages) * PAGE;
    check(APP, written, image);
    for addr in (written..erased).step_by(4) {
        assert_eq!(read(addr), u32::MAX);
    }
    check(erased, TOP, BEFORE);
    check(TOP, FLASH, ORIGINAL);
    check(4, APP, ORIGINAL);
}

fn complete(image: usize, end: usize) {
    transfer(image, end, usize::MAX);
    if image == STOCK {
        check(APP, TOP, ORIGINAL);
    }
}

fn replay(stream: &[u8], combined: &[u8; 28], image: usize, end: usize) {
    let ceiling = end.next_multiple_of(PAGE);
    write(CEILING, ceiling as u32);
    write(ERASES, u32::MAX);
    super::wire::replay(stream, end);
    super::wire::crc_controls(stream, combined, end);
    check(APP, end, image);
    for addr in (end..ceiling).step_by(4) {
        assert_eq!(read(addr), u32::MAX);
    }
    check(ceiling, FLASH, ORIGINAL);
    check(4, APP, ORIGINAL);
    verify_crc(image, end);
}

pub fn exercise(limit: usize) {
    super::wire::controls(limit, RUST_END, STOCK_END);
    seed_prior();
    write(ACTIVE, 1);
    replay(
        super::wire::RUST,
        include_bytes!(concat!(env!("TRIAL_DIR"), "/application.crc")),
        RUST,
        RUST_END,
    );
    replay(
        super::wire::STOCK,
        include_bytes!(concat!(env!("TRIAL_DIR"), "/stock.crc")),
        STOCK,
        STOCK_END,
    );
    for (image, end) in [(RUST, RUST_END), (STOCK, STOCK_END)] {
        let pages = (end - APP).div_ceil(PAGE);
        for cut in 1..=2 * pages {
            if image == STOCK {
                complete(RUST, RUST_END);
            } else {
                seed_prior();
            }
            transfer(image, end, cut);
            complete(STOCK, STOCK_END);
        }
    }
    write(ACTIVE, 0);
}

pub fn finish() {
    write(ACTIVE, 1);
    complete(RUST, RUST_END);
    verify_crc(RUST, RUST_END);
    write(ACTIVE, 0);
}
