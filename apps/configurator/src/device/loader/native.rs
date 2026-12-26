use crate::app::{State, flash::Payload};
use firmware_installer::dygma::{halves, native::run, stock::Failure};
use rune::AppHandle;
use std::time::Duration;

/// Installs on a worker thread, reports progress and reconnects the keyboard at the end.
pub fn install(image: Payload, handle: AppHandle<State>, target: firmware_installer::Target) {
    let spawned = std::thread::Builder::new().name("loader".into()).spawn({
        let handle = handle.clone();
        move || {
            let report = handle.clone();
            let result = match &image {
                Payload::Neuron(image) => run(target.loader(), image, move |stage, done, total| {
                    report.update(move |s, _| s.flash_progress(stage, done, total));
                }),
                Payload::Halves(image) => {
                    pollster::block_on(halves::update(target, true, image, move |side, step| {
                        report.update(move |s, _| s.halves_progress(side, step));
                    }))
                    .map_err(|failure| match failure {
                        Failure::Permission => "Could not open the keyboard.".into(),
                        Failure::Stopped(why)
                        | Failure::RetryChooser(why)
                        | Failure::Recovery(why) => why,
                    })
                }
            };
            let ok = result.is_ok();
            handle.update(move |s, _| s.flashed(result, false));
            if !ok {
                return;
            }
            match crate::device::native::wait_for_keyboard(target.usb(), 26) {
                Ok(found) => {
                    std::thread::sleep(Duration::from_millis(500));
                    handle.update(move |s, _| s.connect_to(&found));
                }
                Err(why) => handle.update(move |s, _| {
                    s.fail_flash(&format!("The image was installed and started. {why}"))
                }),
            }
        }
    });
    if spawned.is_err() {
        handle.update(|s, _| s.fail_flash("No thread for the install. Nothing was erased."));
    }
}
