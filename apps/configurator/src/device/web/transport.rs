use super::{bulk::Bulk, message, navigator};
use js_sys::{Array, Reflect};
use std::cell::RefCell;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{HidDevice, HidDeviceFilter, HidDeviceRequestOptions, HidInputReportEvent};

pub(super) type Reports = Closure<dyn FnMut(HidInputReportEvent)>;
type DeviceChange = Closure<dyn FnMut(JsValue)>;

thread_local! {
    static CONNECT: RefCell<Option<DeviceChange>> = const { RefCell::new(None) };
    static DISCONNECT: RefCell<Option<DeviceChange>> = const { RefCell::new(None) };
}

#[derive(Clone, PartialEq)]
pub(super) enum Device {
    Hid(HidDevice),
    Bulk(Bulk),
}

fn available(api: &str) -> bool {
    navigator()
        .and_then(|n| Reflect::get(&n, &api.into()).ok())
        .is_some_and(|v| {
            ["getDevices", "requestDevice"]
                .iter()
                .all(|key| Reflect::get(&v, &(*key).into()).is_ok_and(|f| f.is_function()))
        })
}

pub fn supported() -> bool {
    available("hid") || available("usb")
}

impl Device {
    pub fn bluetooth(&self) -> bool {
        let Self::Hid(device) = self else {
            return false;
        };
        device.collections().iter().any(|c| {
            let c: web_sys::HidCollectionInfo = c.unchecked_into();
            c.get_usage_page() == Some(config_protocol::USAGE_PAGE)
                && c.get_usage() == Some(config_protocol::USAGE)
                && [c.get_input_reports(), c.get_output_reports()]
                    .into_iter()
                    .all(|rs| {
                        rs.is_some_and(|rs| {
                            rs.iter()
                                .any(|r| r.get_report_id() == Some(config_protocol::BLE_ID))
                        })
                    })
        })
    }
    pub fn id(&self) -> (u16, u16) {
        match self {
            Self::Hid(d) => (d.vendor_id(), d.product_id()),
            Self::Bulk(d) => (d.device.vendor_id(), d.device.product_id()),
        }
    }

    pub fn product_name(&self) -> String {
        match self {
            Self::Hid(d) => d.product_name(),
            Self::Bulk(d) => d.device.product_name().unwrap_or_else(|| "Keyboard".into()),
        }
    }

    pub fn matches(&self, gone: &JsValue) -> bool {
        match self {
            Self::Hid(d) => JsValue::from(d.clone()) == *gone,
            Self::Bulk(d) => JsValue::from(d.device.clone()) == *gone,
        }
    }

    pub async fn listen(
        &self,
        receive: impl Fn(&[u8]) + 'static,
        failed: impl FnOnce(String) + 'static,
    ) -> Result<Option<Reports>, String> {
        match self {
            Self::Hid(device) => {
                if !device.opened() {
                    JsFuture::from(device.open()).await.map_err(message)?;
                }
                let bluetooth = self.bluetooth();
                let listener = Reports::new(move |event: HidInputReportEvent| {
                    if event.report_id()
                        != if bluetooth {
                            config_protocol::BLE_ID
                        } else {
                            0
                        }
                    {
                        return;
                    }
                    let data = event.data();
                    if bluetooth && data.byte_length() != config_protocol::BLE_REPORT {
                        return;
                    }
                    let bytes: Vec<u8> =
                        (0..data.byte_length()).map(|i| data.get_uint8(i)).collect();
                    receive(&bytes);
                });
                device.set_oninputreport(Some(listener.as_ref().unchecked_ref()));
                Ok(Some(listener))
            }
            Self::Bulk(link) => {
                link.open().await?;
                let link = link.clone();
                spawn_local(async move {
                    loop {
                        match link.read().await {
                            Ok(bytes) => receive(&bytes),
                            Err(why) => {
                                failed(why);
                                break;
                            }
                        }
                    }
                });
                Ok(None)
            }
        }
    }

    pub fn close(&self) {
        match self {
            Self::Hid(device) => {
                device.set_oninputreport(None);
                let _ = device.close();
            }
            Self::Bulk(link) => {
                let _ = link.device.close();
            }
        }
    }

    pub fn opened(&self) -> bool {
        match self {
            Self::Hid(device) => device.opened(),
            Self::Bulk(link) => link.device.opened(),
        }
    }

    pub async fn write(&self, frame: &mut [u8]) -> Result<(), String> {
        match self {
            Self::Hid(device) => {
                let sent = device
                    .send_report_with_u8_slice(
                        if frame.len() == config_protocol::BLE_REPORT {
                            config_protocol::BLE_ID
                        } else {
                            0
                        },
                        frame,
                    )
                    .map_err(message)?;
                JsFuture::from(sent).await.map_err(message)?;
                Ok(())
            }
            Self::Bulk(link) => link.write(frame).await,
        }
    }
}

pub(super) async fn choose(usb: Option<(u16, u16)>) -> Result<Device, String> {
    if !available("hid") {
        return Bulk::choose(usb).await.map(Device::Bulk);
    }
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
    Ok(Device::Hid(device))
}

pub(super) async fn granted() -> Result<Vec<Device>, String> {
    if !available("hid") {
        return Ok(Bulk::granted()
            .await?
            .into_iter()
            .map(Device::Bulk)
            .collect());
    }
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
        .map(Device::Hid)
        .collect())
}

pub(super) fn watch(added: impl Fn() + 'static, gone: impl Fn(JsValue) + 'static) {
    let Some(nav) = navigator() else { return };
    let connect = DeviceChange::new(move |_| added());
    let disconnect = DeviceChange::new(move |event: JsValue| {
        if let Ok(device) = Reflect::get(&event, &"device".into()) {
            gone(device);
        }
    });
    let on = Some(connect.as_ref().unchecked_ref());
    let off = Some(disconnect.as_ref().unchecked_ref());
    if available("hid") {
        nav.hid().set_onconnect(on);
        nav.hid().set_ondisconnect(off);
    } else if available("usb") {
        nav.usb().set_onconnect(on);
        nav.usb().set_ondisconnect(off);
    } else {
        return;
    }
    CONNECT.with(|c| *c.borrow_mut() = Some(connect));
    DISCONNECT.with(|d| *d.borrow_mut() = Some(disconnect));
}
