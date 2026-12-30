#![no_std]
#![forbid(unsafe_code)]

#[cfg(any(feature = "ble-replay", test))]
pub mod bluetooth;
mod config;
mod ep0;
mod platform;
mod reports;
#[cfg(feature = "maintenance")]
pub mod service;
#[cfg(feature = "rf-replay")]
mod wireless;
#[cfg(feature = "rf-replay")]
pub use wireless::{Inputs, SideEvents};
#[cfg(feature = "hid-tracking")]
mod tracked;
pub mod vbus;
pub use platform::{BusPowered, Identity, NoPlatform, Platform};
#[cfg(feature = "hid-tracking")]
pub use tracked::HidResume;

use core::{
    cell::{Cell, RefCell},
    future::poll_fn,
    pin::pin,
    sync::atomic::{AtomicBool, Ordering},
};
use embassy_futures::{
    join::join,
    select::{Either, select},
    yield_now,
};
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, signal::Signal};
use embassy_usb::{
    Builder, Config, Handler, UsbVersion, class::hid, control::OutResponse, driver::Driver,
};
use hid_reports::REPORT_MAP;
use hid_reports::{OutputReport, SystemControl, mouse_report};
use keyboard_engine::{
    delivery::Display,
    keyboard::{Keyboard, Output},
};
use keyboard_settings::Configuration;
use keyboards::BOARD;
use reports::{Report, Reports};

pub const BLE_CONFIG: bool = cfg!(feature = "ble-config");

pub trait SessionPower {
    fn begin_session(&self) -> bool;
    fn take_removal(&self) -> bool;
}

// Split links cache idle hints per socket. A display or session change forces a fresh poll.
static IDLE: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];

pub fn invalidate_polls() {
    for idle in &IDLE {
        idle.store(false, Ordering::Relaxed);
    }
}

pub fn idle(index: usize) -> bool {
    IDLE[index].load(Ordering::Relaxed)
}

pub fn set_idle(index: usize, idle: bool) {
    IDLE[index].store(idle, Ordering::Relaxed);
}

const SCAN_RESERVE: usize = 4;
// A macro group can send four keyboard transitions, consumer and mouse.
const MACRO_REPORTS: usize = 6;

#[cfg(has_battery)]
#[derive(Clone, Copy)]
enum Watch {
    Battery,
    Telemetry,
}

pub struct Events {
    #[cfg(feature = "maintenance")]
    pub maintenance: Maintenance,
    #[cfg(feature = "rf-replay")]
    pub inputs: RefCell<Inputs>,
    #[cfg(feature = "rf-replay")]
    pub wireless: SideEvents,
    pub keyscan: Cell<Option<u8>>,
    #[cfg(has_battery)]
    battery_saving: Cell<Option<u8>>,
    #[cfg(feature = "key-confirm")]
    pub boot_key: keyboard_settings::boot_key::BootKey,
    telemetry: Cell<keyboard_links::Telemetry>,
    #[cfg(has_battery)]
    watching: Cell<Option<Watch>>,
    #[cfg(has_battery)]
    telemetry_changed: Cell<bool>,
    #[cfg(all(has_battery, feature = "voltage"))]
    voltage_changed: Cell<bool>,
    local_controls: Cell<bool>,
    configured: Cell<bool>,
    suspended: Cell<bool>,
    wake_enabled: Cell<bool>,
    wake: Signal<NoopRawMutex, ()>,
    changed: Signal<NoopRawMutex, ()>,
    invalidate_hid: Signal<NoopRawMutex, ()>,
    #[cfg(feature = "screens")]
    screens: Cell<Option<keyboard_settings::Screens>>,
    #[cfg(feature = "screens")]
    pub screen_host: Cell<Option<(u8, Option<i8>)>>,
    #[cfg(feature = "screens")]
    pub screen_link: Cell<(Option<u8>, bool)>,
    #[cfg(feature = "screens")]
    screens_changed: Cell<bool>,
    #[cfg(feature = "layer-names")]
    layer_names: RefCell<keyboard_settings::LayerNames>,
    pub keyboard: RefCell<Keyboard>,
    pub display: RefCell<Display>,
    #[cfg(feature = "loader-key")]
    wired_sample: Cell<[u16; keyboard_engine::geometry::ROWS]>,
    #[cfg(feature = "loader-key")]
    wired_presses: [Cell<u16>; keyboard_engine::geometry::ROWS],
    #[cfg(feature = "loader-key")]
    loader_requested: Cell<bool>,
    scanned: [Cell<u16>; keyboard_engine::geometry::ROWS],
    overflow: Cell<bool>,
    pub rescan: Cell<bool>,
    reports: Reports,
    #[cfg(feature = "hid-tracking")]
    tracked: RefCell<tracked::Tracker>,
    #[cfg(feature = "hid-tracking")]
    resume_hid: Signal<NoopRawMutex, ()>,
    leds: Cell<u8>,
    layer_events: RefCell<heapless::Deque<u8, 8>>,
    config_wake: Signal<NoopRawMutex, ()>,
    watching_keys: Cell<bool>,
    overlay: Cell<Option<(bool, bool)>>,
    keys_changed: Cell<bool>,
}

