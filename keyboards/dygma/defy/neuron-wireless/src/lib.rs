#![no_std]
#![forbid(unsafe_code)]

#[cfg(any(test, all(feature = "n2-reboot", target_arch = "arm")))]
mod bootloader;
mod cdc;
#[cfg(any(not(target_os = "none"), feature = "rf-replay"))]
pub mod connection {
    pub use dygma_connection::*;
    pub mod rf;
}
#[cfg(all(feature = "spi-diagnostics", target_arch = "arm"))]
pub mod diagnostics;
mod ep0;
#[cfg(all(feature = "first-save", target_arch = "arm"))]
mod first_save;
mod lens;
mod reports;
pub mod rf_resources;
#[cfg(any(test, target_arch = "arm"))]
#[cfg(feature = "settings-diagnostics")]
mod settings_pages;
#[cfg(feature = "hid-tracking")]
mod tracked;
#[cfg(feature = "hid-tracking")]
pub use tracked::HidResume;
pub mod vbus;
pub mod wired;

use core::{
    cell::{Cell, RefCell},
    future::poll_fn,
    pin::pin,
};
use dygma_device::defy::usb;
use dygma_split_link::Matrix;
use embassy_futures::{
    join::join,
    select::{Either, select},
    yield_now,
};
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, signal::Signal};
use embassy_usb::{
    Builder, Config, Handler, UsbVersion, class::hid, control::OutResponse, driver::Driver,
};
use focus_protocol::Focus;
use hid_reports::{OutputReport, SystemControl, mouse_report, raw_report};
use keyboard_engine::{
    delivery::Display,
    keyboard::{Keyboard, Output},
};
use reports::{Report, Reports};
use vbus::SessionPower;

const SCAN_RESERVE: usize = 4;
// A macro group can send four keyboard transitions, consumer and mouse.
const MACRO_REPORTS: usize = 6;

pub struct Events {
    #[cfg(any(not(target_os = "none"), feature = "rf-replay"))]
    inputs: RefCell<connection::inputs::Inputs>,
    #[cfg(any(not(target_os = "none"), feature = "rf-replay"))]
    rf: connection::rf::FocusEvents,
    keyscan: Cell<Option<u8>>,
    #[cfg(all(feature = "key-confirm", target_arch = "arm"))]
    boot_key: focus_protocol::boot_key::BootKey,
    telemetry: Cell<dygma_split_link::wired::Telemetry>,
    configured: Cell<bool>,
    suspended: Cell<bool>,
    wake_enabled: Cell<bool>,
    wake: Signal<NoopRawMutex, ()>,
    changed: Signal<NoopRawMutex, ()>,
    invalidate_hid: Signal<NoopRawMutex, ()>,
    keyboard: RefCell<Keyboard>,
    display: RefCell<Display>,
    lens: lens::Lens,
    scanned: [Cell<u16>; dygma_protocol::ROWS],
    overflow: Cell<bool>,
    rescan: Cell<bool>,
    reports: Reports,
    #[cfg(feature = "hid-tracking")]
    tracked: RefCell<tracked::Tracker>,
    #[cfg(feature = "hid-tracking")]
    resume_hid: Signal<NoopRawMutex, ()>,
    leds: Cell<u8>,
    raw: Cell<Option<[u8; 63]>>,
}

impl Default for Events {
    fn default() -> Self {
        Self {
            keyscan: Cell::default(),
            #[cfg(all(feature = "key-confirm", target_arch = "arm"))]
            boot_key: Default::default(),
            #[cfg(any(not(target_os = "none"), feature = "rf-replay"))]
            rf: Default::default(),
            #[cfg(any(not(target_os = "none"), feature = "rf-replay"))]
            inputs: Default::default(),
            telemetry: Cell::default(),
            configured: Cell::new(false),
            suspended: Cell::new(false),
            wake_enabled: Cell::new(false),
            wake: Signal::new(),
            changed: Signal::new(),
            invalidate_hid: Signal::new(),
            keyboard: RefCell::default(),
            display: RefCell::default(),
            lens: lens::Lens::new(),
            scanned: Default::default(),
            overflow: Cell::new(false),
            rescan: Cell::new(true),
            reports: Reports::new(),
            #[cfg(feature = "hid-tracking")]
            tracked: RefCell::default(),
            #[cfg(feature = "hid-tracking")]
            resume_hid: Signal::new(),
            leds: Cell::new(0),
            raw: Cell::new(None),
        }
    }
}
impl Events {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn online(&self) -> bool {
        self.configured.get() && !self.suspended.get()
    }

