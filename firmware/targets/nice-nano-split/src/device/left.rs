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
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, mutex::Mutex};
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

#[cfg(feature = "nice-view")]
pub(super) async fn unpaired(nvmc: Peri<'static, peripherals::NVMC>, local: &Local) {
    let mut flash = BlockingAsync::new(Nvmc::new(nvmc));
    let mut data = [0; MAX_RECORD];
    let mut layout = settings_store::load(&mut flash, SETTINGS, &mut data)
        .await
        .ok()
        .flatten()
        .and_then(|found| {
            keyboard_settings::Model::decode_record(&data[..found.len])
                .ok()?
                .screens
        })
        .map_or_else(
            || nice_view::Layout::factory(false, super::display::MODE),
            |s| s.layouts[0],
        );
    layout.upgrade();
    local.screen.apply(layout);
}

struct Controller<'a, F> {
    #[cfg(feature = "nice-view")]
    local: &'a Local,
    flash: &'a Mutex<NoopRawMutex, F>,
    current: Option<Found>,
}

impl<F: embedded_storage_async::nor_flash::NorFlash> Controller<'_, F> {
    async fn boot(&mut self, config: &mut Configuration) {
        let mut data = [0; MAX_RECORD];
        config.save_state =
            match settings_store::load(&mut *self.flash.lock().await, SETTINGS, &mut data).await {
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

impl<F: embedded_storage_async::nor_flash::NorFlash> Platform for Controller<'_, F> {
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
        match settings_store::save_with(
            &mut *self.flash.lock().await,
            SETTINGS,
            self.current,
            len,
            |at, out| {
                model.encode_part(at, out);
            },
        )
        .await
        {
            Ok(found) => {
                self.current = Some(found);
                #[cfg(feature = "nice-view")]
                if let Some(screens) = model.screens {
                    self.local.screen.saved.set(Some(screens.layouts[1]));
                }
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
    let flash = Mutex::new(BlockingAsync::new(Nvmc::new(nvmc)));
    let mut controller = Controller {
        #[cfg(feature = "nice-view")]
        local,
        flash: &flash,
        current: None,
    };
    let id = mcu_nrf52::device_id();
    controller.boot(&mut settings).await;
    #[cfg(feature = "nice-view")]
    {
        let screens = settings
            .model_mut()
            .screens
            .get_or_insert(nice_view::Screens::factory(super::display::MODE));
        for layout in &mut screens.layouts {
            layout.upgrade();
        }
        screens.factory_mode = super::display::MODE;
        local.screen.apply(screens.layouts[0]);
        local.screen.saved.set(Some(screens.layouts[1]));
    }
    embassy_time::Timer::after_millis(25).await;
    if let Some(slot) = bluetooth::start::<N>(local, &mut *flash.lock().await).await {
        settings.set_device_id(id);
        let mut events = Events::new();
        events.load_settings(&mut settings);
        let mut storage = Controller {
            #[cfg(feature = "nice-view")]
            local,
            flash: &Mutex::new(bluetooth::settings_flash()),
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
    let mut sync = Poller::new(local);
    let poll = async {
        let mut packet = Packet::new();
        loop {
            if !mcu_nrf52::usb_powered() {
                cortex_m::peripheral::SCB::sys_reset();
            }
            let request = sync.poll(&mut link, local, &events);
            packet.copy_from_slice(request.bytes());
            if radio.try_send(&mut packet).await.is_err() {
                embassy_time::Timer::after_millis(1).await;
                continue;
            }
            if let Ok(Ok(())) =
                with_timeout(Duration::from_millis(5), radio.receive(&mut packet)).await
                && let Some(rows) = sync.read(&link, &request, &packet, &events)
            {
                matrix.borrow_mut().receive_remote(now(), rows);
            }
        }
    };
    let process = async {
        let mut ready = false;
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
            ready |= rows == [0; 4];
            let rows = if ready { rows } else { [0; 4] };
            events.wired_sample(rows.map(|r| r & 0x3f));
            events.scan_rows(rows, &mut || {});
            #[cfg(feature = "nice-view")]
            if local.screen.enabled.get() {
                local.view.set(nice_view::View::Host(
                    events.status(keyboard_links::Host::Usb),
                ));
            }
            let request = events.keyboard.borrow_mut().take_bluetooth();
            if let Some(request) = request {
                bluetooth::from_usb(request.action, &mut *flash.lock().await).await;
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

pub(super) enum Request {
    Keys(split_radio::link::Poll),
    #[cfg(feature = "nice-view")]
    Screen(crate::screen_sync::Request),
}

impl Request {
    pub fn bytes(&self) -> &[u8] {
        match self {
            Self::Keys(poll) => poll,
            #[cfg(feature = "nice-view")]
            Self::Screen(request) => request.bytes(),
        }
    }
}

pub(super) struct Poller {
    #[cfg(feature = "nice-view")]
    sender: crate::screen_sync::Sender,
    #[cfg(feature = "nice-view")]
    live: nice_view::Layout,
    #[cfg(feature = "nice-view")]
    saved: nice_view::Layout,
}

impl Poller {
    pub fn new(_local: &Local) -> Self {
        #[cfg(feature = "nice-view")]
        let saved = _local.screen.saved.take().unwrap();
        Self {
            #[cfg(feature = "nice-view")]
            sender: crate::screen_sync::Sender::new(saved, now()),
            #[cfg(feature = "nice-view")]
            live: saved,
            #[cfg(feature = "nice-view")]
            saved,
        }
    }

    pub fn poll(&mut self, link: &mut Link, _local: &Local, _events: &Events) -> Request {
        #[cfg(feature = "nice-view")]
        {
            if let Some(screens) = _events.take_screens() {
                _local.screen.apply(screens.layouts[0]);
                self.live = screens.layouts[1];
                self.sender.change(self.live, self.saved, now());
            }
            if let Some(layout) = _local.screen.saved.take() {
                self.saved = layout;
                self.sender.change(self.live, self.saved, now());
            }
            if let Some(request) = self.sender.request(link, now()) {
                _events.screen_link.set(self.sender.status);
                return Request::Screen(request);
            }
        }
        Request::Keys(link.poll())
    }

    pub fn read(
        &mut self,
        link: &Link,
        request: &Request,
        reply: &[u8],
        _events: &Events,
    ) -> Option<(split_radio::Rows, split_radio::battery::Battery)> {
        match request {
            Request::Keys(poll) => link.read(poll, reply.try_into().ok()?),
            #[cfg(feature = "nice-view")]
            Request::Screen(request) => {
                let result = self.sender.read(link, now(), request, reply)?;
                _events.screen_link.set(self.sender.status);
                Some(result)
            }
        }
    }
}
