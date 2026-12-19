use super::*;
use crate::focus::image::{self, tests::send};
use core::{
    pin::pin,
    task::{Context, Poll, Waker},
};

fn finish<F: Future>(future: F) -> F::Output {
    let mut task = pin!(future);
    for _ in 0..(SIZE / WORD + 128) {
        if let Poll::Ready(value) = task.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            return value;
        }
    }
    panic!("stalled media")
}

fn initial() -> [u8; SIZE] {
    let mut pages = [255; SIZE];
    image::save(&mut Focus::default(), &mut pages).unwrap();
    pages[SIZE - 4..].copy_from_slice(b"tail");
    pages
}

fn next(focus: &mut Focus, volume: &mut Volume<'_, impl NorFlash>) -> Progress {
    for _ in 0..256 {
        let step = volume.poll(&mut Input::Live(focus), 0);
        if step != Progress::More {
            return step;
        }
    }
    panic!("stalled save")
}

fn interrupt(media: &mut Ram, mut stop: usize) {
    let mut runtime = Runtime::default();
    let (focus, mut volume) = finish(Volume::open(media, &mut runtime)).unwrap();
    send(focus, "led.brightness 17");
    volume.request_reset();
    for ticket in 1..=34 {
        assert_eq!(next(focus, &mut volume), Progress::Submitted(ticket));
        let (units, reads) = match ticket {
            1 => (2, 0),
            2 => (CHUNK / WORD - 1, 0),
            34 => (1, SIZE / CHUNK),
            _ => (CHUNK / WORD, 0),
        };
        if stop <= units {
            {
                let mut task = pin!(volume.service(ticket, || 0));
                for _ in 0..stop + reads {
                    assert!(
                        task.as_mut()
                            .poll(&mut Context::from_waker(Waker::noop()))
                            .is_pending()
                    );
                }
            }
            assert_eq!(next(focus, &mut volume), Progress::Fault(Failure::Callback));
            return;
        }
        finish(volume.service(ticket, || 0)).unwrap();
        stop -= units;
    }
    panic!("missed interruption")
}

#[test]
fn only_the_final_word_allows_a_cold_mount() {
    let old = initial();
    let mut expected = old;
    let mut reference = image::restore(&old).unwrap();
    send(&mut reference, "led.brightness 17");
    image::save(&mut reference, &mut expected).unwrap();
    const END: usize = 2 + SIZE / WORD;
    for stop in 1..=END {
        let mut media = Ram::seeded(&old);
        interrupt(&mut media, stop);
        let mut runtime = Runtime::default();
        if stop < END {
            assert_eq!(media.0[..WORD], [255; WORD]);
            assert!(matches!(
                finish(Volume::open(&mut media, &mut runtime)),
                Err(MountError::Image(_))
            ));
        } else {
            assert_eq!(media.0, expected);
            let (cold, mut volume) = finish(Volume::open(&mut media, &mut runtime)).unwrap();
            assert_eq!(send(cold, "led.brightness"), b"17 \r\n.\r\n");
            send(cold, "led.brightness 17");
            volume.request_reset();
            assert_eq!(next(cold, &mut volume), Progress::ResetReady);
        }
    }
}

enum Damage {
    Erase,
    Program(usize, usize),
}

struct Damaged {
    ram: Ram,
    corrupt: Damage,
}

impl embedded_storage_async::nor_flash::ErrorType for Damaged {
    type Error = embedded_storage_async::nor_flash::NorFlashErrorKind;
}

impl embedded_storage_async::nor_flash::ReadNorFlash for Damaged {
    const READ_SIZE: usize = 1;

    fn capacity(&self) -> usize {
        SIZE
    }
    async fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Self::Error> {
        self.ram.read(offset, bytes).await
    }
}