    pub fn leds(&self) -> u8 {
        self.leds.get()
    }

    pub fn take_raw(&self) -> Option<[u8; 63]> {
        self.raw.take()
    }

    fn change_display(&self) -> core::cell::RefMut<'_, Display> {
        wired::invalidate_polls();
        self.display.borrow_mut()
    }

    fn output(&self, output: Output) {
        let sent = match output {
            Output::Keyboard(data) => {
                #[cfg(feature = "hid-tracking")]
                let Some(data) = self.tracked.borrow_mut().observe(data) else {
                    return;
                };
                self.reports.try_keyboard(data)
            }
            Output::Consumer(data) => self.reports.try_send(Report::new(&data)),
            Output::MacroLens(event) => {
                if event[1] == 2 {
                    self.change_display().layer_changed();
                }
                self.reports
                    .try_send(Report::lens(raw_report(&event).unwrap()))
            }
            Output::Lens(event) => {
                if let [0xaa, 2, _] = event {
                    self.change_display().layer_changed();
                }
                return self.lens.enqueue(event);
            }
            Output::Sleep(requested) => return self.change_display().set_sleep(requested),
            Output::LightingEnabled(enabled) => {
                return self.change_display().set_enabled(enabled);
            }
            Output::Effect(direction) => return self.change_display().step_effect(direction),
        };
        if sent.is_err() {
            self.overflow.set(true);
        }
    }

    fn enable_lighting(&self) {
        self.keyboard
            .borrow_mut()
            .enable_lighting(|out| self.output(out));
        self.rescan.set(true);
    }

    fn release(&self) {
        #[cfg(feature = "hid-tracking")]
        self.tracked.borrow_mut().discard();
        self.cancel_hid();
        self.restore_hid();
    }

    fn cancel_hid(&self) {
        self.invalidate_hid.signal(());
        #[cfg(feature = "hid-tracking")]
        self.resume_hid.signal(());
        self.rescan.set(true);
        self.reports.clear();
    }

    #[cfg(feature = "rearm-recovery")]
    pub fn replay_hid_expiry(
        &self,
        prior: [u8; hid_reports::KEYBOARD_REPORT_BYTES],
        pending: [u8; hid_reports::KEYBOARD_REPORT_BYTES],
    ) {
        if !self.online() || self.invalidate_hid.signaled() {
            return;
        }
        use hid_reports::KEYBOARD_REPORT_ID;
        let mut remaining = prior;
        let mut project = |bytes: &[u8]| {
            if bytes.first() != Some(&KEYBOARD_REPORT_ID) || bytes.len() != prior.len() {
                return false;
            }
            remaining = core::array::from_fn(|i| prior[i] & bytes[i]);
            remaining != prior
        };
        // Bound the search for the first release hidden behind a stale press.
        if !project(&pending) {
            for _ in 0..4 {
                let Some(next) = self.reports.take_queued() else {
                    break;
                };
                if project(next.bytes()) {
                    break;
                }
            }
        }
        self.cancel_hid();
        if remaining != prior && remaining[1..].iter().any(|&byte| byte != 0) {
            self.reports.try_keyboard(remaining).unwrap();
        }
        self.restore_hid();
    }

    fn restore_hid(&self) {
        self.keyboard.borrow_mut().reconnect(|out| self.output(out));
        self.mouse(0, 0, 0, 0, 0);
        self.system(SystemControl::Released);
        self.lens.resync(self.keyboard.borrow().top_layer());
    }

    pub fn tick(&self, now: u32) {
        if !self.online() {
            return;
        }
        let mut keyboard = self.keyboard.borrow_mut();
        // A macro Lens event can also publish a full keyboard group after explicit downs.
        if keyboard.tick_with_macro_ready(now, |hidden_keys| {
            self.lens.is_empty()
                && self.reports.playback_space()
                    >= MACRO_REPORTS + SCAN_RESERVE + usize::from(hidden_keys)
        }) {
            self.rescan.set(true);
        } else if self.reports.playback_space() > 0
            && let Some(data) = keyboard.mouse_report(false)
        {
            let _ = self.reports.try_send(Report::new(&data));
        }
    }

    pub fn scan(&self, matrix: &Matrix) {
        self.scan_rows(matrix.rows(), &mut || {});
    }

    fn scan_rows(&self, rows: [u16; dygma_protocol::ROWS], service: &mut dyn FnMut()) {
        let mut changed = false;
        let mut pressed = false;
        for (saved, &now) in self.scanned.iter().zip(&rows) {
            let old = saved.replace(now);
            changed |= old != now;
            pressed |= now & !old != 0;
        }
        if !self.online() {
            if self.wake_enabled.get() && pressed {
                self.wake.signal(());
            }
            return;
        }
        if !changed && !self.rescan.get() {
            return;
        }
        // Reserve three modifier transitions and one consumer report per scan.
        if !self.reports.scan_space() {
            self.release();
        }
        self.keyboard
            .borrow_mut()
            .scan_rows(rows, service, |out| self.output(out));
        self.change_display()
            .set_layer(self.keyboard.borrow().top_layer());
        self.rescan.set(false);
        if let Some(data) = self.keyboard.borrow_mut().mouse_report(true)
            && self.reports.try_send(Report::new(&data)).is_err()
        {
            self.overflow.set(true);
        }
        if self.overflow.take() {
            self.release();
        }
    }

    pub fn mouse(&self, buttons: u8, x: i8, y: i8, wheel: i8, pan: i8) -> bool {
        self.online()
            && self
                .reports
                .try_send(Report::new(&mouse_report(buttons, x, y, wheel, pan)))
                .is_ok()
    }

    pub fn system(&self, control: SystemControl) -> bool {
        self.online()
            && self
                .reports
                .try_send(Report::new(&control.report()))
                .is_ok()
    }

    pub fn raw(&self, payload: &[u8]) -> bool {
        self.online()
            && raw_report(payload)
                .is_some_and(|data| self.reports.try_send(Report::new(&data)).is_ok())
    }

    fn transition(&self) {
        #[cfg(all(feature = "key-confirm", target_arch = "arm"))]
        self.boot_key.cancel();
        wired::invalidate_polls();
        #[cfg(feature = "hid-tracking")]
        self.tracked.borrow_mut().reset();
        #[cfg(feature = "hid-tracking")]
        self.resume_hid.signal(());
        if self.online() {
            self.release();
        } else {
            self.reports.clear();
        }
        self.changed.signal(());
    }

    pub fn sample_vbus(&self, present: bool) {
        // A pending EP0 packet can prevent Embassy from polling the bus.
        if !present && self.configured.get() {
            self.set_configured(false);
        }
    }

    pub fn set_configured(&self, configured: bool) {
        if !configured {
            self.wake_enabled.set(false);
        }
        self.wake.reset();
        self.configured.set(configured);
        self.suspended.set(false);
        self.leds.set(0);
        self.raw.set(None);
        self.transition();
    }
}

