use embassy_usb::driver::Event;
use keyboard_settings::Configuration;
use nice_nano_split::Matrix;
use split_radio::link::Link;
use usb_composite::{BusPowered, Events, NoPlatform, Usb};
use usb_sim::{MockDriver, drain};

#[test]
fn typing_from_both_halves_and_losing_the_right_half() {
    match keyboards::BOARD.firmware.first().and_then(|f| f.shield) {
        Some(keyboards::Shield::Corne5) => check::<5>(),
        Some(keyboards::Shield::Corne6) => check::<6>(),
        None => {}
    }
}

fn check<const N: usize>() {
    let letter = 1 << (N - 5);
    let driver = MockDriver::default();
    let io = driver.io();
    let events = Events::new();
    let mut device = Usb::<NoPlatform>::new([1, 2], &events, &BusPowered);
    let mut settings = Configuration::new();
    let mut usb = std::pin::pin!(device.run_with(driver, &mut settings));
    let mut poll = || drain(usb.as_mut());
    io.set_vbus(true);
    poll();
    io.event(Event::Reset);
    io.setup([0, 5, 1, 0, 0, 0, 0, 0], &[]);
    io.setup([0, 9, 1, 0, 0, 0, 0, 0], &[]);
    poll();
    assert!(events.online());
    while io.recv(0x81).is_some() {}

    let mut matrix = Matrix::<N>::default();
    let mut left = Link::new(&[7; 32], [1; 16]);
    let mut right = Link::new(&[7; 32], [2; 16]);
    let request = left.poll();
    let reply = right
        .reply(&request, [letter, 0, 0, 0], Default::default())
        .unwrap();
    matrix.receive_remote(0, left.read(&request, &reply).unwrap());
    for (now, outer, keys) in [
        (0, letter, &[20, 19][..]),
        (60, letter, &[20]),
        (61, 0, &[]),
    ] {
        events.tick(now);
        let rows = matrix.sample(now, [outer, 0, 0, 0]);
        events.scan_rows(rows.as_slice().try_into().unwrap(), &mut || {});
        poll();
        let mut expected = [0u8; 30];
        expected[0] = 1;
        for &usage in keys {
            expected[2 + usage / 8] |= 1 << (usage % 8);
        }
        assert_eq!(io.recv(0x81).unwrap(), expected);
    }
}
