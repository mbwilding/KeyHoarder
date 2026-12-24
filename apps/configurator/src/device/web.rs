//! Browser configuration. Only the transport adapter knows which USB API is in use.
mod bulk;
mod transport;

use super::{Found, Job};
use crate::app::State;
use crate::device::Port;
use config_client::{Incoming, Session};
use embassy_futures::select::{Either, select};
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, signal::Signal};
use firmware_installer::web::sleep;
use rune::AppHandle;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
pub use transport::supported;
use transport::{Device, Reports, granted};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};

#[derive(Default)]
struct Inbox {
    expected: Cell<Option<u16>>,
    reply: Signal<NoopRawMutex, Result<Vec<u8>, String>>,
}

struct Connection {
    device: Device,
    _reports: Option<Reports>,
    session: Rc<RefCell<Session>>,
    inbox: Rc<Inbox>,
    queue: RefCell<VecDeque<Job>>,
    running: Cell<bool>,
}

thread_local! {
    static GRANTED: RefCell<Vec<Device>> = const {RefCell::new(Vec::new())};
    static CONNECTIONS: RefCell<HashMap<usize,Rc<Connection>>> = RefCell::new(HashMap::new());

}

fn identify(d: &Device) -> Found {
    let slot = GRANTED.with(|devices| {
        let mut devices = devices.borrow_mut();
        if let Some(i) = devices.iter().position(|other| other == d) {
            return i;
        }
        devices.push(d.clone());
        devices.len() - 1
    });
    let id = d.id();
    let name = keyboards::find_usb(id).map_or_else(|| d.product_name(), |b| b.name.into());
    Found {
        slot,
        id: Some(id),
        name,
    }
}

fn navigator() -> Option<web_sys::Navigator> {
    web_sys::window().map(|w| w.navigator())
}

fn message(error: JsValue) -> String {
    error
        .dyn_ref::<js_sys::Error>()
        .map(|e| String::from(e.message()))
        .or_else(|| error.as_string())
        .unwrap_or_else(|| format!("{error:?}"))
}

pub fn connect(handle: AppHandle<State>) {
    spawn_local(async move {
        let result = choose(None).await;
        handle.update(move |s, _| match result {
            Ok(found) => {
                if !s.manager.found.contains(&found) {
                    s.manager.found.push(found.clone());
                }
                s.open_found(&found, true);
            }
            Err(why) => s.notify(crate::app::Tone::Info, why),
        });
    });
}

pub(crate) async fn choose_installed(usb: (u16, u16)) -> Result<Found, String> {
    if !supported() {
        return Err("Open this page in a browser with USB support.".into());
    }
    choose(Some(usb)).await
}

async fn choose(usb: Option<(u16, u16)>) -> Result<Found, String> {
    let device = transport::choose(usb).await?;
    let found = identify(&device);
    if usb.is_some() && found.id != usb {
        return Err("Choose the keyboard used for installation.".into());
    }
    Ok(found)
}

pub fn scan(handle: AppHandle<State>, auto_connect: bool) {
    if !supported() {
        return;
    }
    spawn_local(async move {
        let Ok(devices) = granted().await else { return };
        let found = devices.iter().map(identify).collect();
        handle.update(move |s, _| s.discovery_changed(found, auto_connect));
    });
}

pub fn connect_known(handle: AppHandle<State>, id: usize, slot: usize) {
    let device = GRANTED.with(|list| list.borrow().get(slot).cloned());
    spawn_local(async move {
        let result = match device {
            Some(device) => attach(handle.clone(), id, device).await,
            None => Err("The keyboard is no longer available.".into()),
        };
        handle.update(move |s, _| {
            if s.id != id && !s.manager.others.iter().any(|session| session.id == id) {
                close(id);
                return;
            }
            s.route(id, move |s| match result {
                Ok(name) => s.opened(Port::Web, name),
                Err(why) => s.connect_failed(why),
            })
        });
    });
}

pub async fn reopen(handle: AppHandle<State>, usb: (u16, u16)) -> bool {
    let Ok(known) = granted().await else {
        return false;
    };
    let device = known.into_iter().find(|device| device.id() == usb);
    let Some(device) = device else { return false };
    let found = identify(&device);
    let id = crate::app::manager::next_id();
    match attach(handle.clone(), id, device).await {
        Ok(name) => {
            handle.update(move |s, _| {
                s.device = Some(found);
                s.id = id;
                s.opened(Port::Web, name);
            });
            true
        }
        Err(_) => false,
    }
}

async fn attach(handle: AppHandle<State>, key: usize, device: Device) -> Result<String, String> {
    let (vendor, product) = device.id();
    let name = format!("{} {vendor:04x}:{product:04x}", device.product_name());
    let session = Rc::new(RefCell::new(Session::default()));
    let inbox = Rc::new(Inbox::default());
    let bluetooth = device.bluetooth();
    let decoder = session.clone();
    let pending = inbox.clone();
    let failed = handle.clone();
    let listener = device
        .listen(
            move |bytes| match decoder.borrow_mut().transport_accept(bluetooth, bytes) {
                Some(Incoming::Reply { id, bytes }) if pending.expected.get() == Some(id) => {
                    pending.reply.signal(Ok(bytes));
                }
                Some(Incoming::Progress { id, done, total })
                    if pending.expected.get() == Some(id) =>
                {
                    handle.update(move |s, _| s.route(key, move |s| s.record_progress(done, total)))
                }
                Some(Incoming::Event(event)) => {
                    handle.update(move |s, _| s.route(key, move |s| s.device_event(event)))
                }
                _ => {}
            },
            move |why| {
                if CONNECTIONS.with(|all| all.borrow().contains_key(&key)) {
                    failed.update(move |s, _| s.route(key, move |s| s.disconnected(&why)));
                }
            },
        )
        .await?;
    let link = Rc::new(Connection {
        device,
        _reports: listener,
        session,
        inbox,
        queue: RefCell::default(),
        running: Cell::new(false),
    });
    CONNECTIONS.with(|all| all.borrow_mut().insert(key, link));
    Ok(name)
}