impl NorFlash for Damaged {
    const WRITE_SIZE: usize = WORD;
    const ERASE_SIZE: usize = PAGE;

    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Self::Error> {
        self.ram.erase(from, to).await?;
        if matches!(self.corrupt, Damage::Erase) {
            self.ram.0[SIZE - 1] ^= 1;
        }
        Ok(())
    }
    async fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Self::Error> {
        self.ram.write(offset, bytes).await?;
        if let Damage::Program(at, byte) = self.corrupt
            && offset as usize == at
        {
            self.ram.0[byte] ^= 1;
        }
        Ok(())
    }
}

#[test]
fn failed_erase_or_program_readback_blocks_reset() {
    for (corrupt, ticket) in [
        (Damage::Erase, 1),
        (Damage::Program(WORD, CHUNK - 1), 2),
        (Damage::Program(CHUNK, CHUNK + 15), 3),
        (Damage::Program(SIZE - CHUNK, SIZE - 1), 33),
        (Damage::Program(0, WORD - 1), 34),
    ] {
        let mut media = Damaged {
            ram: Ram::seeded(&initial()),
            corrupt,
        };
        let mut runtime = Runtime::default();
        let (focus, mut volume) = finish(Volume::open(&mut media, &mut runtime)).unwrap();
        send(focus, "led.brightness 17");
        volume.request_reset();
        for id in 1..ticket {
            assert_eq!(next(focus, &mut volume), Progress::Submitted(id));
            finish(volume.service(id, || 0)).unwrap();
        }
        assert_eq!(next(focus, &mut volume), Progress::Submitted(ticket));
        let reason = if ticket == 1 {
            Failure::EraseMismatch
        } else {
            Failure::WriteMismatch
        };
        assert_eq!(finish(volume.service(ticket, || 0)), Err(reason));
        assert_eq!(next(focus, &mut volume), Progress::Fault(reason));
        if ticket < 34 {
            assert_eq!(volume.media.ram.0[..WORD], [255; WORD]);
        }
    }
}

#[test]
fn recheck_body_before_committing_and_before_reset() {
    for after in [false, true] {
        let mut media = Damaged {
            ram: Ram::seeded(&initial()),
            corrupt: Damage::Program(0, SIZE - 1),
        };
        let mut runtime = Runtime::default();
        let (focus, mut volume) = finish(Volume::open(&mut media, &mut runtime)).unwrap();
        send(focus, "led.brightness 17");
        volume.request_reset();
        for id in 1..=33 {
            assert_eq!(next(focus, &mut volume), Progress::Submitted(id));
            finish(volume.service(id, || 0)).unwrap();
        }
        assert_eq!(next(focus, &mut volume), Progress::Submitted(34));
        if !after {
            volume.media.ram.0[SIZE - 1] ^= 1;
        }
        assert_eq!(
            finish(volume.service(34, || 0)),
            Err(Failure::WriteMismatch)
        );
        assert_eq!(volume.media.ram.0[..WORD] != [255; WORD], after);
        assert_eq!(
            next(focus, &mut volume),
            Progress::Fault(Failure::WriteMismatch)
        );
    }
}

#[test]
fn reject_foreign_geometry_stale_tickets_and_expired_erases() {
    let old = initial();
    let mut runtime = Runtime::default();
    let journal = image::journal::volume::ram::Ram::seeded(&old);
    assert!(matches!(
        finish(Volume::open(journal, &mut runtime)),
        Err(MountError::Geometry)
    ));
    let mut media = Ram::seeded(&old);
    let (focus, mut volume) = finish(Volume::open(&mut media, &mut runtime)).unwrap();
    send(focus, "led.brightness 17");
    volume.request_reset();
    assert_eq!(next(focus, &mut volume), Progress::Submitted(1));
    assert_eq!(finish(volume.service(2, || 0)), Err(Failure::Rejected));
    assert_eq!(
        finish(volume.service(1, || TIMEOUT_MS)),
        Err(Failure::Timeout)
    );
    assert_eq!(next(focus, &mut volume), Progress::Fault(Failure::Timeout));
    assert_eq!(media.0, old);
}