struct Session<'a> {
    events: &'a Events,
    power: &'a dyn SessionPower,
}

impl Handler for Session<'_> {
    fn configured(&mut self, configured: bool) {
        self.events
            .set_configured(configured && self.power.begin_session());
    }

    fn reset(&mut self) {
        self.configured(false);
    }

    fn enabled(&mut self, enabled: bool) {
        if !enabled {
            self.reset();
        }
    }

    fn suspended(&mut self, suspended: bool) {
        self.events.wake.reset();
        if self.events.suspended.replace(suspended) && !suspended {
            self.events.enable_lighting();
        }
        self.events.transition();
    }

    fn remote_wakeup_enabled(&mut self, enabled: bool) {
        self.events
            .wake_enabled
            .set(enabled && self.events.configured.get());
    }
}

struct Outputs<'a>(&'a Events);

impl hid::RequestHandler for Outputs<'_> {
    fn set_report(&mut self, id: hid::ReportId, data: &[u8]) -> OutResponse {
        if !self.0.online() || !matches!(id, hid::ReportId::Out(n) if data.first() == Some(&n)) {
            return OutResponse::Rejected;
        }
        match OutputReport::parse(data) {
            Some(OutputReport::Leds(bits)) => self.0.leds.set(bits),
            Some(OutputReport::Raw(data)) if self.0.raw.get().is_none() => {
                self.0.raw.set(Some(*data))
            }
            _ => return OutResponse::Rejected,
        }
        OutResponse::Accepted
    }
}

fn serial(id: [u32; 2]) -> [u8; 16] {
    let value = u64::from(id[1]) << 32 | u64::from(id[0]);
    core::array::from_fn(|i| b"0123456789ABCDEF"[((value >> (60 - i * 4)) & 15) as usize])
}

#[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
use focus_protocol::image::writer::Input;

#[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
type StoragePoll<'a> = dyn Fn(&mut Input<'_>, &mut core::task::Context<'_>) + 'a;