pub fn close(key: usize) {
    if let Some(link) = CONNECTIONS.with(|all| all.borrow_mut().remove(&key)) {
        link.queue.borrow_mut().clear();
        link.inbox
            .reply
            .signal(Err("Keyboard disconnected.".into()));
        link.device.close();
    }
}

async fn call(link: &Connection, message_bytes: &[u8], timeout_ms: u32) -> Result<Vec<u8>, String> {
    let device = &link.device;
    let (id, frames) = link
        .session
        .borrow_mut()
        .transport_frames(device.bluetooth(), message_bytes)
        .map_err(|e| e.to_string())?;
    link.inbox.reply.reset();
    link.inbox.expected.set(Some(id));
    let exchange = async {
        let len = if device.bluetooth() {
            config_protocol::BLE_REPORT
        } else {
            config_protocol::REPORT
        };
        for mut frame in frames {
            device.write(&mut frame[..len]).await?;
        }
        link.inbox.reply.wait().await
    };
    let result = select(exchange, JsFuture::from(sleep(timeout_ms as i32))).await;
    link.inbox.expected.set(None);
    match result {
        Either::First(reply) => reply,
        Either::Second(_) => Err("The keyboard did not answer in time.".into()),
    }
}

/// Queues a job. One task drains the queue, so replies keep the order of the requests.
pub fn send(handle: AppHandle<State>, key: usize, job: Job) {
    let Some(link) = CONNECTIONS.with(|all| all.borrow().get(&key).cloned()) else {
        handle.update(move |s, _| {
            s.route(key, move |s| {
                (job.then)(s, Err("Keyboard disconnected.".into()))
            })
        });
        return;
    };
    link.queue.borrow_mut().push_back(job);
    if link.running.replace(true) {
        return;
    }
    spawn_local(async move {
        loop {
            let job = link.queue.borrow_mut().pop_front();
            let Some(job) = job else { break };
            let reply = call(&link, &job.message, job.timeout_ms).await;
            handle.update(move |s, _| s.route(key, move |s| (job.then)(s, reply)));
        }
        link.running.set(false);
    });
}

pub fn watch(handle: AppHandle<State>) {
    let added = handle.clone();
    transport::watch(
        move || scan(added.clone(), true),
        move |gone| {
            let key = CONNECTIONS.with(|all| {
                all.borrow()
                    .iter()
                    .find_map(|(&key, link)| link.device.matches(&gone).then_some(key))
            });
            if let Some(key) = key {
                handle.update(move |s, _| {
                    s.route(key, |s| s.disconnected("The keyboard was disconnected."))
                });
            }
            scan(handle.clone(), false);
        },
    );
}

async fn restore_device(usb: (u16, u16), ask: bool) -> Result<Option<Device>, String> {
    if ask {
        let found = choose_installed(usb).await?;
        return Ok(GRANTED.with(|list| list.borrow().get(found.slot).cloned()));
    }
    for _ in 0..8 {
        let _ = JsFuture::from(sleep(400)).await;
        let mut matching = granted().await?.into_iter().filter(|d| d.id() == usb);
        if let Some(device) = matching.next() {
            return Ok(matching.next().is_none().then_some(device));
        }
    }
    Ok(None)
}

pub(crate) fn restore_settings(
    handle: AppHandle<State>,
    pending: firmware_installer::restore::Pending,
    ask: bool,
) {
    use crate::app::{Flash, Tone, install::Stage};
    spawn_local(async move {
        let id = crate::app::manager::next_id();
        let result: Result<_, String> = async {
            let usb = pending.target().ok_or("Unknown keyboard.")?.usb();
            let Some(device) = restore_device(usb, ask).await? else {
                return Ok(None);
            };
            if device.opened() {
                return Err("This keyboard is in use. Disconnect it and try again.".into());
            }
            let found = identify(&device);
            let name = attach(handle.clone(), id, device).await?;
            let link = CONNECTIONS
                .with(|all| all.borrow().get(&id).cloned())
                .ok_or("Keyboard disconnected.")?;
            handle.update(|s, _| s.install.stage = Stage::Restoring);
            firmware_installer::restore::restore(&pending, async |bytes, timeout| {
                call(&link, &bytes, timeout).await
            })
            .await?;
            Ok(Some((name, found)))
        }
        .await;
        handle.update(move |s, _| {
            s.flash = Flash::Idle;
            match result {
                Ok(Some((name, found))) => {
                    s.cancel_install();
                    s.page = crate::app::Page::Devices;
                    if !s.manager.found.contains(&found) {
                        s.manager.found.push(found.clone());
                    }
                    s.id = id;
                    s.device = Some(found);
                    s.opened(Port::Web, name);
                    s.notify(Tone::Good, "Settings restored, saved and verified.");
                }
                other => {
                    close(id);
                    s.install.stage = Stage::Reconnect(other.err());
                }
            }
        });
    });
}
