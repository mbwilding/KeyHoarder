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
        #[cfg(feature = "dock-budget")]
        static mut SCANNER: defy_half::dock::Storage = defy_half::dock::Storage::EMPTY;
        #[cfg(feature = "dock-budget")]
        let storage = &raw mut SCANNER;
        #[cfg(all(feature = "dock-budget", feature = "mixed-budget"))]
        let _ = unsafe { board.run_rf(&mut *storage, _address, quiet, timeout) };
        #[cfg(all(feature = "dock-budget", not(feature = "mixed-budget")))]
        let _ = unsafe { board.run_dock(&mut *storage, _address, quiet, timeout) };
        #[cfg(all(feature = "rf-budget", not(feature = "dock-budget")))]
        let _ = unsafe { board.run_rf(_address, quiet, timeout) };
        #[cfg(not(any(feature = "rf-budget", feature = "dock-budget")))]
        let _ = unsafe { board.run_monitored(quiet, timeout) };
    }
    inspect_layout()
}
