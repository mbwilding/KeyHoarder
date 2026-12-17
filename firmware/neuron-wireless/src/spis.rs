use embassy_nrf::{
    Peri, bind_interrupts,
    gpio::OutputDrive,
    interrupt::{self, InterruptExt, Priority},
    peripherals::{P0_00, P0_01, P0_02, P0_03, P0_11, P0_17, P0_20, P1_09, SPI2, TWISPI1},
    spis::{BitOrder, Config, InterruptHandler, MODE_1, Spis},
};
use neuron_wireless::wired::Socket;

bind_interrupts!(struct Irqs {
    TWISPI1 => InterruptHandler<TWISPI1>;
    SPI2 => InterruptHandler<SPI2>;
});

pub struct Bus(Spis<'static>);

fn config() -> Config {
    let mut config = Config::default();
    config.mode = MODE_1;
    config.bit_order = BitOrder::MsbFirst;
    config.orc = 0xff;
    config.def = 0xff;
    config.miso_drive = OutputDrive::Standard;
    config.auto_acquire = true;
    config
}

pub fn one(
    spi: Peri<'static, TWISPI1>,
    cs: Peri<'static, P0_03>,
    sck: Peri<'static, P0_17>,
    miso: Peri<'static, P0_00>,
    mosi: Peri<'static, P0_20>,
) -> Bus {
    interrupt::TWISPI1.set_priority(Priority::P6);
    Bus(Spis::new(spi, Irqs, cs, sck, miso, mosi, config()))
}

pub fn two(
    spi: Peri<'static, SPI2>,
    cs: Peri<'static, P0_02>,
    sck: Peri<'static, P0_01>,
    miso: Peri<'static, P1_09>,
    mosi: Peri<'static, P0_11>,
) -> Bus {
    interrupt::SPI2.set_priority(Priority::P6);
    Bus(Spis::new(spi, Irqs, cs, sck, miso, mosi, config()))
}

impl Socket for Bus {
    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        let (received, _) = self.0.transfer_from_ram(rx, tx).await.ok()?;
        // A short status reply can be clocked past its end during a longer request.
        (!self.0.is_overflow()).then_some(received)
    }
}
