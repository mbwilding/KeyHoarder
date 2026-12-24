use defy_half::{
    Half,
    coprocessor::{
        Frame, MAX_FRAME, StartupState,
        spi::{Link, Transfer},
    },
    radio::{Pipe, Radio, RadioStartup},
};
use dygma_protocol::{Side, rf};

pub fn paired(side: Side) -> Half {
    let half = Half::with_stored_address(side, [0x78, 0x56, 0x34, 0x12]);
    assert_eq!(half.rf_address(), Some(address()));
    half
}

pub fn address() -> rf::Address {
    rf::Address::new(0x12345678).unwrap()
}

pub fn write(link: &mut Link, request: Frame<'_>) -> Vec<u8> {
    assert!(link.send(&request).unwrap());
    let len = request.payload.len() + 8;
    for (header, status) in [
        ([255; 2], 0x82),
        ([2, 1], 0x82),
        ([255; 2], 0x80),
        ([len as u8 + 2, 3], 0x80),
    ] {
        assert_eq!(link.transfer(), Transfer::Header(header));
        link.complete(&[2, status], |_| panic!()).unwrap();
    }
    let Transfer::WriteBody(bytes) = link.transfer() else {
        panic!()
    };
    assert_eq!(Frame::parse(bytes), Ok((request, &[][..])));
    let bytes = bytes.to_vec();
    link.complete(&[0; MAX_FRAME][..len], |_| panic!()).unwrap();
    assert_eq!(link.transfer(), Transfer::Header([255; 2]));
    link.complete(&[2, 0x83], |_| panic!()).unwrap();
    bytes
}

pub fn input(link: &mut Link, frame: Frame<'_>, mut deliver: impl FnMut(Frame<'_>)) {
    let mut buffer = [0; MAX_FRAME];
    let wire = frame.encode(&mut buffer).unwrap();
    for part in wire.chunks(3) {
        if link.transfer() == Transfer::Idle {
            link.data_ready();
        }
        assert_eq!(link.transfer(), Transfer::Header([255; 2]));
        link.complete(&[2, 0x85], |_| panic!()).unwrap();
        assert_eq!(link.transfer(), Transfer::Header([2, 2]));
        link.complete(&[2, 0x85], |_| panic!()).unwrap();
        assert_eq!(link.transfer(), Transfer::Header([255; 2]));
        link.complete(&[part.len() as u8 + 2, 3], |_| panic!())
            .unwrap();
        assert_eq!(link.transfer(), Transfer::ReadBody(part.len()));
        link.complete(part, &mut deliver).unwrap();
        assert_eq!(link.transfer(), Transfer::Idle);
    }
}

pub fn open(half: &mut Half, side: Side) -> Radio<'_> {
    let address = half.rf_address().unwrap();
    let setup = half.start_radio(0, 0, 200).unwrap();
    configure(setup, &mut Link::default(), side, address, None)
}

pub fn configure<'a>(
    mut setup: RadioStartup<'a>,
    link: &mut Link,
    side: Side,
    address: rf::Address,
    changed_at: Option<u32>,
) -> Radio<'a> {
    let pairing = match address.bytes() {
        [0x78, 0x56, 0x34, 0x12] => "445319020c00785634120b21",
        [0xdd, 0xcc, 0xbb, 0xaa] => "445319020c00ddccbbaab5e5",
        _ => panic!("unexpected test pairing"),
    };
    let mut now = changed_at.unwrap_or(0);
    let last = if side == Side::Left {
        "44531500090001e30b"
    } else {
        "44531500090002803b"
    };
    let queries = [
        ("4453010008004c68", 0x8001, &[1][..]),
        ("44530400080009d4", 0x8004, &[42; 6][..]),
        ("445305000800bda2", 0x8005, &[0; 8][..]),
    ];
    let change = [
        ("44531200080037e8", 0x8002, &[0, 0][..]),
        ("4453130009000205f6", 0x8002, &[4, 1][..]),
    ];
    let role = [
        ("4453130009000205f6", 0x8002, &[0, 0][..]),
        ("445317020900082133", 0x8002, &[0, 0][..]),
        (pairing, 0x8002, &[0, 0][..]),
        ("445311000800eb73", 0x8002, &[0, 0][..]),
        (last, 0x8002, &[0, 0][..]),
    ];
    let extra = if changed_at.is_some() {
        &change[..]
    } else {
        &[]
    };
    let mut timeout = 200;
    for &(expected, command, payload) in queries.iter().chain(extra).chain(&role) {
        assert_eq!(setup.advance(now, |_| false), StartupState::Blocked);
        assert_eq!(
            setup.advance(now, |request| {
                let bytes = write(link, request);
                assert_eq!(bytes.len() * 2, expected.len());
                for (i, b) in bytes.iter().enumerate() {
                    assert_eq!(
                        *b,
                        u8::from_str_radix(&expected[i * 2..i * 2 + 2], 16).unwrap()
                    );
                }
                true
            }),
            StartupState::WaitMs(timeout)
        );
        if command == 0x8002 {
            input(
                link,
                Frame {
                    command,
                    payload: &[2, 0],
                },
                |reply| setup.accept(now, reply).unwrap(),
            );
            assert_eq!(
                setup.advance(now, |_| panic!()),
                StartupState::WaitMs(timeout)
            );
        }
        input(link, Frame { command, payload }, |reply| {
            setup.accept(now, reply).unwrap()
        });
        if payload == [4, 1] {
            assert_eq!(setup.advance(now, |_| panic!()), StartupState::WaitMs(1));
            now = now.wrapping_add(1);
            timeout = 199;
        } else {
            timeout = 200;
        }
    }
    assert_eq!(setup.advance(now, |_| panic!()), StartupState::Ready);
    let radio = setup.finish().unwrap();
    assert_eq!(radio.pipe(), Pipe::Down);
    radio
}
