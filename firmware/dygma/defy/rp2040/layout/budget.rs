#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
extern "C" fn inspect_layout() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    inspect_layout()
}

#[cfg(target_os = "none")]
#[used]
#[unsafe(link_section = ".rodata.release")]
static ENTRY: unsafe fn(u8, u8, u32, u32, [u8; 4]) -> ! = measure;

#[cfg(target_os = "none")]
unsafe fn measure(current: u8, strip: u8, quiet: u32, timeout: u32, _address: [u8; 4]) -> ! {
    if unsafe { defy_half::Board::prepare_bench() }.is_ok()
        && let Ok(board) = unsafe { defy_half::Board::initialise_with_underglow(current, strip) }
    {
        #[cfg(feature = "rf-budget")]
        let _ = unsafe {
            board.run_rf(
                _address,
                #[cfg(feature = "mixed-budget")]
                *b"ABCDEF",
                quiet,
                timeout,
            )
        };
        #[cfg(not(feature = "rf-budget"))]
        let _ = unsafe { board.run_monitored(quiet, timeout) };
    }
    inspect_layout()
}
