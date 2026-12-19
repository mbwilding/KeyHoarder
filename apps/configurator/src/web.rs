//! Browser device access: WebHID for the running keyboard and Web Serial for the N2 loader.
//! Browser objects are not `Send`, so they stay in this thread and the state holds plain data.

use crate::device::{APPLICATION, LOADER, LOADER_PROBE, LoaderReply, VENDOR, loader_reply};
use crate::{Link, State};
use config_client::{Incoming, Session};
use config_protocol::{Request, Response, Table};
use js_sys::{Array, Promise, Reflect, Uint8Array};
use rune::AppHandle;
use std::cell::RefCell;
use std::collections::HashMap;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    HidConnectionEvent, HidDevice, HidDeviceFilter, HidDeviceRequestOptions, HidInputReportEvent,
    ReadableStreamDefaultReader, SerialOptions, SerialPort, SerialPortFilter,
    SerialPortRequestOptions, WritableStreamDefaultWriter,
};

type Reports = Closure<dyn FnMut(HidInputReportEvent)>;
type Removals = Closure<dyn FnMut(HidConnectionEvent)>;

thread_local! {
    static KEYBOARD: RefCell<Option<(HidDevice, Reports)>> = const { RefCell::new(None) };
    static DISCONNECT: RefCell<Option<Removals>> = const { RefCell::new(None) };
    static SESSION: RefCell<Session> = RefCell::new(Session::default());
    static PENDING: RefCell<HashMap<u16, Vec<u8>>> = RefCell::new(HashMap::new());
}

fn navigator() -> Option<web_sys::Navigator> {
    web_sys::window().map(|w| w.navigator())
}

fn has(name: &str) -> bool {
    navigator().is_some_and(|n| Reflect::has(&n, &JsValue::from_str(name)).unwrap_or(false))
}

pub fn hid_link() -> Link {
    if has("hid") {
        Link::Idle
    } else {
        Link::Unsupported
    }
}

pub fn serial_link() -> Link {
    if has("serial") {
        Link::Idle
    } else {
        Link::Unsupported
    }
}

fn message(error: JsValue) -> String {
    error
        .dyn_ref::<js_sys::Error>()
        .map(|e| String::from(e.message()))
        .or_else(|| error.as_string())
        .unwrap_or_else(|| format!("{error:?}"))
}

pub fn connect_keyboard(handle: AppHandle<State>) {
    spawn_local(async move {
        let result = open_keyboard(handle.clone()).await;
        handle.update(move |s, _| match result {
            Ok(name) => {
                s.note(format!("Opened {name}"));
                s.keyboard = Link::Connected(name);
            }
            Err(why) => s.keyboard = Link::Failed(why),
        });
    });
}

async fn open_keyboard(handle: AppHandle<State>) -> Result<String, String> {
    let hid = navigator().ok_or("no navigator")?.hid();
    let filter = HidDeviceFilter::new();
    filter.set_vendor_id(u32::from(VENDOR));
    filter.set_usage_page(config_protocol::USAGE_PAGE);
    let options = HidDeviceRequestOptions::new(&[filter]);
    let picked: Array = JsFuture::from(hid.request_device(&options))
        .await
        .map_err(message)?
        .unchecked_into();
    let device: HidDevice = picked
        .get(0)
        .dyn_into()
        .map_err(|_| "No keyboard was chosen.".to_string())?;
    if !device.opened() {
        JsFuture::from(device.open()).await.map_err(message)?;
    }
    SESSION.with(|s| *s.borrow_mut() = Session::default());
    PENDING.with(|p| p.borrow_mut().clear());
    let reports = handle.clone();
    let listener = Reports::new(move |event: HidInputReportEvent| {
        let data = event.data();
        let bytes: Vec<u8> = (0..data.byte_length()).map(|i| data.get_uint8(i)).collect();
        match SESSION.with(|s| s.borrow_mut().accept(&bytes)) {
            Some(Incoming::Reply { id, bytes }) => {
                PENDING.with(|p| p.borrow_mut().insert(id, bytes));
            }
            Some(Incoming::Event(event)) => reports.update(move |s, _| s.config_event(event)),
            None => {}
        }
    });
    device.set_oninputreport(Some(listener.as_ref().unchecked_ref()));
    let name = format!(
        "{} {:04x}:{:04x}{}",
        device.product_name(),
        device.vendor_id(),
        device.product_id(),
        if device.product_id() == APPLICATION {
            ""
        } else {
            ", unexpected product"
        }
    );
    KEYBOARD.with(|k| *k.borrow_mut() = Some((device, listener)));
    describe(handle);
    Ok(name)
}

