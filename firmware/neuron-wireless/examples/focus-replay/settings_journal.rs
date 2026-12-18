use super::*;
use image::{
    journal::{Journal, Progress, Runtime},
    writer::Input,
};

pub(super) fn run() {
    let runtime = cortex_m::singleton!(: Runtime = Runtime::default()).unwrap();
    let mut journal = Journal::factory();
    transfer(runtime.open(&mut journal).unwrap(), false);
    assert!(journal.recovering());
    assert_eq!(journal.selected()[1896], 42);
    *runtime = Runtime::default();
    transfer(runtime.open(&mut journal).unwrap(), true);
    assert!(!journal.recovering());
    assert_eq!(journal.selected()[1896], 42);
}

#[inline(never)]
fn transfer((focus, mut controller): (&mut Focus, image::journal::Controller<'_>), recovery: bool) {
    if !recovery {
        edit(focus, b"led.brightness 42\n");
    }
    controller.request_reset();
    let events = Events::new();
    events.set_configured(true);
    let bridge = Bridge::new(&events);
    frames::connect(&bridge);
    let mut sockets = pin!(bridge.run(Completion(&ONE), Completion(&TWO), || 1));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(sockets.as_mut().poll(&mut cx).is_pending());
    let batch = option_env!("DEFY_SETTINGS_WORDS").map(|value| value.parse::<usize>().unwrap());
    if let Some(words) = batch {
        assert!((1..=64).contains(&words));
    }
    let arrive = || {
        inject();
        interrupt::TWISPI1.pend();
        interrupt::GPIOTE.pend();
    };
    let mut service = || {
        assert!(sockets.as_mut().poll(&mut cx).is_pending());
        assert!(!ONE.load(Ordering::Relaxed) && !TWO.load(Ordering::Relaxed));
    };
    let mut group = |count: usize| {
        begin();
        for _ in 0..count {
            arrive();
            let mut input = Input::Live(focus);
            let Some(words) = batch else {
                let step = controller.poll(&mut input, 0);
                service();
                assert_eq!(step, Progress::More);
                continue;
            };
            let step = if option_env!("DEFY_SETTINGS_MARKERS").is_some() {
                controller.poll_transaction(&mut input, 0)
            } else {
                controller.poll_request(&mut input, 0)
            };
            service();
            if let Progress::Submitted(ticket) = step {
                let mut pending = controller.pending(ticket).unwrap();
                let stride = match pending.operation() {
                    image::journal::Operation::Erase
                    | image::journal::Operation::Publish
                    | image::journal::Operation::Retire => 1,
                    image::journal::Operation::Program { .. } => words,
                };
                for first in (0..pending.units()).step_by(stride) {
                    arrive();
                    assert!(pending.apply(first..(first + stride).min(pending.units())));
                    service();
                }
                arrive();
                assert!(controller.complete(0, ticket, image::writer::Completion::Success));
                service();
            } else {
                assert_eq!(step, Progress::More);
            }
        }
        finish();
        (controller.staging(), controller.journal().recovering())
    };
    if recovery {
        assert_eq!(group(1), (false, true));
        assert_eq!(group(130), (false, false));
        assert_eq!(
            controller.poll(&mut Input::Live(focus), 0),
            Progress::ResetReady
        );
    } else {
        assert_eq!(group(72), (false, false));
        assert_eq!(group(1), (true, false));
        assert_eq!(group(129), (false, false));
        assert_eq!(group(14), (false, true));
        assert_eq!(group(1), (false, true));
        assert_eq!(group(64), (false, true));
    }
}
