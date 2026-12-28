use crate::app::{Flash, State, flash::Payload};
use firmware_installer::Target;
use firmware_installer::dygma::{halves, stock::Failure, web};
use firmware_installer::web::sleep;
use rune::AppHandle;
use wasm_bindgen_futures::{JsFuture, spawn_local};
pub use web::supported;

pub fn install(image: Payload, handle: AppHandle<State>, target: Target, automatic: bool) {
    spawn_local(async move {
        let report = handle.clone();
        let result = match &image {
            Payload::Neuron(image) => {
                web::update(
                    target.loader(),
                    automatic,
                    image,
                    move |stage, done, total| {
                        report.update(move |s, _| s.flash_progress(stage, done, total));
                    },
                )
                .await
            }
            Payload::Halves(image) => {
                halves::update(target, automatic, image, move |side, step| {
                    report.update(move |s, _| s.halves_progress(side, step));
                })
                .await
            }
        };
        let result = match result {
            Ok(()) => Ok(()),
            Err(Failure::Stopped(why) | Failure::Recovery(why)) => Err(why),
            Err(reason) => {
                let error = match reason {
                    Failure::RetryChooser(why) => Some(why),
                    _ => None,
                };
                return handle.update(move |s, _| s.flash = Flash::Port { error });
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
            if crate::device::web::reopen(handle.clone(), target.usb()).await {
                return;
            }
        }
        handle.update(|s, _| {
            if s.flash == Flash::Restarting {
                s.flash = Flash::Idle;
                s.flash_before = None;
                s.go(crate::app::Page::Devices);
                s.notify(
                    crate::app::Tone::Info,
                    tr!("web.firmware_installed_select_connect_usb_to_reconnect"),
                );
            }
        });
    });
}
