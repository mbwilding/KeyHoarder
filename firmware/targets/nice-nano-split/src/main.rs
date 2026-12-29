#![no_std]
#![no_main]

use core::panic::PanicInfo;
use embassy_executor::Spawner;
use embassy_nrf::gpio::{Input, Level, Output, OutputDrive, Pull};

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    core::hint::black_box(keyboards::VERSION);
    let (matrix, board) = nice_nano_v2::device::init();
    #[cfg(corne_6col)]
    let (rows, columns) = corne::six_columns(matrix);
    #[cfg(not(corne_6col))]
    let (rows, columns) = corne::five_columns(matrix);
    let inputs = rows.map(|pin| Input::new(pin, Pull::Down));
    let columns = columns.map(|pin| Output::new(pin, Level::Low, OutputDrive::Standard));
    nice_nano_split::device::run(inputs, columns, board).await;
}

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    loop {
        cortex_m::asm::wfe();
    }
}