#[test]
fn readback_checks_every_byte_including_short_tails() {
    let source = core::array::from_fn::<_, CHUNK, _>(|i| i as u8);
    for (offset, len) in [(0, WORD), (WORD, CHUNK - WORD), (0, CHUNK)] {
        let expected = &source[offset..offset + len];
        let mut actual = [0; CHUNK + 1];
        let read = &mut actual[1..1 + len];
        read.copy_from_slice(expected);
        assert!(matches_readback(read, expected));
        assert!(!matches_readback(read, &expected[..len - 1]));
        for i in 0..len {
            read[i] ^= 0x80;
            assert!(
                !matches_readback(read, expected),
                "missed byte {i} of {len}"
            );
            read[i] ^= 0x80;
        }
    }
}

#[test]
fn first_save_refuses_nonblank_or_invalid_images_without_writing() {
    let target = initial();
    let mut blank = Ram::seeded(&[255; SIZE]);
    assert!(matches!(
        finish(provision(&mut blank, &[255; SIZE])),
        Err(Failure::Image(_))
    ));
    assert!(blank.0 == [255; SIZE]);
    let mut tiny = ram::Memory([255; PAGE]);
    assert_eq!(
        finish(provision(&mut tiny, &target)),
        Err(Failure::Rejected)
    );
    for offset in [0, WORD, PAGE - 1, PAGE, SIZE - 1] {
        let mut old = [255; SIZE];
        old[offset] = 0;
        let mut media = Ram::seeded(&old);
        assert_eq!(
            finish(provision(&mut media, &target)),
            Err(Failure::Rejected)
        );
        assert!(media.0 == old);
    }
    let mut media = Ram::seeded(&target);
    let mut changed = target;
    changed[SIZE - 1] ^= 1;
    assert_eq!(
        finish(provision(&mut media, &changed)),
        Err(Failure::Rejected)
    );
    assert!(media.0 == target);
}

#[test]
fn initial_save_cancellation_never_resumes_an_unsealed_body() {
    let target = initial();
    let mut media = Ram::seeded(&[255; SIZE]);
    {
        let mut task = pin!(provision(&mut media, &target));
        for _ in 0..=SIZE / CHUNK {
            assert!(
                task.as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            );
        }
    }
    assert!(media.0 != [255; SIZE]);
    assert_eq!(&media.0[..WORD], &[255; WORD]);
    assert!(image::restore(&media.0).is_err());
    let torn = media.0;
    assert_eq!(
        finish(provision(&mut media, &target)),
        Err(Failure::Rejected)
    );
    assert!(media.0 == torn);
}

#[test]
fn initial_save_verifies_both_sides_of_publication() {
    let target = initial();
    let last = SIZE - WORD;
    for (at, byte) in [(last, WORD), (last, last), (last, 0), (0, WORD), (0, 0)] {
        let mut media = Damaged {
            ram: Ram::seeded(&[255; SIZE]),
            corrupt: Damage::Program(at, byte),
        };
        assert_eq!(
            finish(provision(&mut media, &target)),
            Err(Failure::WriteMismatch)
        );
        if at != 0 {
            assert!(image::restore(&media.ram.0).is_err());
        }
    }
}

#[test]
fn pinned_profile_checks_body_tail_and_header_before_loading() {
    let target = initial();
    let pin = fingerprint(&target);
    let mut media = Ram::seeded(&target);
    let mut buf = [0; SIZE];
    assert!(finish(read_profile(&mut media, &mut buf, &pin)).is_ok());
    for at in [0, 1, 2, 1896, PAGE, SIZE - 1] {
        media.0[at] ^= 1;
        assert!(matches!(
            finish(read_profile(&mut media, &mut buf, &pin)),
            Err(MountError::Fingerprint)
        ));
        media.0[at] ^= 1;
    }
    media.0.fill(255);
    let invalid = fingerprint(&media.0);
    assert!(matches!(
        finish(read_profile(&mut media, &mut buf, &invalid)),
        Err(MountError::Image(_))
    ));
}
