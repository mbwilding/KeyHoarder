#![no_std]
#![no_main]

use core::arch::asm;
#[path = "../../qemu/connection-guest/src/interrupts.rs"]
mod interrupts;

#[unsafe(no_mangle)]
pub extern "C" fn start() -> ! {
    word(0x20000000, 0x1000);
    word(0x20000004, 0x27000);
    word(0xe000ed08, 0);
    interrupts::exercise();
    exit(0)
}
fn word(at: usize, value: u32) {
    unsafe { core::ptr::write_volatile(at as *mut u32, value) }
}
fn exit(status: u32) -> ! {
    let args = [0x20026u32, status];
    unsafe { asm!("bkpt 0xab",in("r0")0x20u32,in("r1")args.as_ptr(),options(noreturn)) }
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    exit(1)
}
pub fn put(at: usize, value: u8) {
    unsafe { core::ptr::write_volatile(at as *mut u8, value) }
}
pub fn get(at: usize) -> u8 {
    unsafe { core::ptr::read_volatile(at as *const u8) }
}
pub fn redirect(addr: usize, target: *const ()) {
    word(addr, 0xf000f8df);
    word(addr + 4, target as u32);
}
pub fn print(text: &[u8]) {
    unsafe { asm!("bkpt 0xab",inout("r0") 4u32=>_,in("r1")text.as_ptr()) }
}
pub fn fail(text: &[u8]) -> ! {
    print(text);
    exit(1)
}
