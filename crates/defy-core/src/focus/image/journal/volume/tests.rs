use super::{ram::Ram, *};
use crate::focus::image::{journal::tests::fixture, tests::send};
use core::cell::Cell;
use core::{
    pin::pin,
    task::{Context, Waker},
};

fn finish<F: Future>(f: F) -> F::Output {
    let mut task = pin!(f);
    for _ in 0..1024 {
        if let core::task::Poll::Ready(value) =
            task.as_mut().poll(&mut Context::from_waker(Waker::noop()))
        {
            return value;
        }
    }
    panic!("operation stalled")
}

fn edit(focus: &mut Focus) {
    for line in [
        "settings.defaultLayer 3",
        "led.brightness 17",
        "macros.map 3 4 0",
    ] {
        assert_eq!(send(focus, line), b"\r\n.\r\n");
    }
}

fn drain(volume: &mut Volume<'_, &mut Ram>, focus: &mut Focus, cut: Option<usize>) -> usize {
    volume.request_reset();
    let mut count = 0;
    let mut completed = 0;
    for _ in 0..1024 {
        match volume.poll(&mut Input::Live(focus), 0) {
            Progress::More => (),
            Progress::ResetReady => {
                if cut.is_some() {
                    assert_eq!(count, 70);
                }
                return completed;
            }
            Progress::Submitted(id) => {
                let pending = volume.controller.pending(id).unwrap();
                let units = pending.units();
                if let Some(stop) = cut.filter(|&stop| stop < completed + units) {
                    let skip = match pending.operation() {
                        Operation::Publish | Operation::Retire => 1 + SIZE / 256,
                        Operation::Erase => 1,
                        _ => 0,
                    };
                    {
                        let mut task = pin!(volume.service(id, || 0));
                        for _ in 0..=skip + (stop - completed) {
                            assert!(
                                task.as_mut()
                                    .poll(&mut Context::from_waker(Waker::noop()))
                                    .is_pending()
                            );
                        }
                    }
                    assert_eq!(
                        volume.poll(&mut Input::Live(focus), 1),
                        Progress::Fault(Failure::Callback)
                    );
                    return stop;
                }
                finish(volume.service(id, || 0)).unwrap();
                count += 1;
                completed += units;
            }
            step => panic!("{step:?}"),
        }
    }
    panic!("reset stalled")
}

#[test]
fn remount_after_every_page_and_word() {
    const PUBLISH: usize = SIZE / PAGE + SIZE / WORD;
    const TOTAL: usize = 2 * (PUBLISH + 1);
    let (old, new) = fixture();
    for cut in 0..=TOTAL {
        let mut media = Ram::seeded(&old);
        {
            let mut runtime = Runtime::default();
            let mut slot = MaybeUninit::uninit();
            let (focus, mut volume) =
                finish(Volume::open(&mut media, &mut runtime, &mut slot)).unwrap();
            edit(focus);
            assert_eq!(drain(&mut volume, focus, Some(cut)), cut);
        }
        let expected = if cut < PUBLISH { &old } else { &new };
        {
            let mut runtime = Runtime::default();
            let mut slot = MaybeUninit::uninit();
            let (focus, mut volume) =
                finish(Volume::open(&mut media, &mut runtime, &mut slot)).unwrap();
            assert_eq!(volume.controller.journal().selected(), expected);
            assert_eq!(
                send(focus, "settings.defaultLayer"),
                if cut < PUBLISH {
                    b"0 \r\n.\r\n"
                } else {
                    b"3 \r\n.\r\n"
                }
            );
            drain(&mut volume, focus, None);
        }
        assert_eq!(&media.0[..SIZE], expected);
        assert!(media.0[MARKER..].iter().all(|&b| b == 255));
    }
}

