use super::Found;
use crate::app::{State, Tone};
use config_client::{Transport, gatt_uuid};
use config_protocol::{BLE_REPORT, REPORT, REPORT_DESCRIPTOR, gatt};
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JByteArray, JObject, JString, JValue},
};
use std::{io, sync::OnceLock, time::Duration};

static DEVICES: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();

pub fn bind(vm: JavaVM, devices: GlobalRef) {
    let _ = DEVICES.set((vm, devices));
}

fn java<T>(f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>) -> io::Result<T> {
    let (vm, devices) = DEVICES
        .get()
        .ok_or_else(|| io::Error::other("Android unavailable"))?;
    let mut env = vm
        .attach_current_thread_permanently()
        .map_err(io::Error::other)?;
    env.with_local_frame(16, |env| f(env, devices.as_obj()))
        .map_err(|err| {
            let exception = env.exception_occurred().ok();
            let _ = env.exception_clear();
            let message = exception.filter(|e| !e.is_null()).and_then(|e| {
                let msg = env
                    .call_method(&e, "getMessage", "()Ljava/lang/String;", &[])
                    .ok()?
                    .l()
                    .ok()?;
                Some(String::from(env.get_string(&JString::from(msg)).ok()?))
            });
            io::Error::other(message.unwrap_or_else(|| err.to_string()))
        })
}

fn usb_ids<'a>(env: &mut JNIEnv<'a>) -> jni::errors::Result<jni::objects::JIntArray<'a>> {
    let ids: Vec<_> = keyboards::ALL
        .iter()
        .filter(|b| !b.firmware.is_empty())
        .map(|b| (i32::from(b.usb_vendor) << 16) | i32::from(b.usb_product))
        .collect();
    let allowed = env.new_int_array(ids.len() as i32)?;
    env.set_int_array_region(&allowed, 0, &ids)?;
    Ok(allowed)
}

pub(super) fn scan() -> Result<Vec<Found>, String> {
    java(|env, bridge| {
        let allowed = usb_ids(env)?;
        let list = env
            .call_method(
                bridge,
                "usbDevices",
                "([I)[Ljava/lang/String;",
                &[JValue::Object(&allowed)],
            )?
            .l()?;
        let list = jni::objects::JObjectArray::from(list);
        let mut found = Vec::new();
        for i in 0..env.get_array_length(&list)? {
            let path = env.get_object_array_element(&list, i)?;
            let id = env
                .call_method(
                    bridge,
                    "usbId",
                    "(Ljava/lang/String;)I",
                    &[JValue::Object(&path)],
                )?
                .i()?;
            let usb = ((id >> 16) as u16, id as u16);
            if let Some(board) = keyboards::usb_candidates(usb).next() {
                found.push(Found {
                    path: String::from(env.get_string(&path.into())?).into(),
                    id: Some(usb),
                    bluetooth: false,
                    name: board.display_name.into(),
                });
            }
        }
        Ok(found)
    })
    .map_err(|e| e.to_string())
}

pub fn choose(handle: rune::AppHandle<State>, bluetooth: bool) {
    std::thread::spawn(move || {
        let result = java(|env, bridge| {
            let ids = usb_ids(env)?;
            let value = env
                .call_method(
                    bridge,
                    "choose",
                    "(Z[I)[Ljava/lang/String;",
                    &[JValue::Bool(bluetooth.into()), JValue::Object(&ids)],
                )?
                .l()?;
            if value.is_null() {
                return Ok(None);
            }
            let choice = jni::objects::JObjectArray::from(value);
            let path = env.get_object_array_element(&choice, 0)?;
            let name = env.get_object_array_element(&choice, 1)?;
            let path = String::from(env.get_string(&path.into())?);
            let name = String::from(env.get_string(&name.into())?);
            Ok(Some((path, name)))
        })
        .map_err(|e| e.to_string())
        .and_then(|choice| {
            let Some((path, name)) = choice else {
                return Ok(None);
            };
            if bluetooth {
                return Ok(Some(Found {
                    path: path.into(),
                    name,
                    bluetooth,
                    id: None,
                }));
            }
            scan()?
                .into_iter()
                .find(|d| d.path.to_str() == Some(&path))
                .map(Some)
                .ok_or_else(|| tr!("transport.choose_supported_keyboard").into())
        });
        handle.update(move |s, _| match result {
            Ok(Some(found)) => s.open_found(&found, true),
            Ok(None) => (),
            Err(why) => s.notify(Tone::Bad, why),
        });
    });
}

pub(super) struct Connection {
    link: GlobalRef,
    len: usize,
}

pub(super) fn connect(found: &Found) -> Result<Connection, String> {
    java(|env, bridge| {
        let path = env.new_string(found.path.to_string_lossy())?;
        let service = env.new_string(gatt_uuid(gatt::SERVICE))?;
        let channel = env.new_string(gatt_uuid(gatt::CHANNEL))?;
        let descriptor = env.byte_array_from_slice(REPORT_DESCRIPTOR)?;
        let link = env.call_method(bridge, "open",
            "(Ljava/lang/String;ZLjava/lang/String;Ljava/lang/String;[B)Lcom/keyhoarder/configurator/Link;",
            &[JValue::Object(&path), JValue::Bool(found.bluetooth.into()), JValue::Object(&service), JValue::Object(&channel), JValue::Object(&descriptor)])?.l()?;
        Ok(Connection { link: env.new_global_ref(link)?, len: if found.bluetooth { BLE_REPORT } else { REPORT } })
    }).map_err(|e| e.to_string())
}

impl Transport for Connection {
    fn bluetooth(&self) -> bool {
        self.len == BLE_REPORT
    }

    fn write(&mut self, frame: &[u8; REPORT]) -> io::Result<()> {
        java(|env, _| {
            let data = env.byte_array_from_slice(&frame[..self.len])?;
            env.call_method(&self.link, "write", "([B)V", &[JValue::Object(&data)])?;
            Ok(())
        })
    }

    fn read(&mut self, timeout: Duration) -> io::Result<Option<[u8; REPORT]>> {
        let ms = timeout.as_millis().clamp(1, i32::MAX as u128) as i32;
        let data = java(|env, _| {
            let value = env
                .call_method(&self.link, "read", "(I)[B", &[JValue::Int(ms)])?
                .l()?;
            if value.is_null() {
                return Ok(None);
            }
            env.convert_byte_array(JByteArray::from(value)).map(Some)
        })?;
        let Some(data) = data else { return Ok(None) };
        if data.len() != self.len {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut frame = [0; REPORT];
        frame[..self.len].copy_from_slice(&data);
        Ok(Some(frame))
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let _ = java(|env, _| env.call_method(&self.link, "close", "()V", &[])?.v());
    }
}