#[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
pub trait FocusReplay {
    fn split(&mut self) -> (&mut Focus, &StoragePoll<'_>);
    fn focus(&mut self) -> &mut Focus {
        self.split().0
    }
}

#[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
impl<F: Fn(&mut Input<'_>, &mut core::task::Context<'_>)> FocusReplay for (&mut Focus, F) {
    fn split(&mut self) -> (&mut Focus, &StoragePoll<'_>) {
        (self.0, &self.1)
    }
}

#[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
impl FocusReplay for Focus {
    fn split(&mut self) -> (&mut Focus, &StoragePoll<'_>) {
        (self, &|_, _| {})
    }
}

#[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
async fn with_storage<F: Future>(replay: &mut dyn FocusReplay, wait: F) -> F::Output {
    let (focus, poll) = replay.split();
    poll_during(poll, &mut Input::Live(focus), wait).await
}

#[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
async fn poll_during<F: Future>(
    poll: &StoragePoll<'_>,
    input: &mut Input<'_>,
    wait: F,
) -> F::Output {
    let mut wait = pin!(wait);
    poll_fn(|cx| {
        poll(input, cx);
        wait.as_mut().poll(cx)
    })
    .await
}

pub struct Usb<'a> {
    #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
    replay_focus: Option<&'a mut dyn FocusReplay>,
    device_id: [u32; 2],
    pub chip_info: Option<[u32; 5]>,
    #[cfg(feature = "settings-diagnostics")]
    settings_pages: dygma_device::diagnostic_wire::SettingsPages,
    reboot: cdc::Reboot,
    serial: [u8; 16],
    descriptors: [u8; 128],
    bos: [u8; 64],
    buf: [u8; 128],
    bus: Session<'a>,
    control: cdc::Control,
    handler: Outputs<'a>,
    state: hid::State<'a>,
}

impl<'a> Usb<'a> {
    pub fn new(id: [u32; 2], events: &'a Events, power: &'a dyn SessionPower) -> Self {
        Self {
            #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
            replay_focus: None,
            device_id: id,
            chip_info: None,
            #[cfg(feature = "settings-diagnostics")]
            settings_pages: Default::default(),
            reboot: cdc::Reboot::Disabled,
            serial: serial(id),
            descriptors: [0; 128],
            bos: [0; 64],
            buf: [0; 128],
            bus: Session { events, power },
            control: cdc::Control::default(),
            handler: Outputs(events),
            state: hid::State::new(),
        }
    }

    #[cfg(not(target_os = "none"))]
    pub fn enable_replay_reboot(&mut self) {
        self.reboot = cdc::Reboot::Replay;
    }

    #[cfg(all(feature = "n2-reboot", target_arch = "arm"))]
    pub fn enable_n2_reboot(&mut self, flash: embassy_nrf::nvmc::Nvmc<'static>) {
        use embassy_nrf::pac;
        if !pac::WDT.runstatus().read().runstatus() {
            let uicr = core::array::from_fn(|i| pac::UICR.nrffw(i).read());
            if let Some(loader) = bootloader::N2::probe(flash, uicr) {
                self.reboot = cdc::Reboot::N2(loader);
            }
        }
    }

    #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
    pub fn set_replay_focus(&mut self, replay: &'a mut dyn FocusReplay) {
        cdc::apply_settings(replay.focus(), self.bus.events, true);
        self.replay_focus = Some(replay);
    }

