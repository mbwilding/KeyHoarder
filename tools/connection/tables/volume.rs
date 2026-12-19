use super::*;
use core::{
    mem::MaybeUninit,
    pin::pin,
    task::{Context, Poll, Waker},
};
use image::{
    journal::{
        Progress, Runtime,
        volume::{Volume, ram::Ram},
    },
    writer::Input,
};

fn finish<F: Future>(task: F) -> F::Output {
    let mut task = pin!(task);
    for _ in 0..64 {
        if let Poll::Ready(value) = task.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            return value;
        }
    }
    fail(b"volume mount stalled\0")
}

#[inline(never)]
fn session(media: &mut Ram, save: bool) {
    let mut runtime = Runtime::default();
    let mut slot = MaybeUninit::uninit();
    let (focus, mut volume) = finish(Volume::open(media, &mut runtime, &mut slot)).unwrap();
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
                        assert_eq!(submitted, if save { 70 } else { 0 });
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
    let mut media = Ram::seeded(before);
    session(&mut media, true);
    assert_eq!(&media.0[..image::SIZE], after);
    assert_eq!(&media.0[image::SIZE..2 * image::SIZE], after);
    assert!(media.0[2 * image::SIZE..].iter().all(|&b| b == 255));
    load(after);
    session(&mut media, false);
    print(b"seal matched async volume after 70 requests and 42 cold reads\n\0");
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
