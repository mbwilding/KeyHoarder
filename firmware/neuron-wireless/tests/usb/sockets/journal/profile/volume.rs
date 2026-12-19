use super::*;
use core::mem::MaybeUninit;
use embassy_futures::block_on;
use image::journal::volume::{Volume, ram::Ram};

fn mounted(
    media: &mut Ram,
    layer: u8,
    test: impl FnOnce(&Io, &Cell<u32>, &Cell<u64>, &mut dyn FnMut() -> bool),
) {
    let mut runtime = Runtime::default();
    let mut slot = MaybeUninit::uninit();
    let (focus, volume) = block_on(Volume::open(media, &mut runtime, &mut slot)).unwrap();
    let now = Cell::new(u32::MAX - 500);
    let submitted = Cell::new(0);
    block_on(volume.drive(
        || now.get(),
        async |pump| {
            let mut replay = (
                focus,
                |input: &mut Input<'_>, cx: &mut Context<'_>| match pump(input, cx) {
                    Progress::More => cx.waker().wake_by_ref(),
                    Progress::Submitted(ticket) => submitted.set(ticket),
                    Progress::Wait(_) | Progress::Idle => (),
                    step => panic!("{step:?}"),
                },
            );
            with_replay_turns(Some(&mut replay), Some(layer), |io, _, _, turn| {
                test(io, &now, &submitted, turn)
            });
        },
    ));
}

fn drain_storage(turn: &mut dyn FnMut() -> bool) {
    assert!((0..10000).any(|_| !turn()));
}

#[test]
fn full_profile_then_edit_during_programming_survives_a_cold_mount() {
    let mut initial = *Journal::factory().selected();
    initial[0] = 128;
    let mut media = Ram::seeded(&initial);
    let mut reference = image::restore(&initial).unwrap();
    mounted(&mut media, 0, |io, clock, submitted, turn| {
        let start = clock.get();
        for line in profile() {
            assert!(request(io, &mut || settle(turn), &line).is_empty());
            for b in line.bytes() {
                reference.push(b);
            }
        }
        clock.set(start.wrapping_add(1000));
        settle(turn);
        assert_eq!(submitted.get(), 0);
        clock.set(start.wrapping_add(1001));
        assert!((0..256).any(|_| {
            turn();
            submitted.get() == 2
        }));
        io.limit_in(0x82, 0);
        let line = b"led.brightness 19\n";
        io.send(1, line);
        for &b in line {
            reference.push(b);
        }
        drain_storage(turn);
        assert_eq!(submitted.get(), 70);
        assert_eq!(io.recv(0x82), None);
        clock.set(start.wrapping_add(2002));
        drain_storage(turn);
        assert_eq!(submitted.get(), 140);
        io.limit_in(0x82, usize::MAX);
        settle(turn);
        assert_eq!(io.recv(0x82).unwrap(), b"\r\n.\r\n");
        readback(io, turn, &mut reference);
    });
    let mut expected = initial;
    image::save(&mut reference, &mut expected).unwrap();
    assert_eq!(&media.0[..image::SIZE], &expected);
    let mut cold = image::restore(&expected).unwrap();
    mounted(&mut media, 3, |io, _, submitted, turn| {
        readback(io, turn, &mut cold);
        assert_eq!(submitted.get(), 0);
    });
}
