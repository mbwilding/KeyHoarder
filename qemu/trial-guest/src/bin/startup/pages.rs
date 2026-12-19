use super::{APP, RF, read, write};

mod rollback;
mod wire;
pub use wire::identity::exercise as identify;

const BASE: usize = 0x20031000;
const REGION: usize = BASE + 0x400;
const BUSY: usize = BASE + 0x40;
const DRIVER: usize = BASE + 0x60;
const TABLE: usize = 0x7de14;
const SIZE: usize = BASE + 0xa0;
const TIMER: usize = BASE + 0xb0;
const COUNT: usize = BASE + 0xc0;
const BATCHES: usize = BASE + 0xc4;
const LOG: usize = BASE + 0x100;
const PAGE: usize = 4096;

extern "C" fn complete(event: usize) {
    assert_eq!(read(event + 4), 0);
    if read(event) & 255 == 1 {
        let done: unsafe extern "C" fn(usize, u32) = unsafe { core::mem::transmute(0x7757fusize) };
        unsafe { done(BUSY, 1) };
        return;
    }
    let pages = read(event + 16);
    assert!((1..=15).contains(&pages));
    write(BATCHES, read(BATCHES) + 1);
    write(BASE + 20, 0);
    write(BUSY, 0);
}
extern "C" fn record(page: u32) {
    let n = read(COUNT);
    assert!(n < 128);
    rollback::page(page as usize, n);
    write(LOG + 4 * n as usize, page);
    write(COUNT, n + 1);
}

fn dispatch(command: u32, args: &[usize]) -> u32 {
    let callback: unsafe extern "C" fn(usize, u32, *const usize) -> u32 =
        unsafe { core::mem::transmute(0x79c01usize) };
    unsafe { callback(BASE, command, args.as_ptr()) }
}

fn erase(start: usize, length: Option<usize>) -> u32 {
    write(COUNT, 0);
    write(BATCHES, 0);
    let args = [start, length.unwrap_or_default()];
    dispatch(if length.is_some() { 2 } else { 1 }, &args)
}

fn run(start: usize, length: Option<usize>, end: usize) {
    let result = erase(start, length);
    let n = (end - start) / PAGE;
    assert_eq!(result, 0);
    assert_eq!(read(COUNT) as usize, n);
    assert_eq!(read(BATCHES) as usize, n.div_ceil(15));
    for i in 0..n {
        assert_eq!(read(LOG + i * 4) as usize, start + i * PAGE);
    }
}

pub fn exercise() {
    assert_eq!(read(0x78650), 0xb508490a);
    write(0x78650, 0xf000f8df);
    write(0x78654, record as *const () as u32);
    for at in [0x78c30, 0x78d4c] {
        assert_eq!(read(at), 0x40010000);
        write(at, 0x230000);
    }
    write(0x20007b38, 0);
    write(0x20007b44, DRIVER as u32);
    write(BASE + 4, REGION as u32);
    write(BASE + 12, TIMER as u32);
    write(REGION, BUSY as u32);
    write(REGION + 4, 0x1000);
    write(DRIVER, TABLE as u32);
    write(DRIVER + 4, SIZE as u32);
    write(DRIVER + 8, complete as *const () as u32);
    write(DRIVER + 12, 0x1000);
    write(SIZE, PAGE as u32);
    super::descriptors::prepare();
    let historical = PAGE + read(0x7b8e8) as usize;
    assert_eq!(historical, 0x77000);
    setup_writes();
    wire::prepare();
    rollback::prepare();
    for limit in [0x75000, historical] {
        write(REGION + 24, (limit - PAGE) as u32);
        write(REGION + 8, (limit / PAGE - 1) as u32);
        write(DRIVER + 16, (limit - 1) as u32);
        super::descriptors::compare();
        for start in [RF, APP] {
            for last in [super::SIDATA + super::EDATA - super::SDATA, 0x52758] {
                let end = last.next_multiple_of(PAGE);
                run(start, Some(last - start), end);
                run(start, Some(end - start), end);
            }
        }
        run(RF, Some(0x4b000), 0x72000);
        run(RF, None, limit);
        run(limit - PAGE, Some(PAGE), limit);
        assert_eq!(erase(limit - PAGE, Some(PAGE + 1)), 1);
        assert_eq!(read(COUNT), 0);
        assert_eq!(read(BATCHES), 0);
        rollback::exercise(limit);
    }
    writes();
    rollback::finish();
    wire::start_ack();
}

const INPUT: usize = BASE + 0x500;
const WORK: usize = BASE + 0x520;
const SOURCE: usize = BASE + 0x1000;
const NEXT: usize = BASE + 0xd0;
const END: usize = BASE + 0xd4;
const LIMIT: usize = BASE + 0xd8;

extern "C" fn observe(at: usize, src: usize, words: usize) {
    assert_eq!(read(NEXT) as usize, at);
    let len = (read(END) as usize - at).min(128);
    assert_eq!(words * 4, len + 4);
    assert_eq!(read(at + len), read(src + len));
    for offset in (0..len).step_by(4) {
        assert_eq!(read(src + offset), read(SOURCE + at % PAGE + offset));
    }
    rollback::program(at, src, words);
    write(NEXT, (at + len) as u32);
    write(LIMIT, (at + words * 4) as u32);
}

fn queue(at: usize, data: usize, capacity: usize) {
    write(at + 4, data as u32);
    write(at + 8, (capacity + 1) as u32);
    write(at + 16, (capacity as u32) * 0x10001);
}

fn setup_writes() {
    assert_eq!(read(0x78680), 0x4e0eb570);
    write(0x78680, 0xf000f8df);
    write(0x78684, observe as *const () as u32);
    write(SIZE + 4, 4);
    write(BASE + 8, INPUT as u32);
    write(REGION + 12, WORK as u32);
    write(REGION + 16, 128);
    write(REGION + 20, 0x1000);
    write(REGION + 36, BASE as u32);
    write(REGION + 40, 0x77431);
    queue(INPUT, SOURCE, PAGE);
    queue(WORK, BASE + 0x600, 132);
}

fn writes() {
    for i in (0..PAGE).step_by(4) {
        write(SOURCE + i, 0x5aca0000 + i as u32);
    }
    for image_end in [super::SIDATA + super::EDATA - super::SDATA, 0x52758] {
        for start in (RF..image_end).step_by(PAGE) {
            let end = (start + PAGE).min(image_end);
            block(start, end);
        }
    }
}

fn block(start: usize, end: usize) {
    let len = end - start;
    assert_eq!(dispatch(3, &[len]), 0);
    write(INPUT + 12, (len as u32) * 0x10001);
    write(INPUT + 16, ((PAGE - len) as u32) | (PAGE as u32) << 16);
    write(NEXT, start as u32);
    write(END, end as u32);
    assert_eq!(dispatch(5, &[start, len]), 0);
    assert_eq!(read(NEXT) as usize, end);
    assert_eq!(read(LIMIT) as usize, end + 4);
}
