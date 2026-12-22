use crate::app::State;
use firmware_installer::dygma::web;
use firmware_installer::web::sleep;
use neuron_loader::Image;
use rune::AppHandle;
use std::sync::Arc;
use wasm_bindgen_futures::{JsFuture, spawn_local};
pub use web::supported;

/// Asks for the loader's port and installs through it. Call from a click.
pub fn install(image: Arc<Image>, handle: AppHandle<State>, usb: (u16, u16), loader: (u16, u16)) {
    spawn_local(async move {
        let report = handle.clone();
        let result = web::update(loader, &image, move |stage, done, total| {
            report.update(move |s, _| s.flash_progress(stage, done, total));
        })
        .await;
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
    });
}
