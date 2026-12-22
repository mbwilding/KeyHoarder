use super::{
    Backup,
    focus::{self, Bridge, Step},
};
use crate::{
    Package,
    restore::{Pending, Phase},
};

use super::refused;
use crate::web::{deadline, sleep};
use js_sys::{Promise, Reflect, Uint8Array};
use neuron_loader::{Image, Op, Stage, reply, script};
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

struct Link {
    port: SerialPort,
    reader: ReadableStreamDefaultReader,
    writer: WritableStreamDefaultWriter,
}

impl Link {
    async fn write(&self, bytes: &[u8]) -> Result<(), &'static str> {
        let chunk = Uint8Array::from(bytes);
        let write = self.writer.write_with_chunk(&chunk);
        JsFuture::from(Promise::race(&js_sys::Array::of2(&write, &deadline(5000))))
            .await
            .map(|_| ())
            .map_err(|_| "write failed or timed out")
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

    async fn close(self) {
        let _ = JsFuture::from(self.reader.cancel()).await;
        self.reader.release_lock();
        self.writer.release_lock();
        let _ = JsFuture::from(self.port.close()).await;
    }
}

#[derive(PartialEq)]
enum Port {
    Focus,
    Loader,
    KnownLoader,
}

async fn open((vendor, product): (u16, u16), mode: Port) -> Result<Link, String> {
    let serial = web_sys::window()
        .ok_or("No browser window.")?
        .navigator()
        .serial();
    let matches = |port: &SerialPort| {
        let info = port.get_info();
        (info.get_usb_vendor_id(), info.get_usb_product_id()) == (Some(vendor), Some(product))
    };
    let mut selected = None;
    if mode == Port::KnownLoader {
        let known: js_sys::Array = JsFuture::from(serial.get_ports())
            .await
            .map_or_else(|_| js_sys::Array::new(), JsCast::unchecked_into);
        let mut ports = known
            .iter()
            .filter_map(|p| p.dyn_into::<SerialPort>().ok())
            .filter(matches);
        selected = ports.next();
        if ports.next().is_some() {
            selected = None;
        }
    }
    let port = if let Some(port) = selected {
        port
    } else {
        let filter = SerialPortFilter::new();
        filter.set_usb_vendor_id(vendor);
        filter.set_usb_product_id(product);
        let options = SerialPortRequestOptions::new();
        options.set_filters(&[filter]);
        JsFuture::from(serial.request_port_with_options(&options))
            .await
            .map_err(|_| "No serial port was chosen.")?
            .unchecked_into()
    };
    if !matches(&port) {
        return Err("Wrong USB device.".into());
    }
    if mode != Port::KnownLoader {
        let known: js_sys::Array = JsFuture::from(serial.get_ports())
            .await
            .map_err(|_| "Cannot check for other keyboard ports.")?
            .unchecked_into();
        for other in known.iter() {
            let other: SerialPort = other.unchecked_into();
            if other == port {
                continue;
            }
            let info = other.get_info();
            if let (Some(v), Some(p)) = (info.get_usb_vendor_id(), info.get_usb_product_id())
                && crate::targets().any(|t| {
                    t.profile.driver == crate::Driver::FocusN2
                        && [(t.usb()), t.loader()].contains(&(v, p))
                })
            {
                return Err(
                    "Another compatible port is visible. Connect only one keyboard and try again."
                        .into(),
                );
            }
        }
    }
    let options = SerialOptions::new(115_200);
    if mode == Port::Focus {
        options.set_buffer_size(focus::MAX_FRAME as u32);
        options.set_data_bits(8);
        options.set_flow_control(FlowControlType::None);
        options.set_parity(ParityType::None);
        options.set_stop_bits(1);
    }
    JsFuture::from(port.open(&options))
        .await
        .map_err(|_| "Could not open the port. Close other configurators.")?;
    if mode == Port::Focus {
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

async fn program(
    link: &Link,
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
    loader: (u16, u16),
    image: &Image,
    progress: impl FnMut(Stage, usize, usize),
) -> Result<(), String> {
    let link = open(loader, Port::KnownLoader).await?;
    let result = program(&link, image, script(image), progress).await;
    link.close().await;
    result
}

struct Focus<'a> {
    link: &'a Link,
    progress: &'a mut dyn FnMut(Step),
    checkpoint: &'a mut dyn FnMut(&Pending) -> Result<(), String>,
    pending: Option<Pending>,
    writing: Option<&'static str>,
}

impl Bridge for Focus<'_> {
    async fn request(&mut self, packet: &[u8], seconds: u8) -> Result<String, String> {
        self.link.write(packet).await?;
        let timeout = sleep(i32::from(seconds) * 1000);
        let mut bytes = Vec::new();
        loop {
            bytes.extend(self.link.read(&timeout).await?);
            if let Some(answer) = focus::frame(&bytes, packet == b"help\n")? {
                return Ok(answer.to_owned());
            }
        }
    }

    fn milliseconds(&self) -> f64 {
        web_sys::window()
            .and_then(|w| w.performance())
            .map_or(f64::NAN, |p| p.now())
    }
    async fn pause(&self) {
        let _ = JsFuture::from(sleep(300)).await;
    }

    fn remember(&mut self, chip: [u32; 2], backup: &Backup) -> Result<(), String> {
        let pending = Pending::new(backup.target, chip, &backup.model)?;
        (self.checkpoint)(&pending)?;
        self.pending = Some(pending);
        Ok(())
    }
    fn progress(&mut self, step: Step) {
        if let Step::Writing(side, ..) = step {
            self.writing = Some(side);
        }
        (self.progress)(step);
    }
}

