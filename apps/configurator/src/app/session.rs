//! Connecting, the request queue and the first full read of a keyboard.

use super::{Keyboard, Link, Page, State, Tone, Ui};
use crate::device::{Job, Port, Reply, sim::Sim};
use config_client::{Device, TABLES};
use config_protocol::{self as protocol, Event, MAX_CHUNK, MAX_MESSAGE, Request, Response};

const TIMEOUT_MS: u32 = 2000;

impl State {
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
        let mut buffer = [0u8; MAX_MESSAGE];
        let Some(message) = protocol::encode(request, &mut buffer) else {
            self.notify(Tone::Bad, "That request is too large to send.");
            return;
        };
        let job = Job {
            message: message.to_vec(),
            timeout_ms,
            then: Box::new(move |s: &mut State, reply: Reply| s.reply(reply, then)),
        };
        self.pending += 1;
        match &mut self.port {
            Port::Closed => (job.then)(self, Err("No keyboard is connected.".into())),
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
                    (job.then)(self, Err("The keyboard was disconnected.".into()));
                }
            }
            #[cfg(target_arch = "wasm32")]
            Port::Web => {
                if let Some(handle) = self.handle.clone() {
                    crate::device::web::send(handle, job);
                }
            }
        }
    }

    fn reply(&mut self, reply: Reply, then: impl FnOnce(&mut State, Response<'_>)) {
        self.pending = self.pending.saturating_sub(1);
        let failure = match &reply {
            Ok(bytes) => match protocol::decode::<Response<'_>>(bytes) {
                Some(Response::Rejected(reason)) => {
                    format!("The keyboard rejected the change: {reason:?}.")
                }
                Some(response) => return then(self, response),
                None => "The keyboard sent a reply this version does not understand.".into(),
            },
            Err(why) => why.clone(),
        };
        if self.loading {
            self.close();
            self.link = Link::Failed(failure.clone());
        }
        self.saving = false;
        self.notify(Tone::Bad, failure);
    }

    /// Sends a write and reports anything but success.
    pub fn write(&mut self, request: &Request<'_>) {
        if let Some(kb) = &mut self.kb {
            kb.dirty = true;
        }
        self.send(request, |s, response| {
            if response != Response::Done {
                s.notify(
                    Tone::Bad,
                    "The keyboard gave an unexpected reply to a change.",
                );
            }
        });
    }

    pub(super) fn close(&mut self) {
        #[cfg(target_arch = "wasm32")]
        if matches!(self.port, Port::Web) {
            crate::device::web::close();
        }
        self.port = Port::Closed;
        self.kb = None;
        self.baseline = None;
        self.loading = false;
        self.saving = false;
        self.ui = Ui::default();
        if self.page.needs_keyboard() {
            self.page = Page::Devices;
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn connect(&mut self) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.close();
        self.link = Link::Connecting;
        crate::device::web::connect(handle);
    }

    /// Opens the keyboard that is plugged in, or lists them when there are several.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn connect(&mut self) {
        match crate::device::native::scan() {
            Ok(found) => self.scanned(found),
            Err(why) => self.connect_failed(why),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn scanned(&mut self, mut found: Vec<crate::device::native::Found>) {
        self.close();
        self.found.clear();
        match found.len() {
            0 => {
                self.connect_failed("No keyboard with a configuration interface was found.".into())
            }
            1 => self.connect_to(&found.remove(0)),
            _ => {
                self.link = Link::Idle;
                self.found = found;
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn connect_to(&mut self, found: &crate::device::native::Found) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.close();
        self.found.clear();
        self.link = Link::Connecting;
        let post: crate::device::native::Post =
            Box::new(move |change| handle.update(move |s, _| change(s)));
        match crate::device::native::open(&found.path, post) {
            Ok((worker, name)) => self.opened(Port::Native(worker), name),
            Err(why) => self.connect_failed(why),
        }
    }

    /// Connects to the built in simulated keyboard.
    pub fn connect_demo(&mut self) {
        self.connect_virtual(&keyboards::DYGMA_DEFY);
    }

    /// Connects to a simulated keyboard of this model.
    pub fn connect_virtual(&mut self, board: &'static keyboards::Keyboard) {
        self.close();
        self.opened(
            Port::Sim(Box::new(Sim::new(board))),
            "Simulated keyboard".into(),
        );
    }

    pub fn opened(&mut self, port: Port, name: String) {
        self.port = port;
        self.link = Link::Connecting;
        self.note(format!("Opened {name}"));
        self.load(name, false);
    }

    pub fn connect_failed(&mut self, why: String) {
        self.close();
        self.note(why.clone());
        self.link = Link::Failed(why);
    }

    pub fn disconnect(&mut self) {
        self.close();
        self.link = Link::Idle;
        self.note("Disconnected");
    }

    pub fn disconnected(&mut self, why: &str) {
        if self.port.is_open() {
            self.close();
            self.link = Link::Idle;
            self.notify(Tone::Info, why);
        }
    }

    pub fn device_event(&mut self, event: Event) {
        match event {
            Event::Layer(layer) => {
                if let Some(kb) = &mut self.kb {
                    kb.active_layer = Some(layer);
                }
                if self.ui.follow && self.ui.layer != layer {
                    self.show_layer(layer);
                }
                self.note(format!("Layer {} active", u16::from(layer) + 1));
            }
            Event::Lens { kind, value } => {
                self.note(format!("Gesture event {kind} with value {value}"));
            }
            Event::Save(state) => {
                if let Some(kb) = &mut self.kb {
                    kb.save = Some(state);
                }
                self.note(format!("Save state {state:?}"));
            }
            Event::Keys(held) => {
                if let Some(kb) = &mut self.kb {
                    kb.held = held;
                }
            }
        }
    }

    /// Asks the keyboard to report its held keys, or to stop.
    pub fn watch_keys(&mut self, on: bool) {
        if let Some(kb) = &mut self.kb {
            kb.held = Default::default();
        }
        if self.ready().is_some() {
            self.send(&Request::WatchKeys { on }, |_, _| {});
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
        self.loading = true;
        self.kb = None;
        self.baseline = None;
        self.send(&Request::Describe, move |s, response| {
            let Response::Description(d) = response else {
                return s.connect_failed("The keyboard did not describe itself.".into());
            };
            if d.protocol != protocol::VERSION {
                return s.connect_failed(format!(
                    "The keyboard speaks protocol {} and this Configurator speaks {}.",
                    d.protocol,
                    protocol::VERSION
                ));
            }
            let device = Device::from(d);
            s.note(format!(
                "{} {} on {}, firmware {}",
                device.vendor, device.model, device.board, device.version
            ));
            let kb = Keyboard::new(device);
            let (layers, scalars) = (kb.layers(), kb.device.scalars);
            let sizes = kb.device.tables;
            s.kb = Some(kb);
            for (table, size) in TABLES.into_iter().zip(sizes) {
                for offset in (0..size).step_by(MAX_CHUNK) {
                    let len = (size - offset).min(MAX_CHUNK as u16);
                    s.send(&Request::ReadTable { table, offset, len }, move |s, r| {
                        let (Response::Table(data), Some(kb)) = (r, &mut s.kb) else {
                            return;
                        };
                        let at = usize::from(offset);
                        if let Some(slot) = kb.tables[table as usize].get_mut(at..at + data.len()) {
                            slot.copy_from_slice(data);
                        }
                    });
                }
            }
            for index in 0..scalars {
                let i = usize::from(index);
                s.send(&Request::ScalarInfo { index }, move |s, r| {
                    if let (Response::ScalarInfo { name, min, max }, Some(kb)) = (r, &mut s.kb) {
                        kb.scalars[i].name = name.into();
                        (kb.scalars[i].min, kb.scalars[i].max) = (min, max);
                    }
                });
                s.send(&Request::ReadScalar { index }, move |s, r| {
                    if let (Response::Scalar(value), Some(kb)) = (r, &mut s.kb) {
                        kb.scalars[i].value = value;
                    }
                });
            }
            s.send(&Request::ReadMode, |s, r| {
                if let (Response::Mode(mode), Some(kb)) = (r, &mut s.kb) {
                    kb.mode = mode;
                }
            });
            for layer in 0..layers {
                s.send(&Request::ReadLayerName { layer }, move |s, r| {
                    if let (Response::LayerName(name), Some(kb)) = (r, &mut s.kb) {
                        kb.layer_names[usize::from(layer)] = name.into();
                    }
                });
            }
            s.send(&Request::ReadDefaultLayer, |s, r| {
                if let (Response::DefaultLayer(layer), Some(kb)) = (r, &mut s.kb) {
                    kb.default_layer = layer;
                }
            });
            s.send(&Request::ReadKeyscan, |s, r| {
                if let (Response::Keyscan(interval), Some(kb)) = (r, &mut s.kb) {
                    kb.keyscan = interval;
                }
            });
            s.send(&Request::Layers, |s, r| {
                if let (Response::Layers { top, .. }, Some(kb)) = (r, &mut s.kb) {
                    kb.active_layer = Some(top);
                }
            });
            s.refresh_sides();
            s.send(&Request::SaveStatus, move |s, r| {
                if let (Response::Save(state), Some(kb)) = (r, &mut s.kb) {
                    kb.save = Some(state);
                }
                s.loaded(name, unsaved);
            });
        });
    }

    /// Reads every setting again, dropping the local copy.
    pub fn reload(&mut self) {
        if self.port.is_open() && !self.loading {
            let unsaved = self.kb.as_ref().is_some_and(|kb| kb.dirty);
            self.load("reloaded".into(), unsaved);
        }
    }

    fn loaded(&mut self, name: String, unsaved: bool) {
        let Some(kb) = &mut self.kb else { return };
        kb.decode();
        let unsaved = unsaved && !std::mem::take(&mut self.discarding);
        kb.dirty = unsaved;
        let title = kb.layout.map_or_else(
            || format!("{} {}", kb.device.vendor, kb.device.model),
            |l| l.name.to_string(),
        );
        self.loading = false;
        if !unsaved {
            self.baseline = self.record().ok();
        }
        self.ui = Ui::default();
        self.note("Settings loaded");
        if !matches!(self.link, Link::Connected(_)) {
            self.link = Link::Connected(format!("{title} ({name})"));
            self.page = Page::Layout;
        }
        if self.page == Page::Layout {
            self.watch_keys(true);
        }
        self.settle_flash();
    }

    /// Reads connection and battery state of the halves.
    pub fn refresh_sides(&mut self) {
        self.send(&Request::Telemetry, |s, r| {
            if let (Response::Telemetry(sides), Some(kb)) = (r, &mut s.kb) {
                kb.sides = Some(sides);
            }
        });
    }

    /// Asks both halves for a fresh battery reading, then reads it back.
    pub fn refresh_battery(&mut self) {
        for right in [false, true] {
            self.send(&Request::RefreshBattery { right }, |_, _| {});
        }
        self.refresh_sides();
    }
}
