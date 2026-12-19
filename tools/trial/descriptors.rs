use super::{read, write};
use core::{
    arch::naked_asm,
    ptr::{read_volatile, write_volatile},
};

const CLASS: usize = 0x7de34;
const CAPTURE: &[u8; 93] = include_bytes!("../../fixtures/defy-usb/bootloader-descriptors.bin");

#[unsafe(naked)]
unsafe extern "C" fn header(length: usize) {
    naked_asm!(
        "push.w {{r4-r11,lr}}",
        "sub sp,#28",
        "mov r4,r0",
        "strh.w r4,[sp,#19]",
        "movs r6,#0",
        "mov.w r11,#0",
        "ldr pc,=0x7ae2d"
    )
}

pub fn prepare() {
    write(super::CPACR, 0xf00000);
    unsafe { core::arch::asm!("dsb", "isb") };
    let from = read(0x7caa8) as usize;
    let start = read(0x7caac) as usize;
    let end = read(0x7cab0) as usize;
    assert_eq!((from, start, end), (0x7dec0, 0x20005978, 0x20005a10));
    for addr in (start..end).step_by(4) {
        write(addr, read(from + addr - start));
    }
    write(0x200081e4, CLASS as u32);
    write(read(CLASS) as usize, 0);
    // Return after assembling the header, before accessing USBD.
    assert_eq!(read(0x7ae74), 0xfcb8f7fd);
    write(0x7ae74, 0xe8bdb007);
    write(0x7ae78, 0xbf008ff0);
}

fn generate(length: usize) -> [u8; 93] {
    let mut output = [0u8; 93];
    let device = read(0x7afd0) as usize;
    assert_eq!(device, 0x7dd64);
    for (i, b) in output[..18].iter_mut().enumerate() {
        *b = unsafe { read_volatile((device + i) as *const u8) };
    }
    let callback = read(0x7de58) as usize;
    let context = read(0x7de5c) as usize;
    assert_eq!((callback, context), (0x79f7d, 0x20007cfc));
    let packet: unsafe extern "C" fn(*mut usize, usize, usize) -> u32 =
        unsafe { core::mem::transmute(callback) };
    unsafe { header(length) };
    for chunk in output[18..18 + length].chunks_mut(64) {
        let mut transfer = [0usize; 2];
        unsafe { packet(transfer.as_mut_ptr(), context, 64) };
        let [addr, size] = transfer;
        assert_eq!(size, chunk.len());
        for (i, b) in chunk.iter_mut().enumerate() {
            *b = unsafe { read_volatile((addr + i) as *const u8) };
        }
    }
    output
}

pub fn compare() {
    assert!(generate(9)[..27] == CAPTURE[..27]);
    assert!(generate(75) == *CAPTURE);
    let interval = read(CLASS + 0x20) as *mut u8;
    assert_eq!(interval as usize, 0x200059ed);
    assert_eq!(unsafe { read_volatile(interval) }, CAPTURE[69]);
    let mut changed = *CAPTURE;
    changed[69] += 1;
    unsafe { write_volatile(interval, changed[69]) };
    assert!(generate(75) == changed);
    unsafe { write_volatile(interval, CAPTURE[69]) };
}
