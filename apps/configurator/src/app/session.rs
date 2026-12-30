//! Connecting, the request queue and the first full read of a keyboard.

use super::{Keyboard, Link, Page, State, Tone, Ui};
use crate::device::{Job, Port, Reply, sim::Sim};
use config_client::Device;
use config_protocol::{self as protocol, Event, MAX_MESSAGE, Reason, Request, Response};

#[derive(PartialEq)]
struct CacheKey {
    device: Device,
    chip: Option<[u32; 2]>,
    checksum: u32,
    len: u16,
}

thread_local! {
    static CACHE: std::cell::RefCell<Vec<(CacheKey, Vec<u8>)>> = const {std::cell::RefCell::new(Vec::new())};
}

const TIMEOUT_MS: u32 = 2000;

enum Recovery {
    None,
    RetryDescribe,
    LegacyBattery,
    RefreshLinks,
}

#[derive(PartialEq)]
pub(crate) enum LegacyLinks {
    Off,
    Idle,
    Pending,
    Changed,
}

impl State {
    pub fn is_reading(&self) -> bool {
        self.loading || matches!(self.link, Link::Connecting)
    }

    /// Queues a request. `then` runs with the reply unless the keyboard rejects it or the link
    /// fails, which are reported to the user instead.
    pub fn send(
        &mut self,
        request: &Request<'_>,
        then: impl FnOnce(&mut State, Response<'_>) + Send + 'static,
    ) {
        self.send_within(request, TIMEOUT_MS, then);
    }

    pub fn send_within(
        &mut self,
        request: &Request<'_>,
        timeout_ms: u32,
        then: impl FnOnce(&mut State, Response<'_>) + Send + 'static,
    ) {
        let recovery = match request {
            Request::Describe if self.loading => Recovery::RetryDescribe,
            Request::WatchTelemetry { on: true } => Recovery::LegacyBattery,
            _ => Recovery::None,
        };
        self.queue(request, timeout_ms, recovery, then);
    }

    fn queue(
        &mut self,
        request: &Request<'_>,
        timeout_ms: u32,
        recovery: Recovery,
        then: impl FnOnce(&mut State, Response<'_>) + Send + 'static,
    ) {
        self.flush_brightness_preview();
        let mut buffer = [0u8; MAX_MESSAGE];
        let Some(message) = protocol::encode(request, &mut buffer) else {
            self.notify(Tone::Bad, tr!("session.that_request_is_too_large_to_send"));
            return;
        };
        let timeout_ms = if self.device.as_ref().is_some_and(|d| d.bluetooth) {
            timeout_ms.max(TIMEOUT_MS) * 3
        } else {
            timeout_ms
        };
        let job = Job {
            message: message.to_vec(),
            timeout_ms,
            then: Box::new(move |s: &mut State, reply: Reply| {
                s.reply(reply, recovery, then);
                if s.pending == 0 {
                    s.flush_brightness_preview();
                    s.flush_colour_preview();
                }
            }),
        };
        self.pending += 1;
        match &mut self.port {
            Port::Closed => (job.then)(self, Err(tr!("backup.no_keyboard_is_connected").into())),
            Port::Sim(sim) => {
                let reply = sim.exchange(&job.message);
                let events = std::mem::take(&mut sim.events);
                (job.then)(self, reply);
                for event in events {
                    self.device_event(event);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Port::Native(worker) => {
                if let Err(job) = worker.send(job) {
                    (job.then)(
                        self,
                        Err(tr!("session.the_keyboard_was_disconnected").into()),
                    );
                }
            }
            #[cfg(target_arch = "wasm32")]
            Port::Web => {
                if let Some(handle) = self.handle.clone() {
                    crate::device::web::send(handle, self.id, job);
                }
            }
        }
    }

    fn reply(
        &mut self,
        reply: Reply,
        recovery: Recovery,
        then: impl FnOnce(&mut State, Response<'_>) + Send + 'static,
    ) {
        self.pending = self.pending.saturating_sub(1);
        if matches!(recovery, Recovery::RefreshLinks) {
            let last = std::mem::replace(&mut self.legacy_links, LegacyLinks::Idle);
            match last {
                LegacyLinks::Changed => self.refresh_links(),
                LegacyLinks::Pending => {
                    if let Ok(bytes) = reply
                        && let Some(Response::Telemetry(sides)) = protocol::decode(&bytes)
                    {
                        self.device_event(Event::Telemetry(sides));
                    }
                }
                other => self.legacy_links = other,
            }
            return;
        }
        let failure = match &reply {
            Ok(bytes) => match protocol::decode::<Response<'_>>(bytes) {
                Some(Response::Rejected(Reason::Malformed | Reason::Unsupported))
                    if matches!(recovery, Recovery::LegacyBattery) =>
                {
                    self.legacy_links = LegacyLinks::Idle;
                    return self.send(&Request::WatchBattery { on: true }, then);
                }
                Some(Response::Rejected(reason)) => {
                    tr!(
                        "session.the_keyboard_rejected_the_request_error",
                        error = format!("{reason:?}")
                    )
                }
                Some(response) => return then(self, response),
                None => tr!("session.the_keyboard_sent_a_reply_this_version").into(),
            },
            // A recently reopened keyboard can miss the first report. Never replay writes.
            Err(_) if matches!(recovery, Recovery::RetryDescribe) && self.port.is_open() => {
                return self.queue(&Request::Describe, TIMEOUT_MS, Recovery::None, then);
            }
            Err(why) => why.clone(),
        };
        if self.loading {
            self.connect_failed(failure.clone());
        }
        self.saving = false;
        self.cancel_discard();
        if matches!(
            self.flash,
            super::Flash::Key | super::Flash::CheckingController
        ) {
            return self.fail_flash(&failure);
        }
        self.notify(Tone::Bad, failure);
    }

    /// Sends a write and reports anything but success.
    pub fn write(&mut self, request: &Request<'_>) {
        #[cfg(desktop)]
        self.overlay.edited();
        if let Some(kb) = &mut self.kb {
            kb.dirty = true;
        }
        self.send(request, |s, response| {
            if response != Response::Done {
                s.cancel_discard();
                s.notify(
                    Tone::Bad,
                    tr!("session.the_keyboard_gave_an_unexpected_reply_to"),
                );
            }
        });
    }

    pub(super) fn close(&mut self) {
        #[cfg(desktop)]
        {
            self.overlay = Default::default();
        }
        self.cancel_flash();
        if matches!(
            self.flash,
            super::Flash::Downloading | super::Flash::CheckingController
        ) {
            self.flash = super::Flash::Idle;
        }
        #[cfg(target_arch = "wasm32")]
        if matches!(self.port, Port::Web) {
            crate::device::web::close(self.id);
        }
        self.device = None;
        self.id = super::manager::next_id();
        self.pending = 0;
        self.legacy_links = LegacyLinks::Off;
        self.port = Port::Closed;
        self.kb = None;
        self.baseline = None;
        self.discarding = false;
        self.read_progress = (0, 0);
        self.loading = false;
        self.saving = false;
        self.ui = Ui::default();
        if matches!(self.page, Page::Preferences | Page::Screens)
            || (self.page == Page::Firmware
                && self.flash == super::Flash::Idle
                && !self.install.selected())
        {
            self.page = Page::Layout;
        }
    }

    #[cfg(not(desktop))]
    pub fn choose_connection(&mut self, bluetooth: bool) {
        self.close_menus();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        #[cfg(target_arch = "wasm32")]
        crate::device::web::connect(handle, bluetooth);
        #[cfg(target_os = "android")]
        crate::device::android::choose(handle, bluetooth);
    }

    #[cfg(desktop)]
    pub fn connect(&mut self) {
        match crate::device::native::scan() {
            Ok(found) => self.discovery_changed(found, true),
            Err(why) => self.notify(Tone::Bad, why),
        }
    }

    #[cfg(desktop)]
    pub fn scan_keyboards(&mut self) {
        match crate::device::native::scan() {
            Ok(found) => self.scanned(found),
            Err(why) => self.notify(Tone::Bad, why),
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn connect_to(&mut self, found: &crate::device::Found) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.close();
        self.device = Some(found.clone());
        let id = self.id;
        self.link = Link::Connecting;
        crate::device::web::connect_known(handle, id, found.slot);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn connect_to(&mut self, found: &crate::device::Found) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.close();
        self.device = Some(found.clone());
        let id = self.id;
        self.link = Link::Connecting;
        let post: crate::device::native::Post =
            Box::new(move |change| handle.update(move |s, _| s.route(id, change)));
        match crate::device::native::open(found, post) {
            Ok((worker, name)) => self.opened(Port::Native(worker), name),
            Err(why) => self.connect_failed(why),
        }
    }

    /// Connects to the built in simulated keyboard.
    pub fn connect_demo(&mut self) {
        self.connect_virtual(keyboards::demo());
    }

    /// Connects to a simulated keyboard of this model.
    pub fn connect_virtual(&mut self, board: &'static keyboards::Keyboard) {
        self.close();
        self.opened(
            Port::Sim(Box::new(Sim::new(board))),
            tr!("session.simulated_keyboard").into(),
        );
    }

    pub fn opened(&mut self, port: Port, name: String) {
        self.port = port;
        self.link = Link::Connecting;
        self.load(name, false);
    }

    pub fn connect_failed(&mut self, why: String) {
        let device = self.device.take();
        self.close();
        self.device = device;
        self.link = Link::Failed(why);
    }

    pub fn disconnect(&mut self) {
        #[cfg(any(desktop, target_arch = "wasm32"))]
        let rescan = !self.simulated();
        self.close();
        self.link = Link::Idle;
        #[cfg(desktop)]
        if rescan {
            self.scan_keyboards();
        }
        #[cfg(target_arch = "wasm32")]
        if rescan && let Some(handle) = self.handle.clone() {
            crate::device::web::scan(handle, false);
        }
    }

    pub fn disconnected(&mut self, why: &str) {
        if self.port.is_open() {
            let waiting = self.flash == super::Flash::Key;
            self.disconnect();
            if waiting {
                return self.fail_flash(tr!(
                    "session.connection_lost_before_the_bootloader_request_was"
                ));
            }
            self.notify(Tone::Info, why);
        }
    }

    pub fn needs_link_refresh(&self) -> bool {
        self.legacy_links != LegacyLinks::Off
    }

    pub fn refresh_links(&mut self) {
        if self.loading || self.flash.busy() || !self.port.is_open() {
            return;
        }
        match self.legacy_links {
            LegacyLinks::Off => (),
            LegacyLinks::Idle => {
                self.legacy_links = LegacyLinks::Pending;
                self.queue(
                    &Request::Telemetry,
                    TIMEOUT_MS,
                    Recovery::RefreshLinks,
                    |_, _| {},
                );
            }
            _ => self.legacy_links = LegacyLinks::Changed,
        }
    }

    pub fn device_event(&mut self, event: Event) {
        match event {
            Event::Layer(layer) => {
                let Some(kb) = &mut self.kb else { return };
                if layer >= kb.layers() || kb.active_layer == Some(layer) {
                    return;
                }
                #[cfg(desktop)]
                self.overlay.layer_changed(kb.active_layer);
                kb.active_layer = Some(layer);
                if self.ui.layer != layer {
                    self.show_layer(layer);
                }
            }
            Event::Reserved(_) => {}
            Event::Save(state) => {
                if let Some(kb) = &mut self.kb {
                    kb.save = Some(state);
                }
            }
            Event::Voltage(millivolts) => {
                if let Some(kb) = self.kb.as_mut().filter(|kb| kb.has_battery()) {
                    kb.millivolts = millivolts;
                }
            }
            Event::Telemetry(sides) => {
                if let Some(kb) = self.kb.as_mut().filter(|kb| kb.has_battery()) {
                    kb.sides = Some(sides);
                }
            }
            Event::Battery(readings) => {
                if let Some(kb) = self.kb.as_mut().filter(|kb| kb.has_battery())
                    && let Some(sides) = &mut kb.sides
                {
                    for (side, reading) in sides.iter_mut().zip(readings) {
                        if !reading.connected {
                            *side = protocol::Side::default();
                            continue;
                        }
                        side.connected = true;
                        side.level = reading.level;
                        side.status = reading.status;
                    }
                    self.refresh_links();
                }
            }
            #[cfg(desktop)]
            Event::Overlay { toggle, held } => self.overlay.action(toggle, held),
            #[cfg(not(desktop))]
            Event::Overlay { .. } => {}
            Event::Keys(held) => {
                if let Some(kb) = &mut self.kb {
                    #[cfg(desktop)]
                    self.overlay
                        .keys_changed(kb, held, self.manager.desktop.options);
                    kb.held = held;
                }
            }
        }
    }

    /// Holds or releases a key of the simulated keyboard, which has no keys to press.
    pub fn simulate_key(&mut self, index: usize) {
        let Port::Sim(sim) = &mut self.port else {
            return;
        };
        sim.toggle_key(index);
        for event in std::mem::take(&mut sim.events) {
            self.device_event(event);
        }
    }

    pub fn simulated(&self) -> bool {
        matches!(self.port, Port::Sim(_))
    }

    /// `unsaved` carries over live edits the keyboard cannot report itself.
    fn load(&mut self, name: String, unsaved: bool) {
        self.legacy_links = LegacyLinks::Off;
        self.read_progress = (0, 0);
        self.loading = true;
        self.kb = None;
        if !unsaved {
            self.baseline = None;
        }
        self.send_within(&Request::Describe, 400, move |s, response| {
            let Response::Description(d) = response else {
                return s
                    .connect_failed(tr!("session.the_keyboard_did_not_describe_itself").into());
            };
            if d.protocol != protocol::VERSION {
                return s.connect_failed(tr!(
                    "session.the_keyboard_uses_protocol_d_protocol_and",
                    keyboard_protocol = d.protocol,
                    app_protocol = protocol::VERSION
                ));
            }
            let device = Device::from(d);
            let Some(board) = device.matching_board() else {
                return s.connect_failed(tr!("native.unknown_keyboard").into());
            };
            if let Some(found) = &s.device
                && !found.bluetooth
                && let Some(usb) = found.id
                && !keyboards::usb_candidates(usb).any(|b| b == board)
            {
                return s.connect_failed(tr!(
                    "session.the_keyboard_reported_a_different_model_than",
                    board_display_name = found.name
                ));
            }
            let chip = d.chip_id;
            s.kb = Some(Keyboard::new(device.clone()));
            s.send(&Request::Snapshot, move |s, r| {
                let Response::Snapshot {
                    checksum,
                    len,
                    fields,
                    top,
                    save,
                } = r
                else {
                    return s.connect_failed(
                        tr!("session.update_the_keyboard_firmware_to_load_its").into(),
                    );
                };
                let Some(kb) = s.kb.as_mut() else { return };
                if usize::from(len) > keyboard_settings::MAX_RECORD
                    || len == 0
                    || fields.len() != usize::from(device.scalars)
                    || top >= kb.layers()
                {
                    return s.connect_failed(
                        tr!("session.the_keyboard_reported_an_invalid_settings_format").into(),
                    );
                }
                for &id in fields {
                    let Some(field) = keyboard_settings::Field::from_id(id) else {
                        return s.connect_failed(
                            tr!("session.the_keyboard_uses_an_unknown_setting").into(),
                        );
                    };
                    if kb.fields.contains(&Some(field)) {
                        return s
                            .connect_failed(tr!("session.the_keyboard_repeated_a_setting").into());
                    }
                    kb.fields.push(Some(field));
                }
                kb.active_layer = Some(top);
                kb.save = Some(save);
                let key = CacheKey {
                    device,
                    chip,
                    checksum,
                    len,
                };
                let cached = CACHE.with(|cache| {
                    cache
                        .borrow()
                        .iter()
                        .find(|(k, _)| *k == key)
                        .map(|(_, bytes)| bytes.clone())
                });
                if let Some(bytes) = cached {
                    return s.apply_record(key, bytes, name, unsaved);
                }
                s.record_progress(0, usize::from(len));
                s.send_within(&Request::ReadRecord, 12000, move |s, r| {
                    let Response::Record {
                        offset: 0,
                        total,
                        data,
                    } = r
                    else {
                        return s.connect_failed(
                            tr!("session.could_not_read_the_keyboard_settings").into(),
                        );
                    };
                    if total != len {
                        return s.connect_failed(
                            tr!("session.settings_changed_during_connection_reconnect_to_try")
                                .into(),
                        );
                    }
                    s.apply_record(key, data.to_vec(), name, unsaved);
                });
            });
        });
    }

    pub fn record_progress(&mut self, done: usize, total: usize) {
        if self.loading {
            self.read_progress = (done, total);
        }
    }

    fn apply_record(&mut self, key: CacheKey, bytes: Vec<u8>, name: String, unsaved: bool) {
        if bytes.len() != usize::from(key.len) || settings_store::crc32(&bytes) != key.checksum {
            return self.connect_failed(
                tr!("session.settings_changed_or_the_transfer_was_interrupted").into(),
            );
        }
        let Some(kb) = self.kb.as_mut() else { return };
        if kb.load_record(&bytes).is_err() {
            return self
                .connect_failed(tr!("session.the_keyboard_settings_could_not_be_decoded").into());
        }
        self.read_progress = (bytes.len(), bytes.len());
        CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            cache.retain(|(k, _)| k.device != key.device || k.chip != key.chip);
            if cache.len() >= 4 {
                cache.remove(0);
            }
            cache.push((key, bytes));
        });
        self.send(&Request::Layers, move |s, r| {
            let Response::Layers { top, .. } = r else {
                return s.connect_failed(tr!("session.could_not_read_the_active_layer").into());
            };
            if let Some(kb) = s.kb.as_mut() {
                kb.active_layer = (top < kb.layers()).then_some(top);
            }
            if !s.kb.as_ref().is_some_and(Keyboard::has_battery) {
                return s.loaded(name, unsaved);
            }
            s.send(&Request::WatchTelemetry { on: true }, move |s, reply| {
                if reply != Response::Done {
                    return s.connect_failed(
                        tr!("session.the_keyboard_did_not_confirm_battery_updates").into(),
                    );
                }
                s.send(&Request::Telemetry, move |s, reply| {
                    let Response::Telemetry(sides) = reply else {
                        return s.connect_failed(
                            tr!("session.the_keyboard_did_not_report_its_battery").into(),
                        );
                    };
                    if let Some(kb) = &mut s.kb {
                        kb.sides = Some(sides);
                    }
                    s.loaded(name, unsaved);
                });
            });
        });
    }

    /// Reads every setting again, dropping the local copy.
    pub fn reload(&mut self) {
        if self.port.is_open() && !self.loading {
            self.flush_brightness_preview();
            let unsaved = self.kb.as_ref().is_some_and(|kb| kb.dirty);
            self.load("reloaded".into(), unsaved);
        }
    }

    fn loaded(&mut self, name: String, unsaved: bool) {
        let Some(kb) = &mut self.kb else { return };
        kb.decode();
        #[cfg(desktop)]
        self.overlay.loaded();
        let layer = kb.active_layer.unwrap_or_default();
        kb.dirty = unsaved;
        let title = kb.layout.map_or_else(
            || format!("{} {}", kb.device.vendor, kb.device.model),
            |l| l.display_name.to_string(),
        );
        self.loading = false;
        if !unsaved {
            self.baseline = self.record().ok();
        }
        self.ui = Ui {
            screen: self.ui.screen.reloaded(),
            prefs: self.ui.prefs,
            layer,
            ..Ui::default()
        };
        if !matches!(self.link, Link::Connected(_)) {
            self.link = Link::Connected(format!("{title} ({name})"));
            self.page = Page::Layout;
        }
        self.send(&Request::WatchKeys { on: true }, |_, _| {});
        self.settle_flash();
        self.check_firmware();
    }
}