impl Default for Events {
    fn default() -> Self {
        Self {
            #[cfg(feature = "maintenance")]
            maintenance: Maintenance::default(),
            keyscan: Cell::default(),
            #[cfg(has_battery)]
            battery_saving: Cell::default(),
            #[cfg(feature = "key-confirm")]
            boot_key: Default::default(),
            #[cfg(feature = "rf-replay")]
            wireless: Default::default(),
            #[cfg(feature = "rf-replay")]
            inputs: Default::default(),
            telemetry: Cell::default(),
            #[cfg(has_battery)]
            watching: Cell::default(),
            #[cfg(has_battery)]
            telemetry_changed: Cell::default(),
            #[cfg(all(has_battery, feature = "voltage"))]
            voltage_changed: Cell::default(),
            local_controls: Cell::new(false),
            configured: Cell::new(false),
            suspended: Cell::new(false),
            wake_enabled: Cell::new(false),
            wake: Signal::new(),
            changed: Signal::new(),
            invalidate_hid: Signal::new(),
            #[cfg(feature = "screens")]
            screens: Cell::new(None),
            #[cfg(feature = "screens")]
            screen_host: Cell::new(None),
            #[cfg(feature = "screens")]
            screen_link: Cell::new((None, false)),
            #[cfg(feature = "screens")]
            screens_changed: Cell::new(false),
            #[cfg(feature = "layer-names")]
            layer_names: RefCell::default(),
            keyboard: RefCell::default(),
            display: RefCell::default(),
            #[cfg(feature = "loader-key")]
            wired_sample: Cell::default(),
            #[cfg(feature = "loader-key")]
            wired_presses: Default::default(),
            #[cfg(feature = "loader-key")]
            loader_requested: Cell::default(),
            scanned: Default::default(),
            overflow: Cell::new(false),
            rescan: Cell::new(true),
            reports: Reports::new(),
            #[cfg(feature = "hid-tracking")]
            tracked: RefCell::default(),
            #[cfg(feature = "hid-tracking")]
            resume_hid: Signal::new(),
            leds: Cell::new(0),
            layer_events: RefCell::default(),
            config_wake: Signal::new(),
            watching_keys: Cell::new(false),
            overlay: Cell::new(None),
            keys_changed: Cell::new(false),
        }
    }
}
#[cfg(feature = "screens")]
impl Events {
    pub fn take_screens(&self) -> Option<keyboard_settings::Screens> {
        if self.screens_changed.replace(false) {
            self.screens.get()
        } else {
            None
        }
    }
}

impl Events {
    #[cfg(feature = "ble-replay")]
    pub fn load_settings(&mut self, config: &mut Configuration) {
        config::apply_settings(config, self, true);
    }

    pub fn take_battery_saving(&self) -> Option<u8> {
        #[cfg(has_battery)]
        {
            self.battery_saving.take()
        }
        #[cfg(not(has_battery))]
        {
            None
        }
    }

    pub fn new() -> Self {
        Self::default()
    }

    pub fn online(&self) -> bool {
        self.configured.get() && !self.suspended.get()
    }

    #[cfg(feature = "radio-trial")]
    pub fn bluetooth_palette(&self, palette: [u8; hid_reports::names::BLUETOOTH_KEYS.len() + 1]) {
        self.maintenance.bluetooth_palette.set(Some(palette));
        self.maintenance.bluetooth_layers.set(None);
        self.refresh_bluetooth(&self.keyboard.borrow());
    }

