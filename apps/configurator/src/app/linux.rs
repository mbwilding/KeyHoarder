use super::{State, Tone};
use rune::Tx;

pub(crate) const FILE: &str = "70-keyhoarder.rules";
const RULES: &str = include_str!(concat!(env!("OUT_DIR"), "/70-keyhoarder.rules"));
pub(crate) const COMMANDS: &str = "sudo install -Dm644 -t /etc/udev/rules.d 70-keyhoarder.rules &&
sudo udevadm control --reload && sudo udevadm trigger";

pub(crate) fn copy_commands(_: &mut State, tx: &mut Tx) {
    tx.copy_then(COMMANDS, |s: &mut State, result, _| match result {
        Ok(()) => s.notify(Tone::Good, tr!("linux.copied")),
        Err(_) => s.notify(Tone::Bad, tr!("linux.copy_failed")),
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn download(_: &mut State, tx: &mut Tx) {
    let mut options = rune::FileDialogOptions::new().filter(FILE, &["rules"]);
    options.file_name = Some(FILE.into());
    tx.pick_save_file(options, |s: &mut State, answer, _| match answer {
        Ok(Some(file)) => {
            if let Err(error) = file.write_bytes(RULES.as_bytes()) {
                s.notify(
                    Tone::Bad,
                    tr!("edit.the_save_did_not_complete_error", error = error),
                );
            }
        }
        Ok(None) => {}
        Err(e) => s.notify(Tone::Bad, tr!("backup.no_file_dialog_e", e = e)),
    });
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn download(s: &mut State, _: &mut Tx) {
    if download_blob().is_err() {
        s.notify(Tone::Bad, tr!("linux.download_failed"));
    }
}

#[cfg(target_arch = "wasm32")]
fn download_blob() -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::{JsCast, JsValue, closure::Closure};
    use web_sys::{Blob, HtmlAnchorElement, Url};

    let window = web_sys::window().ok_or(JsValue::NULL)?;
    let document = window.document().ok_or(JsValue::NULL)?;
    let anchor: HtmlAnchorElement = document.create_element("a")?.dyn_into()?;
    let blob = Blob::new_with_str_sequence(&js_sys::Array::of1(&RULES.into()))?;
    let url = Url::create_object_url_with_blob(&blob)?;
    anchor.set_href(&url);
    anchor.set_download(FILE);
    anchor.click();
    let cleanup = Closure::once_into_js(move || {
        let _ = Url::revoke_object_url(&url);
    });
    window.set_timeout_with_callback_and_timeout_and_arguments_0(cleanup.unchecked_ref(), 1000)?;
    Ok(())
}
