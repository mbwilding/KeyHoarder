use js_sys::Promise;
pub fn sleep(ms: i32) -> Promise {
    Promise::new(&mut |done, _| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&done, ms);
        }
    })
}

pub(crate) fn deadline(ms: i32) -> Promise {
    Promise::new(&mut |_, fail| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&fail, ms);
        }
    })
}
