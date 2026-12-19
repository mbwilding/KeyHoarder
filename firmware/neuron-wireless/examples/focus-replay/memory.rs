#[path = "../common/semihost.rs"]
mod semihost;

use core::mem::size_of;
use defy_core::focus::Focus;
use embassy_nrf::usb::Driver;
use neuron_wireless::{
    Events, Usb,
    vbus::{PowerStatus, StartupVbus},
};
pub(super) use semihost::print;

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
        use defy_core::focus::image::{
            journal::{Controller, Journal, Runtime},
            volume,
        };
        print(format_args!(
            "direct runtime={} media={}",
            size_of::<volume::Runtime>(),
            size_of::<volume::Ram>()
        ));
        print(format_args!(
            "runtime={} journal={} controller={}",
            size_of::<Runtime>(),
            size_of::<Journal>(),
            size_of::<Controller<'_>>()
        ));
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
    if option_env!("DEFY_SETTINGS_VOLUME").is_some() {
        super::settings::journal::volume::run();
    } else if option_env!("DEFY_SETTINGS_JOURNAL").is_some() {
        journal_startup();
    } else {
        startup();
    }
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

#[cfg(feature = "settings-replay")]
#[inline(never)]
fn journal_startup() {
    use defy_core::focus::image::{
        journal::{Journal, Progress, Runtime},
        writer::{Completion, Input},
    };
    let runtime = cortex_m::singleton!(: Runtime = Runtime::default()).unwrap();
    use core::mem::MaybeUninit;
    let slot = cortex_m::singleton!(: MaybeUninit<Journal> = MaybeUninit::uninit()).unwrap();
    if option_env!("DEFY_SETTINGS_PARTS").is_some() {
        return raw_startup(runtime, slot);
    }
    if option_env!("DEFY_SETTINGS_CUTS").is_some() {
        return super::settings::journal::cuts(runtime, slot);
    }
    let journal = Journal::factory_in(slot);
    let (focus, mut controller) = runtime.open(journal).unwrap();
    if option_env!("DEFY_SETTINGS_USB").is_some() {
        use super::settings::journal::{Arrival, Work, wired};
        wired(focus, controller, Arrival::Combined, Work::Save(0));
        if option_env!("DEFY_SETTINGS_SPLIT").is_some() {
            for arrival in [Arrival::Usb, Arrival::Storage] {
                *runtime = Runtime::default();
                let (focus, controller) = runtime.open(Journal::factory_in(slot)).unwrap();
                wired(focus, controller, arrival, Work::Save(0));
            }
        }
        return;
    }
    for &byte in b"led.brightness 42\n" {
        let _ = focus.push_stream(byte);
    }
    controller.request_reset();
    let mut submitted = 0;
    for now in 0..512 {
        match controller.poll_transaction(&mut Input::Live(focus), now) {
            Progress::More => (),
            Progress::Submitted(ticket) => {
                submitted += 1;
                let mut request = controller.pending(ticket).unwrap();
                assert!(request.apply(0..request.units()));
                assert!(controller.complete(now, ticket, Completion::Success));
            }
            Progress::ResetReady => {
                assert_eq!(submitted, 70);
                assert!(!controller.journal().recovering());
                assert_eq!(controller.journal().selected()[1896], 42);
                return;
            }
            _ => panic!(),
        }
    }
    panic!()
}

#[cfg(feature = "settings-replay")]
#[inline(never)]
fn raw_startup(
    runtime: &mut defy_core::focus::image::journal::Runtime,
    slot: &mut core::mem::MaybeUninit<defy_core::focus::image::journal::Journal>,
) {
    use defy_core::focus::image::{Error, SIZE, journal::Progress, writer::Input};
    let staged = cortex_m::singleton!(: [u8; SIZE] = [0xff; SIZE]).unwrap();
    super::settings::setup(staged);
    staged[1896] = 42;
    let torn = &[0xff; SIZE];
    assert_eq!(
        runtime
            .open_parts(slot, torn, staged, [0xa4, 0xa5, 0xa5, 0xa5])
            .err(),
        Some(Error::InvalidMarker)
    );
    assert!(runtime.open_parts(slot, torn, staged, [0xff; 4]).is_err());
    let (focus, mut controller) = runtime.open_parts(slot, torn, staged, [0xa5; 4]).unwrap();
    assert!(controller.journal().recovering());
    controller.request_reset();
    for now in 0..512 {
        match controller.poll(&mut Input::Live(focus), now) {
            Progress::More => (),
            Progress::ResetReady => {
                assert!(!controller.journal().recovering());
                assert!(controller.journal().selected() == staged);
                print(format_args!("raw repair complete"));
                return;
            }
            step => panic!("{step:?}"),
        }
    }
    panic!()
}
