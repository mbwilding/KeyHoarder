#![no_std]
#![no_main]

use dygma_neuron_wired::{Controller, FLASH_SIZE, halves};
use embassy_embedded_hal::adapter::{BlockingAsync, YieldingAsync};
use embassy_futures::join::join;
use embassy_rp::{bind_interrupts, peripherals, usb};
use keyboard_settings::Configuration;
use usb_composite::{BusPowered, Events, Usb};

bind_interrupts!(struct Irqs {
    USBCTRL_IRQ => usb::InterruptHandler<peripherals::USB>;
});

#[embassy_executor::main]
async fn main(_spawner: embassy_executor::Spawner) {
    let board = halves::init();
    let (flash, id) = mcu_rp2040::flash::<FLASH_SIZE>(board.flash);
    let mut settings = Configuration::new();
    let controller =
        Controller::boot(YieldingAsync::new(BlockingAsync::new(flash)), &mut settings).await;
    let events = Events::new();
    let mut usb = Usb::with_platform(id, &events, &BusPowered, controller);
    let driver = usb::Driver::new(board.usb, Irqs);
    join(
        halves::run(&events, board.pins),
        usb.run_with(driver, &mut settings),
    )
    .await;
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        cortex_m::asm::wfe();
    }
}