    #[cfg(feature = "radio-trial")]
    fn refresh_bluetooth(&self, keyboard: &Keyboard) {
        let Some(palette) = self.maintenance.bluetooth_palette.get() else {
            return;
        };
        let layers = Some((keyboard.active_layers(), keyboard.top_layer()));
        if self.maintenance.bluetooth_layers.replace(layers) == layers {
            return;
        }
        let mut colours = keyboard_engine::lighting::Indicators::new(
            palette[hid_reports::names::BLUETOOTH_KEYS.len()],
        );
        if self.maintenance.bluetooth_colours.get() {
            for key in BOARD.keys {
                let Some(led) = key.led else { continue };
                let position = BOARD.index(key);
                if let Some(action) = keyboard.bluetooth_tap(position) {
                    colours.leds[usize::from(led)] = palette[usize::from(action)];
                }
            }
        }
        if self.display.borrow_mut().set_indicators(colours) {
            invalidate_polls();
        }
    }

    pub fn enable_bluetooth_controls(&self) {
        self.local_controls.set(true);
    }

    pub fn scanning(&self) -> bool {
        self.local_controls.get() || self.online()
    }

    pub fn status(&self, host: keyboard_links::Host) -> keyboard_links::Status {
        let layer = self.keyboard.borrow().top_layer();
        keyboard_links::Status {
            host,
            online: self.online(),
            layer,
            #[cfg(feature = "layer-names")]
            layer_name: self
                .layer_names
                .borrow()
                .get(usize::from(layer))
                .copied()
                .unwrap_or_default(),
            #[cfg(not(feature = "layer-names"))]
            layer_name: Default::default(),
            locks: self.leds(),
            halves: self.telemetry.get(),
        }
    }

    pub fn leds(&self) -> u8 {
        self.leds.get()
    }

