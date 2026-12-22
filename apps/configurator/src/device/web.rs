//! Browser transport over WebHID. Browser objects are not `Send`, so they stay in thread locals
//! and the state holds plain data.

use super::{Found, Job};
use crate::app::State;
use crate::device::Port;
use config_client::{Incoming, Session};
use js_sys::{Array, Promise, Reflect};
use rune::AppHandle;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    HidConnectionEvent, HidDevice, HidDeviceFilter, HidDeviceRequestOptions, HidInputReportEvent,
};

type Reports = Closure<dyn FnMut(HidInputReportEvent)>;
type DeviceChange = Closure<dyn FnMut(HidConnectionEvent)>;

struct Connection {
    device: HidDevice,
    _reports: Reports,
    session: Rc<RefCell<Session>>,
    replies: Rc<RefCell<HashMap<u16, Vec<u8>>>>,
    queue: RefCell<VecDeque<Job>>,
    running: Cell<bool>,
}

thread_local! {
    static GRANTED: RefCell<Vec<HidDevice>> = const {RefCell::new(Vec::new())};
    static CONNECTIONS: RefCell<HashMap<usize,Rc<Connection>>> = RefCell::new(HashMap::new());
    static CONNECT: RefCell<Option<DeviceChange>> = const { RefCell::new(None) };
    static DISCONNECT: RefCell<Option<DeviceChange>> = const { RefCell::new(None) };
}

fn identify(d: &HidDevice) -> Found {
    let slot = GRANTED.with(|devices| {
        let mut devices = devices.borrow_mut();
        if let Some(i) = devices.iter().position(|other| other == d) {
            return i;
        }
        devices.push(d.clone());
        devices.len() - 1
    });
    let id = (d.vendor_id(), d.product_id());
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

pub fn supported() -> bool {
    navigator().is_some_and(|n| Reflect::has(&n, &JsValue::from_str("hid")).unwrap_or(false))
}

fn message(error: JsValue) -> String {
    error
        .dyn_ref::<js_sys::Error>()
        .map(|e| String::from(e.message()))
        .or_else(|| error.as_string())
        .unwrap_or_else(|| format!("{error:?}"))
}

fn sleep(ms: i32) -> Promise {
    Promise::new(&mut |done, _| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&done, ms);
        }
    })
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
        return Err("Use desktop Chrome or Edge to connect with WebHID.".into());
    }
    choose(Some(usb)).await
}

async fn choose(usb: Option<(u16, u16)>) -> Result<Found, String> {
    let hid = navigator().ok_or("This browser has no navigator.")?.hid();
    let filter = HidDeviceFilter::new();
    if let Some((vendor, product)) = usb {
        filter.set_vendor_id(vendor.into());
        filter.set_product_id(product);
    }
    filter.set_usage_page(config_protocol::USAGE_PAGE);
    filter.set_usage(config_protocol::USAGE);
    let options = HidDeviceRequestOptions::new(&[filter]);
    let picked: Array = JsFuture::from(hid.request_device(&options))
        .await
        .map_err(message)?
        .unchecked_into();
    let device: HidDevice = picked
        .get(0)
        .dyn_into()
        .map_err(|_| "No keyboard was chosen.".to_string())?;
    let found = identify(&device);
    if usb.is_some() && found.id != usb {
        return Err("Choose the keyboard used for installation.".into());
    }
    Ok(found)
}

