#![no_std]
#![no_main]

use dygma_neuron_wired::{Controller, FLASH_SIZE, halves};
use embassy_embedded_hal::adapter::{BlockingAsync, YieldingAsync};
use embassy_futures::join::join;
use embassy_rp::{
    bind_interrupts,
    flash::Flash,
    gpio::{Input, Pull},
    peripherals, usb,
};
use keyboard_settings::Configuration;
use usb_composite::{BusPowered, Events, Usb};

bind_interrupts!(struct Irqs {
    USBCTRL_IRQ => usb::InterruptHandler<peripherals::USB>;
});

#[embassy_executor::main]
async fn main(_spawner: embassy_executor::Spawner) {
    let p = embassy_rp::init(Default::default());
    let _power_ok = Input::new(p.PIN_1, Pull::Up);
    let mut flash = Flash::<_, _, FLASH_SIZE>::new_blocking(p.FLASH);
    let mut id = [0; 8];
    flash.blocking_unique_id(&mut id).unwrap();
    let id = [
        u32::from_le_bytes(id[..4].try_into().unwrap()),
        u32::from_le_bytes(id[4..].try_into().unwrap()),
    ];
    let mut settings = Configuration::new();
    let controller =
        Controller::boot(YieldingAsync::new(BlockingAsync::new(flash)), &mut settings).await;
    let events = Events::new();
    let mut usb = Usb::with_platform(id, &events, &BusPowered, controller);
    let driver = usb::Driver::new(p.USB, Irqs);
    let pins = halves::Pins {
        spi0: p.SPI0,
        spi1: p.SPI1,
        pin_20: p.PIN_20,
        pin_23: p.PIN_23,
        pin_18: p.PIN_18,
        pin_21: p.PIN_21,
        pin_8: p.PIN_8,
        pin_11: p.PIN_11,
        pin_14: p.PIN_14,
        pin_9: p.PIN_9,
        pin_22: p.PIN_22,
        pin_10: p.PIN_10,
        dma_ch0: p.DMA_CH0,
        dma_ch1: p.DMA_CH1,
        dma_ch2: p.DMA_CH2,
        dma_ch3: p.DMA_CH3,
    };
    join(
        halves::run(&events, pins),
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
