use super::bluetooth;
use super::{Duration, Link, Local, Packet, Ticker, now};
use crate::Matrix;
use core::cell::RefCell;
use embassy_embedded_hal::adapter::BlockingAsync;
use embassy_futures::join::join3;
use embassy_nrf::{
    Peri, bind_interrupts,
    nvmc::Nvmc,
    peripherals,
    usb::{self, vbus_detect},
};
use embassy_time::with_timeout;
use keyboard_settings::{Configuration, MAX_RECORD, SaveState};
use keyboards::BOARD;
use settings_store::{Found, Layout};
use usb_composite::{BusPowered, Events, Identity, Platform, Usb};

bind_interrupts!(struct Irqs {
    USBD => usb::InterruptHandler<peripherals::USBD>;
    CLOCK_POWER => vbus_detect::InterruptHandler;
});

// Keep clear of the upper flash used by ZMK and the bootloader.
pub(super) const SETTINGS: Layout = Layout {
    base: nice_nano_v2::SETTINGS,
    slot_size: nice_nano_v2::SLOT_SIZE,
};
const _: () = assert!(MAX_RECORD <= SETTINGS.capacity());

struct Controller<F> {
    flash: F,
    current: Option<Found>,
}

impl<F: embedded_storage_async::nor_flash::NorFlash> Controller<F> {
    async fn boot(&mut self, config: &mut Configuration) {
        let mut data = [0; MAX_RECORD];
        config.save_state = match settings_store::load(&mut self.flash, SETTINGS, &mut data).await {
            Ok(Some(found)) => {
                self.current = Some(found);
                match config.model_mut().load_record(&data[..found.len]) {
                    Ok(()) => SaveState::Loaded,
                    Err(_) => SaveState::Failed,
                }
            }
            Ok(None) => SaveState::Ready,
            Err(_) => SaveState::Failed,
        };
    }
}

impl<F: embedded_storage_async::nor_flash::NorFlash> Platform for Controller<F> {
    const SELF_POWERED: bool = false;

    fn identity(&self) -> Identity {
        Identity {
            vendor: BOARD.vendor,
            model: BOARD.model,
            board: "left",
            version: keyboards::VERSION,
            rows: BOARD.rows,
            columns: BOARD.columns,
        }
    }

    async fn enter_loader_from_key(&mut self) {
        nice_nano_v2::device::enter_loader()
    }

    async fn save(&mut self, config: &mut Configuration) -> SaveState {
        let model = config.model();
        let len = model.encode_part(0, &mut []);
        match settings_store::save_with(&mut self.flash, SETTINGS, self.current, len, |at, out| {
            model.encode_part(at, out);
        })
        .await
        {
            Ok(found) => {
                self.current = Some(found);
                SaveState::Saved
            }
            Err(_) => SaveState::Failed,
        }
    }
}

pub(super) async fn run<const N: usize>(
    rf: Peri<'static, peripherals::RADIO>,
    mut link: Link,
    local: &Local,
    usbd: Peri<'static, peripherals::USBD>,
    nvmc: Peri<'static, peripherals::NVMC>,
) {
    let mut settings = Configuration::new();
    let mut controller = Controller {
        flash: BlockingAsync::new(Nvmc::new(nvmc)),
        current: None,
    };
    let id = mcu_nrf52::device_id();
    controller.boot(&mut settings).await;
    embassy_time::Timer::after_millis(25).await;
    if let Some(slot) = bluetooth::start::<N>(local, &mut controller.flash).await {
        settings.set_device_id(id);
        let mut events = Events::new();
        events.load_settings(&mut settings);
        let mut storage = Controller {
            flash: bluetooth::settings_flash(),
            current: controller.current,
        };
        bluetooth::run::<N>(
            rf,
            link,
            local,
            &mut events,
            slot,
            &mut settings,
            &mut storage,
        )
        .await;
    }
    let mut radio = super::radio(rf);
    let vbus = vbus_detect::HardwareVbusDetect::new(Irqs);
    let driver = usb::Driver::new(usbd, Irqs, vbus);
    let events = Events::new();
    let mut usb = Usb::with_platform(id, &events, &BusPowered, controller);
    let matrix = RefCell::new(Matrix::<N>::default());
    let poll = async {
        let mut packet = Packet::new();
        loop {
            if !mcu_nrf52::usb_powered() {
                cortex_m::peripheral::SCB::sys_reset();
            }
            let request = link.poll();
            packet.copy_from_slice(&request);
            if radio.try_send(&mut packet).await.is_err() {
                embassy_time::Timer::after_millis(1).await;
                continue;
            }
            if let Ok(Ok(())) =
                with_timeout(Duration::from_millis(5), radio.receive(&mut packet)).await
                && usize::from(packet.len()) == size_of::<split_radio::link::Reply>()
                && let Ok(reply) = packet[..].try_into()
                && let Some(rows) = link.read(&request, reply)
            {
                matrix.borrow_mut().receive_remote(now(), rows);
            }
        }
    };
    let process = async {
        let mut ticker = Ticker::every(Duration::from_millis(1));
        loop {
            let now = now();
            events.tick(now);
            let rows = matrix.borrow_mut().sample(now, local.rows.get());
            events.set_telemetry(
                matrix
                    .borrow()
                    .telemetry(local.power(true), keyboard_links::Link::Cable),
            );
            events.wired_sample(rows.map(|r| r & 0x3f));
            events.scan_rows(rows, &mut || {});
            #[cfg(feature = "nice-view")]
            local.view.set(nice_view::View::Host(
                events.status(keyboard_links::Host::Usb),
            ));
            if events.keyboard.borrow_mut().take_pairing_request() {
                bluetooth::menu_on_reset();
            }
            if events.online() {
                events
                    .keyboard
                    .borrow_mut()
                    .tick_idle(now, true, |out| events.output(out));
            }
            ticker.next().await;
        }
    };
    join3(process, poll, usb.run_with(driver, &mut settings)).await;
}
