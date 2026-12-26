use super::{APP, BASE, PAGE, RF, SOURCE, block, dispatch, read, run, write};
use crate::{EDATA, SDATA, SIDATA};

const RAW_END: usize = SIDATA + EDATA - SDATA;
/// The flasher pads a page aligned image with one erased word, as `neuron_inspect::elf` does.
const RUST_END: usize = if RAW_END % PAGE == 0 {
    RAW_END + 4
} else {
    RAW_END
};
const STOCK_END: usize = 0x52758;
pub(super) const fn ceiling(end: usize) -> usize {
    if matches!(
        PRIOR.len(),
        179_552 | 179_280 | 179_288 | 179_384 | 179_688 | 178_992 | 175_016
    ) {
        0x5a000
    } else if RUST_END > STOCK_END.next_multiple_of(PAGE) && RUST_END > end {
        RUST_END.next_multiple_of(PAGE)
    } else {
        end.next_multiple_of(PAGE)
    }
}
const TOP: usize = ceiling(STOCK_END);
const FLASH: usize = 0x80000;
const STOCK: usize = 0x180000 - RF;
const PREVIOUS: usize = 0x1d0000 - APP;
const RUST: usize = 0x280000;
const ORIGINAL: usize = 0x310000;
const BEFORE: usize = 0x380000;
const ACTIVE: usize = BASE + 0xe0;
const ERASES: usize = BASE + 0xe4;
const CEILING: usize = BASE + 0xe8;
const STOP: usize = BASE + 0xec;
pub(super) const PRIOR: &[u8] = include_bytes!(concat!(env!("TRIAL_DIR"), "/prior.bin"));
const ROUND_TRIP: bool = matches!(
    PRIOR.len(),
    85_168
        | 99_152
        | 101_784
        | 102_128
        | 102_760
        | 103_024
        | 103_760
        | 105_424
        | 113_104
        | 113_632
        | 137_688
        | 137_464
        | 138_208
        | 138_520
        | 138_440
        | 135_840
        | 136_280
        | 136_904
        | 137_040
        | 137_056
        | 137_344
        | 137_736
        | 144_392
        | 144_568
        | 146_416
        | 146_656
        | 146_752
        | 145_472
        | 143_728
        | 144_048
        | 145_528
        | 145_904
        | 146_208
        | 146_240
        | 146_856
        | 146_472
        | 149_136
        | 149_432
        | 160_152
        | 179_552
        | 179_280
        | 179_288
        | 179_384
        | 179_688
        | 179_064
        | 175_016
        | 178_992
);
const SURVEY: bool = cfg!(feature = "stock-survey");
const _: () = assert!(!SURVEY || PRIOR.is_empty());
const OCCUPIED: bool = SURVEY || ROUND_TRIP || matches!(PRIOR.len(), 99_248 | 84_088);
const RETURN: &[u8] = include_bytes!(concat!(env!("TRIAL_DIR"), "/prior.stream"));
const PRIOR_END: usize = APP + PRIOR.len();

