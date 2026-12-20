//! Browser install over Web Serial. The port chooser needs a click, so this starts from one.

use super::refused;
use crate::app::State;
use js_sys::{Promise, Reflect, Uint8Array};
use neuron_loader::{Image, Op, PRODUCT_ID, Stage, VENDOR_ID, reply, script};
use rune::AppHandle;
use std::sync::Arc;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    ReadableStreamDefaultReader, SerialOptions, SerialPort, SerialPortFilter,
    SerialPortRequestOptions, WritableStreamDefaultWriter,
};

pub fn supported() -> bool {
    web_sys::window().is_some_and(|w| {
        Reflect::has(&w.navigator(), &JsValue::from_str("serial")).unwrap_or(false)
    })
}

fn sleep(ms: i32) -> Promise {
    Promise::new(&mut |done, _| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&done, ms);
        }
    })
}

struct Link {
    reader: ReadableStreamDefaultReader,
    writer: WritableStreamDefaultWriter,
    /// Bytes read past the last frame.
    held: Vec<u8>,
}

impl Link {
    async fn write(&self, bytes: &[u8]) -> Result<(), &'static str> {
        let chunk = Uint8Array::from(bytes);
        JsFuture::from(self.writer.write_with_chunk(&chunk))
            .await
            .map(|_| ())
            .map_err(|_| "write failed")
    }

    async fn ask(&mut self, text: &str, seconds: u8) -> Result<bool, &'static str> {
        self.write(text.as_bytes()).await?;
        let timeout = sleep(i32::from(seconds) * 1000);
        loop {
            match reply(&self.held) {
                Some(Ok(acknowledged)) => {
                    self.held.clear();
                    return Ok(acknowledged);
                }
                Some(Err(())) => return Err("unexpected reply"),
                None => {}
            }
            let race = Promise::race(&js_sys::Array::of2(&self.reader.read(), &timeout));
            let chunk = JsFuture::from(race).await.map_err(|_| "port lost")?;
            let value =
                Reflect::get(&chunk, &JsValue::from_str("value")).unwrap_or(JsValue::UNDEFINED);
            match value.dyn_into::<Uint8Array>() {
                Ok(bytes) => self.held.extend(bytes.to_vec()),
                Err(_) => return Err("no reply"),
            }
        }
    }
}

async fn run(image: &Image, handle: &AppHandle<State>) -> Result<(), String> {
    let nothing = |what: &str| format!("{what} Nothing was erased.");
    let serial = web_sys::window()
        .ok_or_else(|| nothing("This page has no window."))?
        .navigator()
        .serial();
    let filter = SerialPortFilter::new();
    filter.set_usb_vendor_id(VENDOR_ID);
    filter.set_usb_product_id(PRODUCT_ID);
    let options = SerialPortRequestOptions::new();
    options.set_filters(&[filter]);
    // A loader port allowed on an earlier update is used without asking again.
    let known: js_sys::Array = JsFuture::from(serial.get_ports())
        .await
        .map_or_else(|_| js_sys::Array::new(), JsCast::unchecked_into);
    let allowed = known.iter().find_map(|p| {
        let port: SerialPort = p.dyn_into().ok()?;
        let info = port.get_info();
        ((info.get_usb_vendor_id(), info.get_usb_product_id())
            == (Some(VENDOR_ID), Some(PRODUCT_ID)))
            .then_some(port)
    });
    let port: SerialPort = match allowed {
        Some(port) => port,
        None => JsFuture::from(serial.request_port_with_options(&options))
            .await
            .map_err(|_| nothing("No loader port was chosen."))?
            .unchecked_into(),
    };
    JsFuture::from(port.open(&SerialOptions::new(115_200)))
        .await
        .map_err(|_| nothing("The loader port did not open."))?;
    let mut link = Link {
        reader: port.readable().get_reader().unchecked_into(),
        writer: port
            .writable()
            .get_writer()
            .map_err(|_| nothing("The loader port cannot be written."))?,
        held: Vec::new(),
    };
    let total = image.bytes().len();
    let mut done = 0;
    for op in script(image) {
        match op {
            Op::Ask {
                text,
                expect,
                seconds,
                stage,
            } => {
                handle.update(move |s, _| s.flash_progress(stage, done, total));
                match link.ask(&text, seconds).await {
                    Ok(answer) if answer == expect => {}
                    Err(_) if stage == Stage::Start => {}
                    Ok(_) => return Err(refused(stage, "refused")),
                    Err(why) => return Err(refused(stage, why)),
                }
            }
            Op::Data(range) => {
                for part in image.bytes()[range.clone()].chunks(200) {
                    link.write(part)
                        .await
                        .map_err(|why| refused(Stage::Write, why))?;
                }
                done = range.end;
            }
            Op::Settle => {
                let _ = JsFuture::from(sleep(300)).await;
            }
        }
    }
    Ok(())
}

/// Asks for the loader's port and installs through it. Call from a click.
pub fn install(image: Arc<Image>, handle: AppHandle<State>) {
    spawn_local(async move {
        let result = run(&image, &handle).await;
        let ok = result.is_ok();
        handle.update(move |s, _| s.flashed(result, false));
        if !ok {
            return;
        }
        // The keyboard comes back as the device the page may already use.
        for _ in 0..10 {
            let _ = JsFuture::from(sleep(1000)).await;
            if crate::device::web::reopen(handle.clone()).await {
                return;
            }
        }
    });
}
