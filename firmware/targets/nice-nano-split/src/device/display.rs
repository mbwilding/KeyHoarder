use super::Local;
use core::cell::Cell;
use embassy_nrf::{
    bind_interrupts,
    gpio::{Level, Output, OutputDrive},
    interrupt::{self, InterruptExt, Priority},
    peripherals,
    spim::{self, BitOrder, Frequency, Spim},
};
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, signal::Signal};
use embassy_time::{Duration, Instant, Timer};
use nice_nano_v2::device::{DisplayPins, ExternalPower};
use nice_view::{DisplayMode, INVERSION_MS, Layout, Screen, View};

pub(super) const MODE: DisplayMode = if cfg!(light_display) {
    DisplayMode::Light
} else {
    DisplayMode::Dark
};

#[derive(Default)]
pub(super) struct Settings {
    pub enabled: Cell<bool>,
    changed: Signal<NoopRawMutex, Layout>,
    #[cfg(feature = "left")]
    pub saved: Cell<Option<Layout>>,
}

impl Settings {
    pub fn apply(&self, layout: Layout) {
        self.enabled.set(layout.enabled);
        self.changed.signal(layout);
    }
}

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

pub(super) async fn run(pins: DisplayPins, external: ExternalPower, local: &Local, paired: bool) {
    let mut power = external.switch();
    let mut bus = Bus::new(pins);
    let mut screen = Screen::new(MODE);
    let interval = Duration::from_millis(INVERSION_MS);
    let startup_until = Instant::now() + Duration::from_millis(700);
    loop {
        let layout = local.screen.changed.wait().await;
        if !layout.enabled {
            continue;
        }
        screen.configure(layout);
        power.set_high();
        Timer::after_millis(50).await;
        let _ = bus.send(screen.clear()).await;
        loop {
            let start = Instant::now();
            if let Some(layout) = local.screen.changed.try_take() {
                if !layout.enabled {
                    let _ = bus.send(screen.clear()).await;
                    power.set_low();
                    break;
                }
                screen.configure(layout);
            }
            let view = if start < startup_until {
                View::Starting
            } else if paired {
                snapshot(local)
            } else {
                View::Unpaired
            };
            if bus
                .send(screen.update(view, start.as_millis()))
                .await
                .is_err()
            {
                screen.transfer_failed();
            }
            Timer::at(start + interval).await;
        }
    }
}

#[cfg(not(feature = "left"))]
pub(super) use right::Right;

#[cfg(not(feature = "left"))]
mod right {
    use super::*;
    use crate::screen_sync::Receiver;
    use embassy_embedded_hal::adapter::BlockingAsync;
    use embassy_nrf::{Peri, nvmc::Nvmc};

    const STORE: settings_store::Layout = settings_store::Layout {
        base: nice_nano_v2::SETTINGS,
        slot_size: 4096,
    };
    const TAG: &[u8; 3] = b"NV1";

    pub(crate) struct Right {
        flash: BlockingAsync<Nvmc<'static>>,
        current: Option<settings_store::Found>,
        receiver: Receiver,
        idle_since: u32,
        retry: Option<u32>,
    }

    impl Right {
        fn layout(data: &[u8]) -> Option<Layout> {
            let mut layout = Layout::decode(data.strip_prefix(TAG)?, true)?;
            layout.upgrade();
            Some(layout)
        }

        pub async fn load(nvmc: Peri<'static, peripherals::NVMC>, local: &Local) -> Self {
            let mut flash = BlockingAsync::new(Nvmc::new(nvmc));
            let mut data = [0; nice_view::LAYOUT_BYTES + 3];
            let current = settings_store::load(&mut flash, STORE, &mut data)
                .await
                .ok()
                .flatten();
            let layout = current
                .and_then(|found| Self::layout(&data[..found.len]))
                .unwrap_or(Layout::factory(true, MODE));
            local.screen.apply(layout);
            Self {
                flash,
                current,
                receiver: Receiver::new(layout),
                idle_since: 0,
                retry: None,
            }
        }

        pub fn reply(
            &mut self,
            link: &mut split_radio::link::Link,
            packet: &[u8],
            local: &Local,
        ) -> Option<[u8; 55]> {
            let old = self.receiver.layout();
            let reply = self.receiver.reply(
                link,
                packet,
                local.rows.get(),
                local.power(mcu_nrf52::usb_powered()),
                local.signal.get().percent(Instant::now().as_millis()),
            )?;
            if old != self.receiver.layout() {
                local.screen.apply(self.receiver.layout());
            }
            Some(reply)
        }

        pub async fn save_when_idle(&mut self, local: &Local) -> bool {
            let now = super::super::now();
            if local.rows.get() != [0; 4] {
                self.idle_since = now;
            }
            let Some(layout) = self.receiver.pending() else {
                return false;
            };
            if now.wrapping_sub(self.idle_since) < 300
                || self
                    .retry
                    .is_some_and(|start| now.wrapping_sub(start) < 10000)
            {
                return true;
            }
            let mut data = [0; nice_view::LAYOUT_BYTES + 3];
            data[..3].copy_from_slice(TAG);
            data[3..].copy_from_slice(&layout.encode());
            if let Ok(found) =
                settings_store::save(&mut self.flash, STORE, self.current, &data).await
            {
                self.current = Some(found);
                self.retry = None;
                self.receiver.committed();
                false
            } else {
                self.retry = Some(now);
                true
            }
        }
    }
}
