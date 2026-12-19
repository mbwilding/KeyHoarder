use super::*;
use core::{
    pin::pin,
    task::{Context, Poll, Waker},
};
use image::{
    volume::{Progress, Provision, Ram, Runtime, Volume, provision},
    writer::Input,
};

fn finish<F: Future>(task: F) -> F::Output {
    let mut task = pin!(task);
    for _ in 0..(image::SIZE / 4 + 128) {
        if let Poll::Ready(value) = task.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            return value;
        }
    }
    fail(b"volume mount stalled\0")
}

#[inline(never)]
fn session(media: &mut Ram, save: bool) {
    let mut runtime = Runtime::default();
    let (focus, mut volume) = finish(Volume::open(media, &mut runtime)).unwrap();
    if save {
        upload(focus, |focus| {
            assert!(!matches!(
                volume.poll(&mut Input::Live(focus), 1),
                Progress::Fault(_)
            ))
        });
    } else {
        readback(focus);
    }
    volume.request_reset();
    finish(volume.drive(
        || 2,
        async |pump| {
            let mut cx = Context::from_waker(Waker::noop());
            let mut submitted = 0;
            for _ in 0..8192 {
                match pump(&mut Input::Live(focus), &mut cx) {
                    Progress::ResetReady => {
                        assert_eq!(submitted, if save { 34 } else { 0 });
                        return;
                    }
                    Progress::More | Progress::Wait(_) => (),
                    Progress::Submitted(_) => submitted += 1,
                    _ => fail(b"volume fault\0"),
                }
            }
            fail(b"volume save stalled\0")
        },
    ));
}

#[inline(never)]
pub(super) fn exercise(before: &[u8; image::SIZE], after: &[u8; image::SIZE]) {
    let mut media = Ram::seeded(&[255; image::SIZE]);
    assert!(matches!(
        finish(provision(&mut media, after)),
        Ok(Provision::Written { .. })
    ));
    assert_eq!(&media.0, after);
    assert_eq!(
        finish(provision(&mut media, after)),
        Ok(Provision::Unchanged)
    );
    load(&media.0);
    let pin = image::volume::fingerprint(after);
    let mut snapshot = [0; image::SIZE];
    let mut cold = finish(image::volume::read_profile(&mut media, &mut snapshot, &pin)).unwrap();
    readback(&mut cold);
    print(b"first save matched stock pages and cold reads\n\0");
    media.0.copy_from_slice(before);
    session(&mut media, true);
    assert_eq!(&media.0, after);
    load(after);
    session(&mut media, false);
    print(b"seal matched async volume after 34 requests and 42 cold reads\n\0");
}

#[inline(never)]
pub(super) fn upload(focus: &mut Focus, mut poll: impl FnMut(&mut Focus)) {
    let mut args = [0; CAPACITY];
    for index in (0..43).rev() {
        let name = image::backup_commands().nth(index).unwrap();
        let len = fixture::input(name, &mut args);
        feed(focus, name.as_bytes());
        feed(focus, b" ");
        feed(focus, &args[..len]);
        ack(focus);
        poll(focus);
    }
}

pub(super) fn readback(focus: &mut Focus) {
    for name in image::backup_commands() {
        if name == "wireless.rf.channelHop" {
            continue;
        }
        let mut buf = [0; 32];
        buf[..name.len()].copy_from_slice(name.as_bytes());
        let end = name.len() + 1;
        for (i, b) in name.bytes().chain([b'\n']).enumerate() {
            put(RX + i, b);
        }
        word(INDEX, 0);
        word(LENGTH, end as u32);
        word(OUTPUT, 0);
        feed(focus, name.as_bytes());
        frame(
            focus,
            core::ffi::CStr::from_bytes_until_nul(&buf).unwrap(),
            end,
        );
    }
}