#[test]
fn refuses_uninitialised_ambiguous_or_shared_media_without_writes() {
    for (offset, value) in [(1, 0), (MARKER, 0), (CAPACITY - 1, 0)] {
        let mut media = Ram::seeded(&fixture().0);
        media.0[offset] = value;
        let before = media.0;
        assert!(
            finish(Volume::open(
                &mut media,
                &mut Runtime::default(),
                &mut MaybeUninit::uninit()
            ))
            .is_err()
        );
        assert_eq!(media.0, before);
    }
    let mut erased = Ram::seeded(&[255; SIZE]);
    assert!(
        finish(Volume::open(
            &mut erased,
            &mut Runtime::default(),
            &mut MaybeUninit::uninit()
        ))
        .is_err()
    );
    assert_eq!(erased.0, [255; CAPACITY]);
}

#[test]
fn deadline_and_stale_tickets_cannot_issue_late_operations() {
    let mut media = Ram::seeded(&fixture().0);
    media.0[SIZE] = 1;
    let before = media.0;
    let mut runtime = Runtime::default();
    let mut slot = MaybeUninit::uninit();
    let (focus, mut volume) = finish(Volume::open(&mut media, &mut runtime, &mut slot)).unwrap();
    edit(focus);
    volume.request_reset();
    for _ in 0..128 {
        if let Progress::Submitted(ticket) = volume.poll(&mut Input::Live(focus), u32::MAX - 9) {
            assert_eq!(
                finish(volume.service(ticket + 1, || 0)),
                Err(Failure::Rejected)
            );
            assert_eq!(
                finish(volume.service(ticket, || 490)),
                Err(Failure::Timeout)
            );
            assert_eq!(
                volume.poll(&mut Input::Live(focus), 491),
                Progress::Fault(Failure::Timeout)
            );
            assert_eq!(media.0, before);
            return;
        }
    }
    panic!("expected an erase")
}

#[test]
fn corrupt_copy_prevents_publication_or_retirement() {
    for target in [Operation::Publish, Operation::Retire] {
        let (old, new) = fixture();
        let mut media = Ram::seeded(&old);
        let mut runtime = Runtime::default();
        let mut slot = MaybeUninit::uninit();
        let (focus, mut volume) =
            finish(Volume::open(&mut media, &mut runtime, &mut slot)).unwrap();
        edit(focus);
        volume.request_reset();
        for _ in 0..1024 {
            if let Progress::Submitted(ticket) = volume.poll(&mut Input::Live(focus), 1) {
                if volume.controller.pending(ticket).unwrap().operation() == target {
                    let offset = if target == Operation::Publish {
                        SIZE
                    } else {
                        0
                    };
                    volume.media.0[offset + SIZE - 1] ^= 1;
                    assert_eq!(
                        finish(volume.service(ticket, || 1)),
                        Err(Failure::WriteMismatch)
                    );
                    break;
                }
                finish(volume.service(ticket, || 1)).unwrap();
            }
        }
        assert_eq!(volume.fault, Some(Failure::WriteMismatch));
        let mut runtime = Runtime::default();
        let mut slot = MaybeUninit::uninit();
        let (_, mounted) = finish(Volume::open(&mut media, &mut runtime, &mut slot)).unwrap();
        assert_eq!(
            mounted.controller.journal().selected(),
            if target == Operation::Publish {
                &old
            } else {
                &new
            }
        );
    }
}

#[test]
fn stalled_worker_remains_faulted_across_clock_wrap() {
    let mut media = Ram::seeded(&fixture().0);
    let mut runtime = Runtime::default();
    let mut slot = MaybeUninit::uninit();
    let (focus, mut volume) = finish(Volume::open(&mut media, &mut runtime, &mut slot)).unwrap();
    edit(focus);
    volume.request_reset();
    let clock = Cell::new(u32::MAX - 99);
    finish(volume.drive(
        || clock.get(),
        async |pump| {
            let mut cx = Context::from_waker(Waker::noop());
            let mut poll = || pump(&mut Input::Live(focus), &mut cx);
            assert!((0..128).any(|_| matches!(poll(), Progress::Submitted(1))));
            assert_eq!(poll(), Progress::Wait(TIMEOUT_MS));
            clock.set(400);
            assert_eq!(poll(), Progress::Fault(Failure::Timeout));
            clock.set(u32::MAX - 99);
            assert_eq!(poll(), Progress::Fault(Failure::Timeout));
        },
    ));
    assert!(media.0[SIZE..].iter().all(|&b| b == 255));
}
