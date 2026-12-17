#![no_std]
#![no_main]

use core::{future::pending, panic::PanicInfo};
use embassy_executor::Spawner;
use embassy_nrf as _;

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    // Defer HAL initialisation until the board's UICR settings are verified.
    pending::<()>().await;
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    loop {
        cortex_m::asm::wfe();
    }
}