    #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
    pub async fn run<D: Driver<'a>>(&'a mut self, driver: D) {
        let mut session = Focus::default();
        let replay = self.replay_focus.take().unwrap_or(&mut session);
        self.run_session(driver, replay).await;
    }

    #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
    pub async fn run_replay<D: Driver<'a>>(&'a mut self, driver: D) {
        let replay = self.replay_focus.take().expect("missing replay session");
        self.run_session(driver, replay).await;
    }

    #[cfg(all(target_os = "none", not(feature = "settings-replay")))]
    pub fn run<D: Driver<'a>>(&'a mut self, driver: D) -> impl Future<Output = ()> {
        self.run_session(driver)
    }

    async fn run_session<D: Driver<'a>>(
        &'a mut self,
        driver: D,
        #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
        replay: &mut dyn FocusReplay,
    ) {
        let Session { events, power } = self.bus;
        #[cfg(all(target_os = "none", not(feature = "settings-replay")))]
        let mut session = Focus::default();
        #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
        let focus = replay.focus();
        #[cfg(all(target_os = "none", not(feature = "settings-replay")))]
        let focus = &mut session;
        #[cfg(all(feature = "first-save", target_arch = "arm"))]
        first_save::boot(focus, &mut self.reboot, self.settings_pages);
        focus.set_device_id(self.device_id);
        focus.chip_info = self.chip_info;
        #[cfg(feature = "settings-diagnostics")]
        {
            focus.settings_pages = self.settings_pages;
        }
        let mut config = Config::new(usb::VENDOR, usb::APPLICATION);
        config.bcd_usb = UsbVersion::Two;
        config.device_release = usb::RELEASE;
        config.manufacturer = Some(usb::MANUFACTURER);
        config.product = Some(usb::PRODUCT);
        config.serial_number = Some(core::str::from_utf8(&self.serial).unwrap());
        config.self_powered = true;
        config.supports_remote_wakeup = true;
        config.max_power = 500;
        let mut builder = Builder::new(
            ep0::Cooperative(driver),
            config,
            &mut self.descriptors,
            &mut self.bos,
            &mut [],
            &mut self.buf,
        );
        builder.handler(&mut self.bus);
        let mut cdc = cdc::build(&mut builder, &mut self.control);
        let mut writer = hid::HidWriter::<_, 64>::new(
            &mut builder,
            &mut self.state,
            hid::Config {
                report_descriptor: usb::REPORT_DESCRIPTOR,
                request_handler: Some(&mut self.handler),
                poll_ms: 1,
                max_packet_size: 64,
                hid_subclass: hid::HidSubclass::No,
                hid_boot_protocol: hid::HidBootProtocol::None,
            },
        );
        let mut device = builder.build();
        let transport = async {
            loop {
                if !events.online() {
                    #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
                    with_storage(replay, events.changed.wait()).await;
                    #[cfg(all(target_os = "none", not(feature = "settings-replay")))]
                    events.changed.wait().await;
                    continue;
                }
                events.changed.reset();
                let send = async {
                    loop {
                        #[cfg(feature = "hid-tracking")]
                        events.wait_for_recovery().await;
                        let report = if let Some(event) = events.lens.interleave(&events.reports) {
                            Report::lens(raw_report(&event).unwrap())
                        } else {
                            match select(events.reports.receive(), events.lens.receive()).await {
                                Either::First(report) => report,
                                Either::Second(event) => Report::lens(raw_report(&event).unwrap()),
                            }
                        };
                        events.invalidate_hid.reset();
                        #[cfg(feature = "hid-tracking")]
                        let report = events.early_release(report.bytes()).unwrap_or(report);
                        #[cfg(feature = "hid-tracking")]
                        if events.defer_press(report.bytes()) {
                            events.wait_for_recovery().await;
                            if events.invalidate_hid.signaled() {
                                continue;
                            }
                        }
                        let sent =
                            select(events.invalidate_hid.wait(), writer.write(report.bytes()))
                                .await;
                        #[cfg(feature = "hid-tracking")]
                        if matches!(sent, Either::Second(Ok(()))) {
                            events.accepted(report.bytes());
                        }
                        match sent {
                            Either::Second(Err(_)) => break,
                            Either::First(()) => {}
                            Either::Second(Ok(())) if report.is_lens() => {
                                events
                                    .lens
                                    .delivered(report.bytes()[1..4].try_into().unwrap());
                            }
                            Either::Second(Ok(())) => events.lens.ordinary_delivered(),
                        }
                        yield_now().await;
                    }
                };
                #[cfg(any(not(target_os = "none"), feature = "settings-replay"))]
                let receive = cdc.run(replay, events, &mut self.reboot);
                #[cfg(all(target_os = "none", not(feature = "settings-replay")))]
                let receive = cdc.run(focus, events, &mut self.reboot);
                select(events.changed.wait(), join(receive, send)).await;
            }
        };
        let check_power = || {
            if power.take_removal() {
                events.sample_vbus(false);
            }
        };
        let mut control = pin!(async {
            loop {
                device.run_until_suspend().await;
                if let Either::Second(()) = select(device.wait_resume(), events.wake.wait()).await {
                    check_power();
                    if events.wake_enabled.get() {
                        let _ = device.remote_wakeup().await;
                    }
                    device.wait_resume().await;
                }
            }
        });
        let bus = poll_fn(|cx| {
            check_power();
            let result = control.as_mut().poll(cx);
            check_power();
            result
        });
        join(bus, transport).await;
    }
}

#[cfg(feature = "registration-replay")]
impl Events {
    pub fn registration_telemetry(&self) -> dygma_split_link::wired::Telemetry {
        self.telemetry.get()
    }
}