    fn change_display(&self) -> core::cell::RefMut<'_, Display> {
        invalidate_polls();
        self.display.borrow_mut()
    }

    pub fn output(&self, output: Output) {
        let sent = match output {
            Output::Keyboard(data) => {
                #[cfg(feature = "hid-tracking")]
                let Some(data) = self.tracked.borrow_mut().observe(data) else {
                    return;
                };
                self.reports.try_keyboard(data)
            }
            Output::Consumer(data) => self.reports.try_send(Report::new(&data)),
            Output::System(control) => self.reports.try_send(Report::new(&control.report())),
            Output::Overlay { toggle, held } => {
                if self.watching_keys.get() {
                    let pending = self.overlay.get().is_some_and(|(tap, _)| tap);
                    self.overlay.set(Some((pending ^ toggle, held)));
                    self.config_wake.signal(());
                }
                return;
            }
            Output::Layer(layer) => {
                if keyboard_engine::geometry::LIGHTING {
                    self.change_display().layer_changed();
                }
                return self.notify_layer(layer);
            }
            Output::Sleep(requested) => return self.change_display().set_sleep(requested),
            Output::LightingEnabled(_) | Output::Effect(_)
                if !keyboard_engine::geometry::LIGHTING =>
            {
                return;
            }
            Output::LightingEnabled(enabled) => {
                return self.change_display().set_enabled(enabled);
            }
            Output::Effect(direction) => return self.change_display().step_effect(direction),
            Output::LightControl(code) => return self.change_display().control(code),
        };
        if sent.is_err() {
            self.overflow.set(true);
        }
    }

    fn notify_layer(&self, layer: u8) {
        let mut queue = self.layer_events.borrow_mut();
        if queue.is_full() {
            queue.pop_front();
        }
        let _ = queue.push_back(layer);
        self.config_wake.signal(());
    }

    #[cfg(has_battery)]
    fn battery(t: keyboard_links::Telemetry) -> [config_protocol::Battery; 2] {
        [t.left, t.right].map(|s| config_protocol::Battery {
            connected: s.connected,
            level: s.level,
            status: s.status,
        })
    }

    pub fn set_telemetry(&self, value: keyboard_links::Telemetry) {
        #[cfg(has_battery)]
        if match self.watching.get() {
            Some(Watch::Battery) => Self::battery(self.telemetry.get()) != Self::battery(value),
            #[cfg(not(feature = "voltage"))]
            Some(Watch::Telemetry) => self.telemetry.get() != value,
            #[cfg(feature = "voltage")]
            Some(Watch::Telemetry) => {
                let mut previous = self.telemetry.get();
                if previous.millivolts() != value.millivolts() {
                    self.voltage_changed.set(true);
                    self.config_wake.signal(());
                    previous.left.millivolts = value.left.millivolts;
                    previous.right.millivolts = value.right.millivolts;
                }
                previous != value
            }
            None => false,
        } {
            self.telemetry_changed.set(true);
            self.config_wake.signal(());
        }
        self.telemetry.set(value);
    }

    /// A half running on its battery at 20% or less.
    pub fn battery_low(&self) -> bool {
        let t = self.telemetry.get();
        [t.left, t.right].iter().any(|half| {
            half.connected && half.status == Some(0) && half.level.is_some_and(|level| level <= 20)
        })
    }

    #[cfg(has_battery)]
    fn watch(&self, watch: Option<Watch>) {
        #[cfg(feature = "rf-replay")]
        self.wireless.refresh_levels.set(watch.is_some());
        #[cfg(feature = "voltage")]
        {
            let voltage = matches!(watch, Some(Watch::Telemetry))
                && self.telemetry.get().millivolts() != [0; 2];
            self.voltage_changed.set(voltage);
            if voltage {
                self.config_wake.signal(());
            }
        }
        self.watching.set(watch);
        self.telemetry_changed.set(false);
    }

    pub(crate) fn take_config_event(&self) -> Option<config_protocol::Event> {
        if let Some(layer) = self.layer_events.borrow_mut().pop_front() {
            return Some(config_protocol::Event::Layer(layer));
        }
        if let Some((toggle, held)) = self.overlay.take() {
            return Some(config_protocol::Event::Overlay { toggle, held });
        }
        #[cfg(has_battery)]
        if self.telemetry_changed.replace(false) {
            let t = self.telemetry.get();
            return Some(match self.watching.get()? {
                Watch::Battery => config_protocol::Event::Battery(Self::battery(t)),
                Watch::Telemetry => {
                    config_protocol::Event::Telemetry(config_protocol::Side::telemetry(t))
                }
            });
        }
        #[cfg(all(has_battery, feature = "voltage"))]
        if self.voltage_changed.replace(false) {
            return Some(config_protocol::Event::Voltage(
                self.telemetry.get().millivolts(),
            ));
        }
        if !self.keys_changed.replace(false) {
            return None;
        }
        let mut keys = [0; config_protocol::KEY_BYTES];
        for (bytes, row) in keys.as_chunks_mut::<2>().0.iter_mut().zip(&self.scanned) {
            *bytes = row.get().to_le_bytes();
        }
        Some(config_protocol::Event::Keys(keys))
    }

    /// Starts or stops reporting the held keys to the configuration client.
    pub(crate) fn watch_keys(&self, on: bool) {
        self.overlay.set(None);
        self.watching_keys.set(on);
        self.keys_changed.set(on);
        if on {
            self.config_wake.signal(());
        }
    }

    pub fn enable_lighting(&self) {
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
        self.notify_layer(self.keyboard.borrow().top_layer());
    }

    pub fn tick(&self, now: u32) {
        if !self.scanning() {
            return;
        }
        let mut keyboard = self.keyboard.borrow_mut();
        if keyboard.tick_with_macro_ready(now, |hidden_keys| {
            self.reports.playback_space() >= MACRO_REPORTS + SCAN_RESERVE + usize::from(hidden_keys)
        }) {
            self.rescan.set(true);
        } else if self.online()
            && self.reports.playback_space() > 0
            && let Some(data) = keyboard.mouse_report(false)
        {
            let _ = self.reports.try_send(Report::new(&data));
        }
    }

    #[cfg(feature = "rf-replay")]
    pub fn scanned_rows(&self) -> [u16; keyboard_engine::geometry::ROWS] {
        self.scanned.each_ref().map(Cell::get)
    }

    /// Mark the wired contribution to the next scan before mixing in radio input.
    #[cfg(feature = "loader-key")]
    pub fn wired_sample(&self, rows: [u16; keyboard_engine::geometry::ROWS]) {
        self.wired_sample.set(rows);
    }

    pub fn scan_rows(
        &self,
        rows: [u16; keyboard_engine::geometry::ROWS],
        service: &mut dyn FnMut(),
    ) {
        #[cfg(feature = "loader-key")]
        let wired = self.wired_sample.take();
        let mut changed = false;
        let mut pressed = false;
        for (row, &now) in rows.iter().enumerate() {
            let old = self.scanned[row].replace(now);
            let down = now & !old;
            changed |= old != now;
            pressed |= down != 0;
            #[cfg(feature = "loader-key")]
            if down != 0 && self.online() {
                // A tap can resolve after release. Keep its origin until the next press.
                let source = &self.wired_presses[row];
                source.set((source.get() & !down) | (wired[row] & down));
            }
        }
        if changed && self.watching_keys.get() {
            self.keys_changed.set(true);
            self.config_wake.signal(());
        }
        if !self.online() {
            if self.wake_enabled.get() && pressed {
                self.wake.signal(());
            }
            if !self.local_controls.get() {
                return;
            }
        }
        if !changed && !self.rescan.get() {
            return;
        }
        // Reserve three modifier transitions, one consumer report and a system tap.
        if !self.reports.scan_space() {
            self.release();
        }
        self.keyboard.borrow_mut().scan_rows(rows, service, |out| {
            if self.online()
                || !matches!(
                    out,
                    Output::Keyboard(_)
                        | Output::Consumer(_)
                        | Output::System(_)
                        | Output::Overlay { .. }
                )
            {
                self.output(out);
            }
        });
        #[cfg(feature = "loader-key")]
        {
            let mut keyboard = self.keyboard.borrow_mut();
            let wired_press = |pos: usize| {
                let cols = usize::from(BOARD.columns);
                let origin = &self.wired_presses[pos / cols];
                let mask = 1 << (pos % cols);
                origin.replace(origin.get() & !mask) & mask != 0
            };
            if keyboard.take_loader_press().is_some_and(wired_press) && !self.local_controls.get() {
                self.loader_requested.set(true);
                self.config_wake.signal(());
            }
            #[cfg(feature = "radio-trial")]
            if !self.local_controls.get()
                && let Some(request) = keyboard.take_bluetooth()
                && request
                    .position
                    .is_none_or(|pos| wired_press(usize::from(pos)))
            {
                self.maintenance.bluetooth_action.set(request.action);
                self.maintenance.pair_requested.set(true);
                self.config_wake.signal(());
            }
        }
        #[cfg(feature = "radio-trial")]
        self.refresh_bluetooth(&self.keyboard.borrow());
        self.change_display()
            .set_layer(self.keyboard.borrow().top_layer());
        self.rescan.set(false);
        if self.online()
            && let Some(data) = self.keyboard.borrow_mut().mouse_report(true)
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

    #[cfg(feature = "key-confirm")]
    fn cancel_confirmation(&self) {
        self.boot_key.cancel();
        #[cfg(feature = "maintenance")]
        self.maintenance.alternate_key.cancel();
    }

    fn transition(&self) {
        #[cfg(feature = "loader-key")]
        {
            self.loader_requested.set(false);
            #[cfg(feature = "radio-trial")]
            self.maintenance.pair_requested.set(false);
            self.wired_sample.take();
            for row in &self.wired_presses {
                row.set(0);
            }
        }
        #[cfg(feature = "key-confirm")]
        self.cancel_confirmation();
        invalidate_polls();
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
        self.layer_events.borrow_mut().clear();
        self.watch_keys(false);
        #[cfg(has_battery)]
        self.watch(None);
        self.transition();
    }
}