pub enum Failure {
    Stopped(String),
    RetryChooser(String),
    Recovery(String),
}

pub async fn scanners(
    package: &Package,
    backup: &Backup,
    mut progress: impl FnMut(Step),
    mut checkpoint: impl FnMut(&Pending) -> Result<(), String>,
) -> Result<Option<String>, Failure> {
    let (_, scanner) = package.focus(backup.target).map_err(Failure::Stopped)?;
    let link = open(backup.target.usb(), Port::Focus)
        .await
        .map_err(Failure::Stopped)?;
    let mut focus = Focus {
        link: &link,
        progress: &mut progress,
        checkpoint: &mut checkpoint,
        pending: None,
        writing: None,
    };
    let result = async {
        if let Err(reason) = focus::prepare(&mut focus, backup, scanner).await {
            return Err(match focus.writing {
                Some(side) => Failure::Recovery(format!(
                    "Stopped during the {side} scanner update. {reason} The Neuron is still on \
                    stock firmware."
                )),
                None => Failure::Stopped(reason),
            });
        }
        let mut pending = focus
            .pending
            .ok_or_else(|| Failure::Recovery("No session backup.".into()))?;
        pending.phase = Phase::Loader;
        (focus.checkpoint)(&pending).map_err(Failure::Recovery)?;
        let restart = link.write(b"upgrade.neuron\n").await;
        Ok(restart
            .err()
            .map(|_| "Restart unconfirmed. Continue only if the N2 loader appeared.".into()))
    }
    .await;
    link.close().await;
    result
}

pub async fn controller(
    package: &Package,
    pending: &mut Pending,
    progress: impl FnMut(Stage, usize, usize),
    checkpoint: impl Fn(&Pending) -> Result<(), String>,
) -> Result<(), Failure> {
    let target = pending
        .target()
        .filter(|_| pending.phase == Phase::Loader && pending.same_bundle())
        .ok_or_else(|| Failure::Recovery("The original firmware package is unavailable.".into()))?;
    let (image, _) = package.focus(target).map_err(Failure::Recovery)?;
    let ops = neuron_loader::stock_script(image).map_err(|e| Failure::Recovery(e.text().into()))?;
    let link = open(target.loader(), Port::Loader)
        .await
        .map_err(Failure::RetryChooser)?;
    let result = async {
        pending.phase = Phase::Programming;
        checkpoint(pending)?;
        program(&link, image, ops, progress).await?;
        pending.phase = Phase::Restore;
        checkpoint(pending)
    }
    .await;
    link.close().await;
    result.map_err(Failure::Recovery)
}
