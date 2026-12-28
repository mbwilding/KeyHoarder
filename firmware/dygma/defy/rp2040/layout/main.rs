#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
#[used]
#[unsafe(link_section = ".rodata.release")]
static RELEASE: [u8; keyboards::VERSION.len()] =
    *keyboards::VERSION.as_bytes().first_chunk().unwrap();

#[cfg(all(target_os = "none", not(feature = "shared-spi")))]
#[used]
#[unsafe(link_section = ".rodata.release")]
static WIRED: [u8; 16] = *dygma_protocol::WIRED_SCANNER;

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
#[unsafe(naked)]
#[unsafe(no_mangle)]
unsafe extern "C" fn inspect_layout() -> ! {
    core::arch::naked_asm!(
        "cpsid i",
        "ldr r2, =__bss_start",
        "ldr r3, =__bss_end",
        "movs r0, #0",
        "2:",
        "cmp r2, r3",
        "bhs 3f",
        "stmia r2!, {{r0}}",
        "b 2b",
        "3:",
        "ldr r2, =0x100061c0",
        "ldrb r0, [r2]",
        "ldrb r1, [r2, #1]",
        "ldr r2, ={run}",
        "bx r2",
        run = sym run,
    );
}

#[cfg(feature = "shared-spi")]
include!("monitor.rs");

#[cfg(all(target_os = "none", not(feature = "shared-spi")))]
unsafe extern "C" fn run(current: u8, limit: u8) -> ! {
    let error =
        unsafe { defy_half::Board::run_wired(current, (limit != 0).then_some(limit)) }.unwrap_err();
    halt(error as u32)
}

#[cfg(target_os = "none")]
#[unsafe(naked)]
extern "C" fn halt(_reason: u32) -> ! {
    core::arch::naked_asm!("cpsid i", "2: b 2b");
}

#[cfg(target_os = "none")]
#[unsafe(naked)]
#[unsafe(link_section = ".text.exception")]
extern "C" fn exception() -> ! {
    core::arch::naked_asm!(
        "cpsid i",
        "mrs r0, ipsr",
        "adds r0, #64",
        "b {halt}",
        halt = sym halt,
    );
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    panic_stop()
}

#[cfg(target_os = "none")]
#[unsafe(naked)]
#[unsafe(link_section = ".text.panic_stop")]
extern "C" fn panic_stop() -> ! {
    core::arch::naked_asm!("movs r0, #255", "b {halt}", halt = sym halt);
}

#[cfg(target_os = "none")]
core::arch::global_asm!(
    r#".pushsection .inspection, "", %progbits"#,
    ".word __stack_top, {entry}, {exception}, {exception}",
    ".zero 28",
    ".word {exception}",
    ".zero 8",
    ".rept 34",
    ".word {exception}",
    ".endr",
    ".word {run}, {halt}, {panic_stop}",
    ".popsection",
    entry = sym inspect_layout,
    exception = sym exception,
    run = sym run,
    halt = sym halt,
    panic_stop = sym panic_stop,
);
