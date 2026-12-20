//! Browser transport over WebHID. Browser objects are not `Send`, so they stay in thread locals
//! and the state holds plain data.

use super::Job;
use crate::app::State;
use crate::device::Port;
use config_client::{Incoming, Session};
use js_sys::{Array, Promise, Reflect};
use rune::AppHandle;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    HidConnectionEvent, HidDevice, HidDeviceFilter, HidDeviceRequestOptions, HidInputReportEvent,
};

type Reports = Closure<dyn FnMut(HidInputReportEvent)>;
type Removals = Closure<dyn FnMut(HidConnectionEvent)>;

thread_local! {
    static KEYBOARD: RefCell<Option<(HidDevice, Reports)>> = const { RefCell::new(None) };
    static DISCONNECT: RefCell<Option<Removals>> = const { RefCell::new(None) };
    static SESSION: RefCell<Session> = RefCell::new(Session::default());
    static REPLIES: RefCell<HashMap<u16, Vec<u8>>> = RefCell::new(HashMap::new());
    static QUEUE: RefCell<VecDeque<Job>> = const { RefCell::new(VecDeque::new()) };
    static RUNNING: Cell<bool> = const { Cell::new(false) };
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
        let result = open(handle.clone()).await;
        handle.update(move |s, _| match result {
            Ok(name) => s.opened(Port::Web, name),
            Err(why) => s.connect_failed(why),
        });
    });
}

async fn open(handle: AppHandle<State>) -> Result<String, String> {
    let hid = navigator().ok_or("This browser has no navigator.")?.hid();
    let filter = HidDeviceFilter::new();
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
    attach(handle, device).await
}

/// Opens a keyboard the page was already allowed to use, without the chooser. Used after a
/// firmware update, when the keyboard comes back as the same device.
pub async fn reopen(handle: AppHandle<State>) -> bool {
    let Some(navigator) = navigator() else {
        return false;
    };
    let Ok(known) = JsFuture::from(navigator.hid().get_devices()).await else {
        return false;
    };
    let known: Array = known.unchecked_into();
    let device = known.iter().find_map(|d| {
        let device: HidDevice = d.dyn_into().ok()?;
        let ours = device.collections().iter().any(|c| {
            let c: web_sys::HidCollectionInfo = c.unchecked_into();
            (c.get_usage_page(), c.get_usage())
                == (
                    Some(config_protocol::USAGE_PAGE),
                    Some(config_protocol::USAGE),
                )
        });
        let board = &keyboards::DYGMA_DEFY;
        let same =
            (device.vendor_id(), device.product_id()) == (board.usb_vendor, board.usb_product);
        (ours && same).then_some(device)
    });
    let Some(device) = device else { return false };
    match attach(handle.clone(), device).await {
        Ok(name) => {
            handle.update(move |s, _| s.opened(Port::Web, name));
            true
        }
        Err(_) => false,
    }
}

async fn attach(handle: AppHandle<State>, device: HidDevice) -> Result<String, String> {
    if !device.opened() {
        JsFuture::from(device.open()).await.map_err(message)?;
    }
    SESSION.with(|s| *s.borrow_mut() = Session::default());
    REPLIES.with(|p| p.borrow_mut().clear());
    QUEUE.with(|q| q.borrow_mut().clear());
    let listener = Reports::new(move |event: HidInputReportEvent| {
        let data = event.data();
        let bytes: Vec<u8> = (0..data.byte_length()).map(|i| data.get_uint8(i)).collect();
        match SESSION.with(|s| s.borrow_mut().accept(&bytes)) {
            Some(Incoming::Reply { id, bytes }) => {
                REPLIES.with(|p| p.borrow_mut().insert(id, bytes));
            }
            Some(Incoming::Event(event)) => handle.update(move |s, _| s.device_event(event)),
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
    KEYBOARD.with(|k| *k.borrow_mut() = Some((device, listener)));
    Ok(name)
}

pub fn close() {
    QUEUE.with(|q| q.borrow_mut().clear());
    if let Some((device, _)) = KEYBOARD.with(|k| k.borrow_mut().take()) {
        device.set_oninputreport(None);
        let _ = device.close();
    }
}

async fn call(message_bytes: &[u8], timeout_ms: u32) -> Result<Vec<u8>, String> {
    let device = KEYBOARD
        .with(|k| k.borrow().as_ref().map(|(d, _)| d.clone()))
        .ok_or("No keyboard is open.")?;
    let (id, frames) = SESSION
        .with(|s| s.borrow_mut().frames_raw(message_bytes))
        .map_err(|e| e.to_string())?;
    for mut frame in frames {
        let sent = device
            .send_report_with_u8_slice(0, &mut frame)
            .map_err(message)?;
        JsFuture::from(sent).await.map_err(message)?;
    }
    for _ in 0..timeout_ms / 2 {
        if let Some(bytes) = REPLIES.with(|p| p.borrow_mut().remove(&id)) {
            return Ok(bytes);
        }
        let _ = JsFuture::from(sleep(2)).await;
    }
    Err("The keyboard did not answer in time.".into())
}

/// Queues a job. One task drains the queue, so replies keep the order of the requests.
pub fn send(handle: AppHandle<State>, job: Job) {
    QUEUE.with(|q| q.borrow_mut().push_back(job));
    if RUNNING.replace(true) {
        return;
    }
    spawn_local(async move {
        while let Some(job) = QUEUE.with(|q| q.borrow_mut().pop_front()) {
            let reply = call(&job.message, job.timeout_ms).await;
            let then = job.then;
            handle.update(move |s, _| then(s, reply));
        }
        RUNNING.set(false);
    });
}

pub fn watch_disconnects(handle: AppHandle<State>) {
    let Some(navigator) = navigator() else { return };
    if !supported() {
        return;
    }
    let closure = Removals::new(move |event: HidConnectionEvent| {
        let gone = event.device();
        let ours = KEYBOARD.with(|k| {
            k.borrow()
                .as_ref()
                .is_some_and(|(d, _)| JsValue::from(d) == JsValue::from(&gone))
        });
        if ours {
            handle.update(|s, _| s.disconnected("The keyboard was disconnected."));
        }
    });
    navigator
        .hid()
        .set_ondisconnect(Some(closure.as_ref().unchecked_ref()));
    DISCONNECT.with(|d| *d.borrow_mut() = Some(closure));
}