struct Session<'a> {
    events: &'a Events,
    power: &'a dyn SessionPower,
}

impl Handler for Session<'_> {
    #[cfg(feature = "radio-trial")]
    fn addressed(&mut self, _: u8) {
        self.events.maintenance.host_seen.set(true);
    }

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
            _ => return OutResponse::Rejected,
        }
        OutResponse::Accepted
    }
}

fn serial(id: [u32; 2]) -> [u8; 16] {
    let value = u64::from(id[1]) << 32 | u64::from(id[0]);
    core::array::from_fn(|i| b"0123456789ABCDEF"[((value >> (60 - i * 4)) & 15) as usize])
}

pub struct Usb<'a, P: Platform = NoPlatform> {
    device_id: [u32; 2],
    pub chip_info: Option<[u32; 5]>,
    pub platform: P,
    serial: [u8; 16],
    descriptors: [u8; 256],
    bos: [u8; 64],
    buf: [u8; 128],
    bus: Session<'a>,
    handler: Outputs<'a>,
    state: hid::State<'a>,
    config_state: hid::State<'a>,
}

impl<'a, P: Platform + Default> Usb<'a, P> {
    pub fn new(id: [u32; 2], events: &'a Events, power: &'a dyn SessionPower) -> Self {
        Self::with_platform(id, events, power, P::default())
    }
}

