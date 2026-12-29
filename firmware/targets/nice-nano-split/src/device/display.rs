use super::Local;
use embassy_nrf::{
    bind_interrupts,
    gpio::{Level, Output, OutputDrive},
    interrupt::{self, InterruptExt, Priority},
    peripherals,
    spim::{self, BitOrder, Frequency, Spim},
};
use embassy_time::{Duration, Instant, Timer};
use nice_nano_v2::device::DisplayPins;
use nice_view::{DisplayMode, INVERSION_MS, Screen, View};

bind_interrupts!(struct Irqs {
    TWISPI1 => spim::InterruptHandler<peripherals::TWISPI1>;
});

struct Bus {
    cs: Output<'static>,
    spi: Spim<'static>,
}

impl Bus {
    fn new(pins: DisplayPins) -> Self {
        let cs = Output::new(pins.cs, Level::Low, OutputDrive::Standard);
        let mut config = spim::Config::default();
        config.frequency = Frequency::K500;
        config.mode = spim::MODE_0;
        config.bit_order = BitOrder::LsbFirst;
        interrupt::TWISPI1.set_priority(Priority::P6);
        let spi = Spim::new_txonly(pins.twispi1, Irqs, pins.sck, pins.mosi, config);
        Self { cs, spi }
    }

    async fn send(&mut self, bytes: &[u8]) -> Result<(), spim::Error> {
        self.cs.set_high();
        // At 64 MHz the panel needs at least 6 us of setup and 2 us of hold.
        cortex_m::asm::delay(512);
        let result = self.spi.write_from_ram(bytes).await;
        cortex_m::asm::delay(192);
        self.cs.set_low();
        result
    }
}

#[cfg(feature = "left")]
fn snapshot(local: &Local) -> View {
    local.view.get()
}

#[cfg(not(feature = "left"))]
fn snapshot(local: &Local) -> View {
    let power = local.power(mcu_nrf52::usb_powered());
    View::Right {
        signal_percent: local.signal.get().percent(Instant::now().as_millis()),
        level: power.info(keyboard_links::Link::Radio).level,
        millivolts: power.mv,
        usb: power.usb,
    }
}

pub(super) async fn run(pins: DisplayPins, local: &Local, paired: bool) {
    let mut bus = Bus::new(pins);
    let mut screen = Screen::new(if cfg!(light_display) {
        DisplayMode::Light
    } else {
        DisplayMode::default()
    });
    let interval = Duration::from_millis(INVERSION_MS);
    let mut start = Instant::now();
    let _ = bus.send(screen.clear()).await;
    loop {
        Timer::at(start + interval).await;
        start = Instant::now();
        let view = if paired {
            snapshot(local)
        } else {
            View::Unpaired
        };
        if bus.send(screen.update(view)).await.is_err() {
            screen.transfer_failed();
        }
    }
}
