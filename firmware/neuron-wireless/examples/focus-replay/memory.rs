#[path = "../common/semihost.rs"]
mod semihost;

use core::mem::size_of;
use defy_core::focus::Focus;
use embassy_nrf::usb::Driver;
use neuron_wireless::{
    Events, Usb,
    vbus::{PowerStatus, StartupVbus},
};
use semihost::print;

type Nrf<F> = Driver<'static, StartupVbus<'static, F>>;

fn future_size<D, T: Future>(_: fn(&'static mut Usb<'static>, D) -> T) -> usize {
    size_of::<T>()
}

fn sizes<F: Fn() -> PowerStatus + 'static>(_: F) {
    print(format_args!(
        "events={} usb={} focus={} run={}",
        size_of::<Events>(),
        size_of::<Usb<'_>>(),
        size_of::<Focus>(),
        future_size(Usb::run::<Nrf<F>>)
    ));
    #[cfg(feature = "settings-replay")]
    {
        use defy_core::focus::image::writer::{Save, Writer, WriterStorage};
        print(format_args!(
            "writer={} save={} storage={} shared_run={}",
            size_of::<Writer>(),
            size_of::<Save>(),
            size_of::<WriterStorage>(),
            future_size(Usb::run_replay::<Nrf<F>>)
        ));
    }
}

pub(super) fn run() {
    sizes(PowerStatus::default);
    #[cfg(feature = "settings-replay")]
    startup();
}

#[cfg(feature = "settings-replay")]
#[inline(never)]
fn startup() {
    use defy_core::focus::image::{self, writer::WriterStorage};
    let storage = cortex_m::singleton!(: WriterStorage = WriterStorage::default()).unwrap();
    let pages = cortex_m::singleton!(: [u8; image::SIZE] = [0xff; image::SIZE]).unwrap();
    super::settings::setup(pages);
    let writer = storage.open(pages).unwrap();
    core::hint::black_box(writer);
}