async fn granted() -> Result<Vec<HidDevice>, String> {
    let hid = navigator().ok_or("This browser has no navigator.")?.hid();
    let known: Array = JsFuture::from(hid.get_devices())
        .await
        .map_err(message)?
        .unchecked_into();
    Ok(known
        .iter()
        .filter_map(|d| d.dyn_into::<HidDevice>().ok())
        .filter(|device| {
            device.collections().iter().any(|c| {
                let c: web_sys::HidCollectionInfo = c.unchecked_into();
                (c.get_usage_page(), c.get_usage())
                    == (
                        Some(config_protocol::USAGE_PAGE),
                        Some(config_protocol::USAGE),
                    )
            })
        })
        .collect())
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
    let device = known
        .into_iter()
        .find(|device| (device.vendor_id(), device.product_id()) == usb);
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

async fn attach(handle: AppHandle<State>, key: usize, device: HidDevice) -> Result<String, String> {
    if !device.opened() {
        JsFuture::from(device.open()).await.map_err(message)?;
    }
    let session = Rc::new(RefCell::new(Session::default()));
    let replies = Rc::new(RefCell::new(HashMap::new()));
    let decoder = session.clone();
    let inbox = replies.clone();
    let listener = Reports::new(move |event: HidInputReportEvent| {
        let data = event.data();
        let bytes: Vec<u8> = (0..data.byte_length()).map(|i| data.get_uint8(i)).collect();
        match decoder.borrow_mut().accept(&bytes) {
            Some(Incoming::Reply { id, bytes }) => {
                inbox.borrow_mut().insert(id, bytes);
            }
            Some(Incoming::Event(event)) => {
                handle.update(move |s, _| s.route(key, move |s| s.device_event(event)))
            }
            None => {}
        }
    });
    device.set_oninputreport(Some(listener.as_ref().unchecked_ref()));
    let name = format!(
        "{} {:04x}:{:04x}",
        device.product_name(),
        device.vendor_id(),
        device.product_id()
    );
    let link = Rc::new(Connection {
        device,
        _reports: listener,
        session,
        replies,
        queue: RefCell::default(),
        running: Cell::new(false),
    });
    CONNECTIONS.with(|all| all.borrow_mut().insert(key, link));
    Ok(name)
}

pub fn close(key: usize) {
    if let Some(link) = CONNECTIONS.with(|all| all.borrow_mut().remove(&key)) {
        link.queue.borrow_mut().clear();
        link.device.set_oninputreport(None);
        let _ = link.device.close();
    }
}

async fn call(link: &Connection, message_bytes: &[u8], timeout_ms: u32) -> Result<Vec<u8>, String> {
    let device = &link.device;
    let (id, frames) = link
        .session
        .borrow_mut()
        .frames_raw(message_bytes)
        .map_err(|e| e.to_string())?;
    for mut frame in frames {
        let sent = device
            .send_report_with_u8_slice(0, &mut frame)
            .map_err(message)?;
        JsFuture::from(sent).await.map_err(message)?;
    }
    for _ in 0..timeout_ms / 2 {
        if let Some(bytes) = link.replies.borrow_mut().remove(&id) {
            return Ok(bytes);
        }
        let _ = JsFuture::from(sleep(2)).await;
    }
    Err("The keyboard did not answer in time.".into())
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
    let Some(navigator) = navigator() else { return };
    if !supported() {
        return;
    }
    let added = handle.clone();
    let connect = DeviceChange::new(move |_| scan(added.clone(), true));
    navigator
        .hid()
        .set_onconnect(Some(connect.as_ref().unchecked_ref()));
    CONNECT.with(|c| *c.borrow_mut() = Some(connect));
    let closure = DeviceChange::new(move |event: HidConnectionEvent| {
        let gone = event.device();
        let key = CONNECTIONS.with(|all| {
            all.borrow()
                .iter()
                .find_map(|(&key, link)| (link.device == gone).then_some(key))
        });
        if let Some(key) = key {
            handle.update(move |s, _| {
                s.route(key, |s| s.disconnected("The keyboard was disconnected."))
            });
        }
        scan(handle.clone(), false);
    });
    navigator
        .hid()
        .set_ondisconnect(Some(closure.as_ref().unchecked_ref()));
    DISCONNECT.with(|d| *d.borrow_mut() = Some(closure));
}

async fn restore_device(usb: (u16, u16), ask: bool) -> Result<Option<HidDevice>, String> {
    if ask {
        let found = choose_installed(usb).await?;
        return Ok(GRANTED.with(|list| list.borrow().get(found.slot).cloned()));
    }
    for _ in 0..8 {
        let _ = JsFuture::from(sleep(400)).await;
        let mut matching = granted()
            .await?
            .into_iter()
            .filter(|d| (d.vendor_id(), d.product_id()) == usb);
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
