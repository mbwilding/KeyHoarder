use crate::app::State;
use firmware_installer::dygma::native::run;
use neuron_loader::Image;
use rune::AppHandle;
use std::sync::Arc;
use std::time::Duration;

/// Installs on a worker thread, reports progress and reconnects the keyboard at the end.
pub fn install(image: Arc<Image>, handle: AppHandle<State>, target: firmware_installer::Target) {
    let spawned = std::thread::Builder::new().name("loader".into()).spawn({
        let handle = handle.clone();
        move || {
            let report = handle.clone();
            let result = run(target.loader(), &image, move |stage, done, total| {
                report.update(move |s, _| s.flash_progress(stage, done, total));
            });
            let ok = result.is_ok();
            handle.update(move |s, _| s.flashed(result, false));
            if !ok {
                return;
            }
            // The application needs a moment to enumerate before it can be opened.
            for _ in 0..10 {
                std::thread::sleep(Duration::from_secs(1));
                let id = Some(target.usb());
                let found = crate::device::native::scan().unwrap_or_default();
                if let Some(found) = found.into_iter().find(|f| f.id == id) {
                    std::thread::sleep(Duration::from_millis(500));
                    handle.update(move |s, _| s.connect_to(&found));
                    return;
                }
            }
            handle.update(|s, _| {
                s.fail_flash(
                    "The image was installed and started, but the keyboard did not come back.",
                )
            });
        }
    });
    if spawned.is_err() {
        handle.update(|s, _| s.fail_flash("No thread for the install. Nothing was erased."));
    }
}
