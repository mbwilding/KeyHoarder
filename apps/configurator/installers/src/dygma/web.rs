use super::focus;
use super::refused;
use crate::web::{deadline, sleep};
use dygma_neuron_loader::{Image, Op, Stage, reply, script};
use js_sys::{Promise, Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    FlowControlType, ParityType, ReadableStreamDefaultReader, SerialOptions, SerialOutputSignals,
    SerialPort, SerialPortFilter, SerialPortRequestOptions, WritableStreamDefaultWriter,
};

pub fn supported() -> bool {
    web_sys::window().is_some_and(|w| {
        Reflect::has(&w.navigator(), &JsValue::from_str("serial")).unwrap_or(false)
    })
}

pub(super) struct Link {
    port: SerialPort,
    reader: ReadableStreamDefaultReader,
    writer: WritableStreamDefaultWriter,
}

impl Link {
    pub(super) async fn request(&self, packet: &[u8], seconds: u8) -> Result<String, String> {
        self.write(packet).await?;
        let timeout = sleep(i32::from(seconds) * 1000);
        let mut bytes = Vec::new();
        loop {
            bytes.extend(self.read(&timeout).await?);
            if let Some(answer) = focus::frame(&bytes, packet == b"help\n")? {
                return Ok(answer.to_owned());
            }
        }
    }

    pub(super) fn milliseconds(&self) -> f64 {
        web_sys::window()
            .and_then(|w| w.performance())
            .map_or(f64::NAN, |p| p.now())
    }
    pub(super) async fn pause(&self) {
        let _ = JsFuture::from(sleep(300)).await;
    }

    pub(super) async fn write(&self, bytes: &[u8]) -> Result<(), &'static str> {
        let chunk = Uint8Array::from(bytes);
        let write = self.writer.write_with_chunk(&chunk);
        JsFuture::from(Promise::race(&js_sys::Array::of2(&write, &deadline(5000))))
            .await
            .map(|_| ())
            .map_err(|_| "write failed or timed out")
    }

    pub(super) async fn chunk(&mut self, seconds: u8) -> Result<Vec<u8>, String> {
        let timeout = sleep(i32::from(seconds) * 1000);
        self.read(&timeout).await.map_err(Into::into)
    }

    async fn read(&self, timeout: &Promise) -> Result<Vec<u8>, &'static str> {
        let race = Promise::race(&js_sys::Array::of2(&self.reader.read(), timeout));
        let chunk = JsFuture::from(race)
            .await
            .map_err(|_| "port lost or timed out")?;
        let value = Reflect::get(&chunk, &JsValue::from_str("value")).unwrap_or(JsValue::UNDEFINED);
        match value.dyn_into::<Uint8Array>() {
            Ok(bytes) if bytes.length() > 0 => Ok(bytes.to_vec()),
            _ => Err("no reply"),
        }
    }

    async fn ask(&self, text: &str, seconds: u8) -> Result<bool, &'static str> {
        self.write(text.as_bytes()).await?;
        let timeout = sleep(i32::from(seconds) * 1000);
        let mut held = Vec::new();
        loop {
            held.extend(self.read(&timeout).await?);
            if let Some(answer) = reply(&held) {
                return answer.map_err(|_| "unexpected reply");
            }
        }
    }

    pub(super) async fn close(self) {
        let _ = JsFuture::from(self.reader.cancel()).await;
        self.reader.release_lock();
        self.writer.release_lock();
        let _ = JsFuture::from(self.port.close()).await;
    }
}

fn compatible(port: &SerialPort) -> bool {
    let info = port.get_info();
    let (Some(v), Some(p)) = (info.get_usb_vendor_id(), info.get_usb_product_id()) else {
        return false;
    };
    crate::targets().any(|t| match t.profile.driver {
        crate::Driver::FocusN2 => [t.usb(), t.loader()].contains(&(v, p)),
        crate::Driver::FocusUf2 => t.usb() == (v, p),
        crate::Driver::Stm32Dfu => false,
    })
}

pub async fn check_before_restart() -> Result<(), &'static str> {
    if !supported() {
        return Err("Open this page in Chrome or Edge on a computer to update your keyboard.");
    }
    let serial = web_sys::window()
        .ok_or("No browser window.")?
        .navigator()
        .serial();
    let ports: js_sys::Array = JsFuture::from(serial.get_ports())
        .await
        .map_err(|_| "Couldn’t check connected keyboards. Try again.")?
        .unchecked_into();
    if ports
        .iter()
        .filter_map(|p| p.dyn_into::<SerialPort>().ok())
        .any(|p| compatible(&p))
    {
        return Err("Disconnect any other Defy keyboards and try again.");
    }
    Ok(())
}

