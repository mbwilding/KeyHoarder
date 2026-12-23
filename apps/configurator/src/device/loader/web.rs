use crate::app::{Flash, State};
use firmware_installer::dygma::stock::Failure;
use firmware_installer::dygma::web;
use firmware_installer::web::sleep;
use neuron_loader::Image;
use rune::AppHandle;
use std::sync::Arc;
use wasm_bindgen_futures::{JsFuture, spawn_local};
pub use web::supported;

pub fn install(
    image: Arc<Image>,
    handle: AppHandle<State>,
    usb: (u16, u16),
    loader: (u16, u16),
    automatic: bool,
) {
    spawn_local(async move {
        let report = handle.clone();
        let result = web::update(loader, automatic, &image, move |stage, done, total| {
            report.update(move |s, _| s.flash_progress(stage, done, total));
        })
        .await;
        let result = match result {
            Ok(()) => Ok(()),
            Err(Failure::Stopped(why) | Failure::Recovery(why)) => Err(why),
            Err(reason) => {
                let error = match reason {
                    Failure::RetryChooser(why) => Some(why),
                    _ => None,
                };
                return handle.update(move |s, _| s.flash = Flash::Port { usb, loader, error });
            }
        };
        let ok = result.is_ok();
        handle.update(move |s, _| s.flashed(result, false));
        if !ok {
            return;
        }
        // The keyboard comes back as the device the page may already use.
        for _ in 0..10 {
            let _ = JsFuture::from(sleep(1000)).await;
            if crate::device::web::reopen(handle.clone(), usb).await {
                return;
            }
        }
        handle.update(|s, _| {
            if s.flash == Flash::Restarting {
                s.flash = Flash::Idle;
                s.flash_before = None;
                s.go(crate::app::Page::Devices);
                s.notify(crate::app::Tone::Info, "Firmware installed. Select Connect USB to reconnect. Settings haven’t been checked.");
            }
        });
    });
}