pub(super) fn seed_prior() {
    if PRIOR.is_empty() {
        return;
    }
    assert!(PRIOR.len() == 98_104 || OCCUPIED);
    for (i, word) in PRIOR.as_chunks::<4>().0.iter().enumerate() {
        write(APP + i * 4, u32::from_le_bytes(*word));
    }
    for addr in (APP + PRIOR.len()..(APP + PRIOR.len()).next_multiple_of(PAGE)).step_by(4) {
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
    assert!(
        RUST_END.next_multiple_of(PAGE) <= TOP
            && (TOP == 0x53000
                || (matches!(RUST_END, 0x4a058 | 0x59f08)
                    && PRIOR.len() == 179_552
                    && TOP == 0x5a000)
                || (RUST_END == 0x49a20 && PRIOR.len() == 175_016 && TOP == 0x5a000)
                || (matches!(RUST_END, 0x59b30 | 0x59c50)
                    && PRIOR.len() == 175_016
                    && TOP == 0x5a000)
                || (RUST_END == 0x596c8 && PRIOR.len() == 179_688 && TOP == 0x5a000)
                || (RUST_END == 0x59de8 && PRIOR.len() == 179_384 && TOP == 0x5a000)
                || (matches!(RUST_END, 0x59cb8 | 0x59e58)
                    && PRIOR.len() == 179_288
                    && TOP == 0x5a000)
                || (RUST_END == 0x59c58 && PRIOR.len() == 179_280 && TOP == 0x5a000)
                || (RUST_END == 0x59d60 && PRIOR.len() == 160_152 && TOP == 0x5a000)
                || matches!(RUST_END, 0x54e40 | 0x54f38 | 0x55198 | 0x55cc8 | 0x57958))
            && TOP <= dygma_device::defy::memory::APP_LIMIT as usize
    );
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
    if addr >= read(STOP) as usize {
        return;
    }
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

fn transfer(image: usize, end: usize, erased_pages: usize, written: usize) {
    let ceiling = ceiling(end);
    let erased = APP + erased_pages * PAGE;
    assert!(APP <= written && written <= erased && erased <= ceiling);
    assert!(end + 4 <= ceiling && end % 4 == 0);
    copy(BEFORE + APP, APP, TOP - APP);
    write(CEILING, ceiling as u32);
    write(ERASES, erased_pages as u32);
    write(STOP, written as u32);
    run(APP, Some(ceiling - APP), ceiling);
    for start in (APP..written).step_by(PAGE) {
        let last = (start + PAGE).min(end);
        copy(SOURCE, image + start, last - start);
        block(start, last);
    }
    write(STOP, u32::MAX);
    check(APP, written, image);
    for addr in (written..erased).step_by(4) {
        assert_eq!(read(addr), u32::MAX);
    }
    check(erased, TOP, BEFORE);
    check(TOP, FLASH, ORIGINAL);
    check(4, APP, ORIGINAL);
}

fn complete(image: usize, end: usize) {
    transfer(image, end, (ceiling(end) - APP) / PAGE, end);
    if image == STOCK {
        check(APP, TOP, ORIGINAL);
    }
}

fn replay(stream: &[u8], combined: &[u8; 28], image: usize, end: usize) {
    let ceiling = ceiling(end);
    copy(BEFORE + APP, APP, TOP - APP);
    write(CEILING, ceiling as u32);
    write(ERASES, u32::MAX);
    super::wire::replay(stream, end);
    super::wire::crc_controls(stream, combined, end);
    check(APP, end, image);
    for addr in (end..ceiling).step_by(4) {
        assert_eq!(read(addr), u32::MAX);
    }
    check(ceiling, TOP, BEFORE);
    check(TOP, FLASH, ORIGINAL);
    check(4, APP, ORIGINAL);
    verify_crc(image, end);
}

fn settings(limit: usize, saved: bool) {
    if !OCCUPIED {
        return;
    }
    // Occupied pages get a synthetic pattern; any content must survive install and rollback.
    let protected = dygma_device::defy::memory::APP_LIMIT as usize;
    let limit = if SURVEY
        || matches!(
            PRIOR.len(),
            149_136 | 160_152 | 179_552 | 179_280 | 179_288 | 179_384 | 179_688 | 178_992 | 175_016
        ) {
        0x77000
    } else {
        limit
    };
    for addr in (protected..limit).step_by(4) {
        let offset = addr - protected;
        let word = if saved {
            (offset as u32).wrapping_mul(0x9e37_79b9) ^ 0x5a5a_0000
        } else {
            u32::MAX
        };
        write(addr, word);
        write(ORIGINAL + addr, word);
    }
}

pub fn exercise(limit: usize) {
    super::wire::controls(limit, RUST_END, STOCK_END);
    let capture = !RETURN.is_empty();
    assert_eq!(capture, ROUND_TRIP);
    write(STOP, u32::MAX);
    write(ACTIVE, 1);
    for saved in [false, true] {
        if saved && !capture && !SURVEY {
            continue;
        }
        settings(limit, saved);
        seed_prior();
        if capture {
            copy(PREVIOUS + APP, APP, PRIOR.len());
        }
        replay(
            super::wire::RUST,
            include_bytes!(concat!(env!("TRIAL_DIR"), "/application.crc")),
            RUST,
            RUST_END,
        );
        if capture {
            let crc: &[u8] = include_bytes!(concat!(env!("TRIAL_DIR"), "/prior.crc"));
            replay(RETURN, crc.try_into().unwrap(), PREVIOUS, PRIOR_END);
        }
        replay(
            super::wire::STOCK,
            include_bytes!(concat!(env!("TRIAL_DIR"), "/stock.crc")),
            STOCK,
            STOCK_END,
        );
    }
    let mut recovered = 0;
    for (image, end, stream, saved) in [
        (RUST, RUST_END, super::wire::RUST, false),
        (RUST, RUST_END, super::wire::RUST, true),
        (PREVIOUS, PRIOR_END, RETURN, false),
        (PREVIOUS, PRIOR_END, RETURN, true),
        (STOCK, STOCK_END, super::wire::STOCK, false),
        (STOCK, STOCK_END, super::wire::STOCK, true),
    ] {
        if stream.is_empty() || (saved && (!OCCUPIED || (image == RUST && !capture && !SURVEY))) {
            continue;
        }
        settings(limit, saved);
        let pages = (ceiling(end) - APP) / PAGE;
        let chunk = if OCCUPIED { 128 } else { PAGE };
        let erases = (1..=pages).map(|count| (count, APP));
        let writes = (APP..end)
            .step_by(chunk)
            .map(|start| (pages, (start + chunk).min(end)));
        for (erased, written) in erases.chain(writes) {
            if image != RUST {
                complete(RUST, RUST_END);
            } else {
                seed_prior();
            }
            transfer(image, end, erased, written);
            if OCCUPIED {
                super::wire::check_interrupted(stream, written == end);
                write(CEILING, TOP as u32);
                write(ERASES, u32::MAX);
                super::wire::replay(super::wire::STOCK, STOCK_END);
                check(4, FLASH, ORIGINAL);
                recovered += 1;
            } else {
                complete(STOCK, STOCK_END);
            }
        }
    }
    if OCCUPIED {
        let cuts = |end: usize| (ceiling(end) - APP) / PAGE + (end - APP).div_ceil(128);
        let extra = if capture {
            cuts(RUST_END) + 2 * cuts(PRIOR_END)
        } else if SURVEY {
            cuts(RUST_END)
        } else {
            0
        };
        assert_eq!(recovered, cuts(RUST_END) + 2 * cuts(STOCK_END) + extra);
    }
    write(ACTIVE, 0);
}

pub fn finish() {
    write(ACTIVE, 1);
    complete(RUST, RUST_END);
    verify_crc(RUST, RUST_END);
    write(ACTIVE, 0);
}