impl<'a, P: Platform> Usb<'a, P> {
    pub fn with_platform(
        id: [u32; 2],
        events: &'a Events,
        power: &'a dyn SessionPower,
        platform: P,
    ) -> Self {
        Self {
            device_id: id,
            chip_info: None,
            platform,
            serial: serial(id),
            descriptors: [0; 256],
            bos: [0; 64],
            buf: [0; 128],
            bus: Session { events, power },
            handler: Outputs(events),
            state: hid::State::new(),
            config_state: hid::State::new(),
        }
    }

    pub async fn run<D: Driver<'a>>(&'a mut self, driver: D) {
        let mut settings = Configuration::default();
        self.run_with(driver, &mut settings).await;
    }

    /// Runs with settings the board keeps, for a board without the stack to hold them.
    #[cfg(feature = "maintenance")]
    pub async fn run_with<D: Driver<'a>>(&'a mut self, driver: D, settings: &mut Configuration) {
        self.run_interfaces::<D, true>(driver, settings).await;
    }

    #[cfg(not(feature = "maintenance"))]
    pub fn run_with<D: Driver<'a>>(
        &'a mut self,
        driver: D,
        settings: &mut Configuration,
    ) -> impl Future<Output = ()> {
        self.run_interfaces::<D, true>(driver, settings)
    }

    #[cfg(feature = "radio-trial")]
    pub async fn run_keyboard_only<D: Driver<'a>>(
        &'a mut self,
        driver: D,
        settings: &mut Configuration,
    ) {
        self.run_interfaces::<D, false>(driver, settings).await;
    }

    async fn run_interfaces<D: Driver<'a>, const CONFIG: bool>(
        &'a mut self,
        driver: D,
        settings: &mut Configuration,
    ) {
        let Session { events, power } = self.bus;
        self.platform.prepare(settings);
        if !CONFIG {
            config::apply_settings(settings, events, true);
        }
        settings.set_device_id(self.device_id);
        settings.chip_info = self.chip_info;
        let mut config = Config::new(BOARD.usb_vendor, BOARD.usb_product);
        config.bcd_usb = UsbVersion::Two;
        config.device_release = P::USB_RELEASE;
        config.manufacturer = Some(BOARD.usb_manufacturer);
        config.product = Some(if BLE_CONFIG {
            BOARD.usb_product_name()
        } else {
            BOARD.name
        });
        config.serial_number = Some(core::str::from_utf8(&self.serial).unwrap());
        config.self_powered = P::SELF_POWERED;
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
        let mut writer = hid::HidWriter::<_, 64>::new(
            &mut builder,
            &mut self.state,
            hid::Config {
                report_descriptor: REPORT_MAP,
                request_handler: Some(&mut self.handler),
                poll_ms: 1,
                max_packet_size: 64,
                hid_subclass: hid::HidSubclass::No,
                hid_boot_protocol: hid::HidBootProtocol::None,
            },
        );
        let mut config = CONFIG.then(|| config::build(&mut builder, &mut self.config_state));
        let mut device = builder.build();
        let transport = async {
            loop {
                if !events.online() {
                    events.changed.wait().await;
                    continue;
                }
                events.changed.reset();
                let send = async {
                    loop {
                        #[cfg(feature = "hid-tracking")]
                        events.wait_for_recovery().await;
                        let report = events.reports.receive().await;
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
                        if let Either::Second(Err(_)) = sent {
                            break;
                        }
                        yield_now().await;
                    }
                };
                let receive = async {
                    if let Some(config) = &mut config {
                        let _ = config.run(settings, events, &mut self.platform).await;
                    }
                };
                select(events.changed.wait(), join(receive, send)).await;
            }
        };
        let check_power = || {
            if power.take_removal() {
                events.sample_vbus(false);
            }
        };
        let run = async {
            let mut control = pin!(async {
                loop {
                    device.run_until_suspend().await;
                    if let Either::Second(()) =
                        select(device.wait_resume(), events.wake.wait()).await
                    {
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
        };
        #[cfg(not(feature = "maintenance"))]
        run.await;
        #[cfg(feature = "maintenance")]
        {
            select(run, events.maintenance.stop.wait()).await;
            device.disable().await;
        }
    }
}

#[cfg(feature = "maintenance")]
#[derive(Default)]
pub struct Maintenance {
    #[cfg(feature = "radio-trial")]
    host_seen: Cell<bool>,
    #[cfg(all(feature = "radio-trial", feature = "loader-key"))]
    pair_requested: Cell<bool>,
    #[cfg(all(feature = "radio-trial", feature = "loader-key"))]
    edited: Cell<bool>,
    stop: Signal<NoopRawMutex, ()>,
    pub alternate_key: keyboard_settings::boot_key::BootKey,
    armed: Cell<Option<config_protocol::Maintenance>>,
    stopped: Cell<Option<config_protocol::Maintenance>>,
    notification: Cell<Option<config_protocol::Maintenance>>,
    #[cfg(feature = "radio-trial")]
    pub bluetooth_action: Cell<u8>,
    #[cfg(feature = "radio-trial")]
    pub bluetooth_colours: Cell<bool>,
    #[cfg(feature = "radio-trial")]
    bluetooth_palette: Cell<Option<[u8; hid_reports::names::BLUETOOTH_KEYS.len() + 1]>>,
    #[cfg(feature = "radio-trial")]
    bluetooth_layers: Cell<Option<(u32, u8)>>,
    #[cfg(feature = "radio-trial")]
    pub bluetooth_slots: Cell<[bool; 5]>,
    #[cfg(feature = "radio-trial")]
    bluetooth_requested: Cell<bool>,
}

#[cfg(feature = "maintenance")]
impl Maintenance {
    #[cfg(feature = "radio-trial")]
    pub fn bluetooth_requested(&self) -> bool {
        self.bluetooth_requested.take()
    }

    #[cfg(feature = "radio-trial")]
    pub fn host_seen(&self) -> bool {
        self.host_seen.get()
    }

    #[cfg(feature = "radio-trial")]
    pub fn stop_for_dock(&self) {
        self.stop.signal(());
    }

    pub fn stopped_for(&self) -> Option<config_protocol::Maintenance> {
        self.stopped.get()
    }

    pub fn take_notification(&self) -> Option<config_protocol::Maintenance> {
        self.notification.take()
    }
}

#[cfg(feature = "registration-replay")]
impl Events {
    pub fn registration_telemetry(&self) -> keyboard_links::Telemetry {
        self.telemetry.get()
    }
}

#[cfg(feature = "layer-names")]
#[test]
fn status_tracks_layer_switches_and_live_name_edits() {
    use keyboard_links::Host;
    let events = Events::new();
    let mut settings = Configuration::new();
    settings.model_mut().set_layer_name(0, "Base").unwrap();
    settings.model_mut().set_layer_name(1, "NavNum").unwrap();
    config::apply_settings(&mut settings, &events, true);
    assert_eq!(&events.status(Host::Usb).layer_name[..5], b"Base\0");
    events.keyboard.borrow_mut().set_active_layers(2);
    let host = Host::Bluetooth {
        slot: 0,
        rssi_dbm: None,
    };
    assert_eq!(&events.status(host).layer_name[..7], b"NavNum\0");
    settings.model_mut().set_layer_name(1, "Nav").unwrap();
    config::apply_settings(&mut settings, &events, false);
    assert_eq!(&events.status(host).layer_name[..7], b"Nav\0\0\0\0");
}

#[test]
fn peripheral_status_does_not_consume_configuration_events_or_lighting() {
    use keyboard_links::{Host, Link, Telemetry};
    let events = Events::new();
    let mut halves = Telemetry::default();
    halves.right.connected = true;
    halves.right.level = Some(65);
    halves.right.link = Link::Radio;
    events.set_telemetry(halves);
    assert!(!events.status(Host::Usb).online);
    events.set_configured(true);
    events.leds.set(2);
    let _lighting = events.display.borrow_mut();
    let host = Host::Bluetooth {
        slot: 2,
        rssi_dbm: None,
    };
    let status = events.status(host);
    assert!(status.online);
    assert_eq!(status.host, host);
    assert_eq!(status.layer, events.keyboard.borrow().top_layer());
    assert_eq!(status.locks, 2);
    assert_eq!(status.halves, halves);
    assert_eq!(
        events.take_config_event(),
        Some(config_protocol::Event::Layer(status.layer))
    );
}