pub(super) enum Port {
    Focus,
    Loader,
    Granted(SerialPort),
}

pub(super) async fn loader(id: (u16, u16), automatic: bool) -> Result<Link, super::stock::Failure> {
    use super::stock::Failure;
    if !automatic {
        return open(id, Port::Loader).await.map_err(Failure::RetryChooser);
    }
    let serial = web_sys::window()
        .ok_or(Failure::Permission)?
        .navigator()
        .serial();
    for _ in 0..16 {
        let Ok(list) = JsFuture::from(serial.get_ports()).await else {
            break;
        };
        let list: js_sys::Array = list.unchecked_into();
        let mut matches = list
            .iter()
            .filter_map(|p| p.dyn_into::<SerialPort>().ok())
            .filter(|port| {
                let info = port.get_info();
                (info.get_usb_vendor_id(), info.get_usb_product_id()) == (Some(id.0), Some(id.1))
            });
        if let Some(port) = matches.next() {
            if matches.next().is_some() {
                return Err(Failure::RetryChooser(
                    "Connect only the keyboard you want to update.".into(),
                ));
            }
            return open(id, Port::Granted(port))
                .await
                .map_err(Failure::RetryChooser);
        }
        let _ = JsFuture::from(sleep(250)).await;
    }
    Err(Failure::Permission)
}

pub(super) async fn open((vendor, product): (u16, u16), mode: Port) -> Result<Link, String> {
    let serial = web_sys::window()
        .ok_or("No browser window.")?
        .navigator()
        .serial();
    let matches = |port: &SerialPort| {
        let info = port.get_info();
        (info.get_usb_vendor_id(), info.get_usb_product_id()) == (Some(vendor), Some(product))
    };
    let focus = matches!(mode, Port::Focus);
    let port = if let Port::Granted(port) = mode {
        port
    } else {
        let filter = SerialPortFilter::new();
        filter.set_usb_vendor_id(vendor);
        filter.set_usb_product_id(product);
        let options = SerialPortRequestOptions::new();
        options.set_filters(&[filter]);
        JsFuture::from(serial.request_port_with_options(&options))
            .await
            .map_err(|_| "No keyboard was selected. Try connecting again.")?
            .unchecked_into()
    };
    if !matches(&port) {
        return Err("Wrong USB device.".into());
    }
    {
        let known: js_sys::Array = JsFuture::from(serial.get_ports())
            .await
            .map_err(|_| "Cannot check for other keyboard ports.")?
            .unchecked_into();
        for other in known.iter() {
            let other: SerialPort = other.unchecked_into();
            if other == port {
                continue;
            }
            if compatible(&other) {
                return Err("Connect only the keyboard you want to update and try again.".into());
            }
        }
    }
    let options = SerialOptions::new(115_200);
    if focus {
        options.set_buffer_size(focus::MAX_FRAME as u32);
        options.set_data_bits(8);
        options.set_flow_control(FlowControlType::None);
        options.set_parity(ParityType::None);
        options.set_stop_bits(1);
    }
    JsFuture::from(port.open(&options))
        .await
        .map_err(|_| "Close other keyboard apps and try connecting again.")?;
    if focus {
        let signals = SerialOutputSignals::new();
        signals.set_data_terminal_ready(true);
        if JsFuture::from(port.set_signals_with_signals(&signals))
            .await
            .is_err()
        {
            let _ = JsFuture::from(port.close()).await;
            return Err("Could not enable the stock serial connection.".into());
        }
    }
    let Ok(writer) = port.writable().get_writer() else {
        let _ = JsFuture::from(port.close()).await;
        return Err("The port cannot be written.".into());
    };
    let reader = port.readable().get_reader().unchecked_into();
    Ok(Link {
        port,
        reader,
        writer,
    })
}

pub(super) async fn program(
    link: &mut Link,
    image: &Image,
    ops: Vec<Op>,
    mut progress: impl FnMut(Stage, usize, usize),
) -> Result<(), String> {
    let total = image.bytes().len();
    let mut done = 0;
    for op in ops {
        match op {
            Op::Ask {
                text,
                expect,
                seconds,
                stage,
            } => {
                progress(stage, done, total);
                match link.ask(&text, seconds).await {
                    Ok(answer) if answer == expect => {}
                    Err("no reply" | "port lost or timed out") if stage == Stage::Start => {}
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

pub async fn update(
    id: (u16, u16),
    automatic: bool,
    image: &Image,
    progress: impl FnMut(Stage, usize, usize),
) -> Result<(), super::stock::Failure> {
    let mut link = loader(id, automatic).await?;
    let result = program(&mut link, image, script(image), progress).await;
    link.close().await;
    result.map_err(super::stock::Failure::Recovery)
}
