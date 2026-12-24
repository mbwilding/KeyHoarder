#[cfg(target_os = "none")]
unsafe extern "C" fn run(current: u8, limit: u8) -> ! {
    if let Err(error) = unsafe { defy_half::Board::prepare_bench() } {
        halt(error as u32);
    }
    let Ok(board) = (unsafe { defy_half::Board::initialise_with_underglow(current, limit) }) else {
        halt(defy_half::StartupError::Board as u32);
    };
    #[cfg(not(feature = "rf-budget"))]
    let _ = unsafe { board.run_monitored(8, 200) };
    #[cfg(feature = "mixed-budget")]
    let address = unsafe { (0x101f_f000 as *const u32).read_volatile() };
    #[cfg(all(feature = "rf-budget", not(feature = "mixed-budget")))]
    let address = 0x12345678u32;
    #[cfg(all(feature="dock-budget",feature="mixed-budget"))]
    {
        static mut SCANNER: defy_half::dock::Storage=defy_half::dock::Storage::EMPTY;
        let storage = &raw mut SCANNER;
        let _ = unsafe { board.run_rf(&mut *storage, address.to_le_bytes(), 8, 200) };
    }
    #[cfg(all(feature = "rf-budget",not(feature="dock-budget")))]
    let _ = unsafe { board.run_rf(address.to_le_bytes(), 8, 200) };
    halt(defy_half::StartupError::Board as u32)
}