async fn call(request: &Request<'_>, timeout_ms: u32) -> Result<Vec<u8>, String> {
    let device = KEYBOARD
        .with(|k| k.borrow().as_ref().map(|(d, _)| d.clone()))
        .ok_or("No keyboard is open.")?;
    let (id, frames) = SESSION
        .with(|s| s.borrow_mut().frames(request))
        .map_err(|e| e.to_string())?;
    for mut frame in frames {
        let sent = device
            .send_report_with_u8_slice(0, &mut frame)
            .map_err(message)?;
        JsFuture::from(sent).await.map_err(message)?;
    }
    for _ in 0..timeout_ms / 5 {
        if let Some(bytes) = PENDING.with(|p| p.borrow_mut().remove(&id)) {
            return Ok(bytes);
        }
        let _ = JsFuture::from(sleep(5)).await;
    }
    Err("The keyboard did not answer.".into())
}

/// Runs a request and hands the decoded reply to `apply` on the UI thread.
fn request(
    handle: AppHandle<State>,
    request: Request<'static>,
    timeout_ms: u32,
    apply: impl FnOnce(&mut State, Response<'_>) + Send + 'static,
) {
    spawn_local(async move {
        let result = call(&request, timeout_ms).await;
        handle.update(move |s, _| match result {
            Ok(bytes) => match config_protocol::decode::<Response<'_>>(&bytes) {
                Some(Response::Rejected(reason)) => s.status = format!("Rejected: {reason:?}"),
                Some(response) => apply(s, response),
                None => s.status = "Malformed reply".into(),
            },
            Err(why) => s.status = why,
        });
    });
}

fn describe(handle: AppHandle<State>) {
    let next = handle.clone();
    request(handle, Request::Describe, 2000, move |s, response| {
        if let Response::Description(d) = response {
            s.device = Some(config_client::Device {
                protocol: d.protocol,
                firmware: d.firmware.into(),
                keyboard: d.keyboard.into(),
                rows: d.rows,
                columns: d.columns,
                layers: d.layers,
                scalars: d.scalars,
                tables: d.tables,
                layer_name_bytes: d.layer_name_bytes,
            });
            s.note(format!(
                "{} {} protocol {}",
                d.keyboard, d.firmware, d.protocol
            ));
            load_layer(next, s.edit_layer, s.layer_keys());
        }
    });
}

pub fn load_layer(handle: AppHandle<State>, layer: u8, count: usize) {
    let offset = (usize::from(layer) * count * 2) as u16;
    let names = handle.clone();
    request(
        handle,
        Request::ReadTable {
            table: Table::Keys,
            offset,
            len: (count * 2) as u16,
        },
        2000,
        move |s, response| {
            if let Response::Table(data) = response {
                s.keys = data
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|w| u16::from_le_bytes(*w))
                    .collect();
            }
        },
    );
    request(
        names,
        Request::ReadLayerName { layer },
        2000,
        |s, response| {
            if let Response::LayerName(name) = response {
                s.name = rune::TextEdit::new(name);
            }
        },
    );
}

pub fn write_key(handle: AppHandle<State>, position: usize, code: u16, layer: u8, count: usize) {
    let data: &'static [u8] = Box::leak(Box::new(code.to_le_bytes()));
    let reload = handle.clone();
    request(
        handle,
        Request::WriteTable {
            table: Table::Keys,
            offset: (position * 2) as u16,
            data,
        },
        2000,
        move |s, response| {
            if response == Response::Done {
                s.status = format!("Key set to {code}. Live now; save to keep it.");
                load_layer(reload, layer, count);
            }
        },
    );
}

pub fn write_layer_name(handle: AppHandle<State>, layer: u8, name: String) {
    let name: &'static str = Box::leak(name.into_boxed_str());
    request(
        handle,
        Request::WriteLayerName { layer, name },
        2000,
        |s, response| {
            if response == Response::Done {
                s.status = "Layer name set. Save to keep it.".into();
            }
        },
    );
}

pub fn save(handle: AppHandle<State>) {
    request(handle, Request::Save, 10000, |s, response| {
        if let Response::Save(state) = response {
            s.status = format!("Save: {state:?}");
        }
    });
}

pub fn watch_disconnects(handle: AppHandle<State>) {
    let Some(navigator) = navigator() else { return };
    if !has("hid") {
        return;
    }
    let closure = Removals::new(move |event: HidConnectionEvent| {
        let gone = event.device();
        let ours = KEYBOARD.with(|k| {
            let mut k = k.borrow_mut();
            let matched = k
                .as_ref()
                .is_some_and(|(d, _)| JsValue::from(d) == JsValue::from(&gone));
            if matched {
                *k = None;
            }
            matched
        });
        if ours {
            handle.update(|s, _| {
                s.keyboard = Link::Idle;
                s.layer = None;
                s.note("Keyboard disconnected".into());
            });
        }
    });
    navigator
        .hid()
        .set_ondisconnect(Some(closure.as_ref().unchecked_ref()));
    DISCONNECT.with(|d| *d.borrow_mut() = Some(closure));
}

pub fn identify_loader(handle: AppHandle<State>) {
    spawn_local(async move {
        let result = probe_loader().await;
        handle.update(move |s, _| match result {
            Ok(LoaderReply::Ack) => {
                s.note("Loader matched the historical N2 code".into());
                s.loader = Link::Connected("Historical N2 loader confirmed by CRC".into());
            }
            Ok(LoaderReply::Err) => {
                s.note("Loader answered but the code CRC differs".into());
                s.loader = Link::Connected("Loader answered, code CRC differs".into());
            }
            Err(why) => s.loader = Link::Failed(why),
        });
    });
}

fn sleep(ms: i32) -> Promise {
    Promise::new(&mut |done, _| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&done, ms);
        }
    })
}

async fn probe_loader() -> Result<LoaderReply, String> {
    let serial = navigator().ok_or("no navigator")?.serial();
    let filter = SerialPortFilter::new();
    filter.set_usb_vendor_id(VENDOR);
    filter.set_usb_product_id(LOADER);
    let options = SerialPortRequestOptions::new();
    options.set_filters(&[filter]);
    let port: SerialPort = JsFuture::from(serial.request_port_with_options(&options))
        .await
        .map_err(message)?
        .dyn_into()
        .map_err(|_| "No loader port was chosen.".to_string())?;
    JsFuture::from(port.open(&SerialOptions::new(115_200)))
        .await
        .map_err(message)?;
    let result = exchange(&port).await;
    let _ = JsFuture::from(port.close()).await;
    result
}

async fn exchange(port: &SerialPort) -> Result<LoaderReply, String> {
    let writer: WritableStreamDefaultWriter = port.writable().get_writer().map_err(message)?;
    let request = Uint8Array::from(LOADER_PROBE.as_bytes());
    let sent = JsFuture::from(writer.write_with_chunk(&request)).await;
    writer.release_lock();
    sent.map_err(message)?;
    let reader: ReadableStreamDefaultReader = port.readable().get_reader().unchecked_into();
    let mut reply = Vec::new();
    let deadline = sleep(2000);
    let outcome = loop {
        let race = Promise::race(&Array::of2(&reader.read(), &deadline));
        let chunk = match JsFuture::from(race).await {
            Ok(chunk) => chunk,
            Err(e) => break Err(message(e)),
        };
        if chunk.is_undefined() {
            break Err("The loader did not answer within two seconds.".into());
        }
        if Reflect::get(&chunk, &"done".into()).is_ok_and(|d| d.is_truthy()) {
            break Err("The loader closed the port.".into());
        }
        let value = Reflect::get(&chunk, &"value".into()).map_err(message)?;
        reply.extend(Uint8Array::new(&value).to_vec());
        if let Some(answer) = loader_reply(&reply) {
            break Ok(answer);
        }
        if reply.len() >= 5 {
            break Err(format!(
                "Unexpected loader reply {:?}",
                String::from_utf8_lossy(&reply)
            ));
        }
    };
    let _ = JsFuture::from(reader.cancel()).await;
    reader.release_lock();
    outcome
}
