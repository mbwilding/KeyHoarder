use super::*;
use defy_half_loader::{
    paged::{Approval, PAGE_SIZE},
    rescue::{AFTER, BEFORE, DONE, STOP, hello, tag},
};
use recovery::paged::page_tag;
use std::io::{Read, Write};

const WIRED: &str = "d1a809f05793115d05f4e3dc096f63564ddd6b65dac72efa1452bf2c3de3f1da";
const STOCK: &str = "796d136dc419791bd83b4aa54e11ad1101192f52362924cd5fd2434bd0ee731e";
const EMPTY: &str = "ee961e92ad4f21f2180e880c05620c4c651170bd8d906a75b56b3b3f3c2d4182";

fn digest(s: &str) -> [u8; 32] {
    core::array::from_fn(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
}

fn fixture(len: usize, source: &str) -> (Vec<u8>, Approval) {
    let (package, installed) = match len {
        23808 => (
            "3bd1cd5be3dd8f06eb0a4f40ba6d82127effd8deae249364713a89e6951a6ebf",
            "9b4879ada9c68bfa16bcd30641c83542eeb8e22a637dda1bf278487db6463045",
        ),
        40960 => (
            "618134eb54a4be41b7389f718cbc5b5edfc07d3efdb8fb1dd090d52e345a3083",
            "08d184fdb76c9011d4e874c3f7ea17985ade566e01ebe019cbf7c03e83358597",
        ),
        _ => panic!(),
    };
    let installed = match (source, len) {
        (EMPTY, 23808) => "1ba8a9bca02f30c5d4c44dcf354086db253239445260deb6349d227b681d2b35",
        (EMPTY, 40960) => "9fd9baf9799899dfd8958ad43627b9c93bea82b2f653823f17770e9ecda340a0",
        _ => installed,
    };
    let mut bytes = vec![0; len];
    bytes[4352..4360].copy_from_slice(&[0, 32, 4, 32, 247, 97, 0, 16]);
    bytes[4608..].fill(0x35);
    let crc = settings_store::crc32(&bytes[4096..]);
    for (field, word) in bytes[..28].as_chunks_mut::<4>().0.iter_mut().zip([
        1,
        28,
        0,
        0x6000,
        (len - PAGE_SIZE) as u32,
        crc,
        0,
    ]) {
        field.copy_from_slice(&word.to_le_bytes());
    }
    let crc = settings_store::crc32(&bytes[..28]);
    bytes[8..12].copy_from_slice(&crc.to_le_bytes());
    let image = Image::parse(&bytes).unwrap();
    assert!(Approval::install(&image, digest(source), digest(installed), [0; 32]).is_err());
    let approval =
        Approval::install(&image, digest(source), digest(installed), digest(package)).unwrap();
    (bytes, approval)
}

fn stock() -> Vec<u8> {
    let mut data = std::fs::read(
        "../../../../official/Firmware-release/Defy/Wireless Neuron/2.6.0/keyscanner.bin",
    )
    .unwrap();
    data.resize(SIZE, 255);
    data
}

fn expect(port: &mut Cdc<'_>, expected: [u8; 8]) -> Option<()> {
    let mut buf = [0; 8];
    port.read_exact(&mut buf).ok()?;
    assert_eq!(buf, expected);
    Some(())
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    Timeout(usize),
    WrongSide,
    Replay,
    ShortPage,
    WiderRequest(usize),
    WrongPackage(usize),
}

fn exercise(
    loader: &mut Loader,
    side: Side,
    approval: &Approval,
    data: &[u8],
    fault: Option<Fault>,
) -> bool {
    exercise_catalogue(loader, side, std::slice::from_ref(approval), 0, data, fault)
}

fn exercise_catalogue(
    loader: &mut Loader,
    side: Side,
    catalogue: &[Approval],
    index: usize,
    data: &[u8],
    fault: Option<Fault>,
) -> bool {
    let approval = &catalogue[index];
    let before = loader.bytes.clone();
    let mut after = before.clone();
    after[..data.len()].copy_from_slice(data);
    after[data.len()..approval.span()].fill(255);
    let (result, pulses, install) =
        simulate(loader, Recovery::Half(side), Some(catalogue), |port| {
            port.write_all(&hello(side)).ok()?;
            let request = match fault {
                Some(Fault::WiderRequest(i)) => catalogue[i].request(side),
                _ => approval.request(side),
            };
            port.write_all(&request).ok()?;
            let mut selected = [0; 40];
            port.read_exact(&mut selected).ok()?;
            assert_eq!(selected, request);
            let mut readback = vec![0; SIZE];
            port.read_exact(&mut readback).ok()?;
            assert_eq!(readback, before);
            expect(port, tag(side, BEFORE))?;
            port.read_exact(&mut selected).ok()?;
            assert_eq!(selected, approval.request(side));
            if let Some(Fault::WrongPackage(i)) = fault {
                port.write_all(&catalogue[i].confirm(side)).ok()?;
                expect(port, page_tag(side, 0))?;
                panic!("accepted a different package");
            }
            if fault == Some(Fault::WrongSide) {
                assert_eq!(side, Side::Right);
                port.write_all(&approval.confirm(Side::Left)).ok()?;
                expect(port, page_tag(side, 0))?;
                panic!("accepted a crossed confirmation");
            }
            port.write_all(&approval.confirm(side)).ok()?;
            for (index, page) in data.chunks(PAGE_SIZE).enumerate() {
                let id = page_tag(side, index as u8);
                expect(port, id)?;
                if fault == Some(Fault::Timeout(index)) {
                    return None;
                }
                if fault == Some(Fault::Replay) && index == 1 {
                    port.write_all(&page_tag(side, 0)).ok()?;
                } else {
                    port.write_all(&id).ok()?;
                }
                if fault == Some(Fault::ShortPage) && index == 0 {
                    port.write_all(&page[..41]).ok()?;
                    return None;
                }
                for packet in page.chunks(41) {
                    port.write_all(packet).ok()?;
                }
            }
            port.read_exact(&mut readback).ok()?;
            expect(port, tag(side, AFTER))?;
            assert_eq!(readback, after);
            port.write_all(&tag(side, *b"ACCEPT-R")).ok()?;
            expect(port, tag(side, DONE))?;
            port.write_all(&tag(side, STOP)).ok()?;
            Some(())
        });
    assert_eq!(pulses, 2);
    assert!(!install);
    assert_eq!(loader.finished, result.is_some());
    result.is_some()
}

#[test]
fn fragmented_usb_transfer_rejects_crossed_and_incomplete_requests() {
    for size in [23808, 40960] {
        let (data, approval) = fixture(size, EMPTY);
        for fault in [
            None,
            Some(Fault::WrongSide),
            Some(Fault::ShortPage),
            Some(Fault::Replay),
            Some(Fault::Timeout(1)),
        ] {
            let mut loader = Loader {
                bytes: vec![0; SIZE],
                ..Default::default()
            };
            assert_eq!(
                exercise(&mut loader, Side::Right, &approval, &data, fault),
                fault.is_none()
            );
            let erased = match fault {
                None => approval.span() / PAGE_SIZE,
                Some(Fault::Replay | Fault::Timeout(_)) => 1,
                _ => 0,
            };
            assert_eq!(loader.erase, erased);
            assert!(loader.bytes[erased * PAGE_SIZE..].iter().all(|&b| b == 0));
        }
    }
}

#[test]
fn unrecognised_scanner_never_erases() {
    let (data, approval) = fixture(23808, STOCK);
    let mut loader = Loader {
        bytes: vec![0; SIZE],
        ..Default::default()
    };
    assert!(!exercise(&mut loader, Side::Right, &approval, &data, None));
    assert_eq!((loader.erase, loader.writes), (0, 0));
}

#[test]
#[ignore = "requires stock 2.6.0 keyscanner.bin"]
fn larger_images_and_recovery_over_usb() {
    let original = stock();
    for size in [23808, 40960] {
        let (data, approval) = fixture(size, STOCK);
        let restore = approval.restore(&original, digest(STOCK)).unwrap();
        let span = approval.span();
        for side in [Side::Left, Side::Right] {
            let mut loader = Loader {
                bytes: original.clone(),
                ..Default::default()
            };
            assert!(exercise(&mut loader, side, &approval, &data, None));
            assert_eq!(loader.before, SIZE);
            assert_eq!(loader.after, SIZE);
            assert_eq!(loader.erase, span / PAGE_SIZE);
            assert_eq!(loader.writes, size / 256);
            let mut rollback = Loader {
                bytes: loader.bytes,
                ..Default::default()
            };
            assert!(exercise(
                &mut rollback,
                side,
                &restore,
                &original[..span],
                None
            ));
            assert_eq!(rollback.bytes, original);
        }
    }
}

#[test]
#[ignore = "requires stock 2.6.0 keyscanner.bin and the wired brightness build"]
fn from_wired_after_timeouts_corruption_and_mid_page_power_loss() {
    let original = stock();
    let mut wired = original.clone();
    let bright = std::fs::read("../../../../target/half/defy-bright-lab.bin").unwrap();
    install_fixture(&mut wired, &bright);
    assert!(Mode::Bright.accepts(wired[..WINDOW].try_into().unwrap()));
    for size in [23808, 40960] {
        let (data, approval) = fixture(size, WIRED);
        let restore = approval.restore(&original, digest(STOCK)).unwrap();
        let span = approval.span();
        let stock_pages = &original[..span];
        let run = |mut loader: Loader, bytes: &[u8], fault: Option<Fault>| {
            assert!(!exercise(&mut loader, Side::Right, &approval, bytes, fault));
            assert!(!loader.finished);
            loader
        };
        let fresh = || Loader {
            bytes: wired.clone(),
            ..Default::default()
        };
        let recover = |loader: Loader| {
            let mut retry = Loader {
                bytes: loader.bytes,
                ..Default::default()
            };
            assert!(exercise(
                &mut retry,
                Side::Right,
                &restore,
                stock_pages,
                None
            ));
            assert_eq!(retry.bytes, original);
            assert_eq!(retry.erase, span / PAGE_SIZE);
        };
        let mut complete = fresh();
        assert!(exercise(&mut complete, Side::Right, &approval, &data, None));
        recover(complete);
        for index in 0..span / PAGE_SIZE {
            let mut damaged = data.clone();
            damaged[index * PAGE_SIZE] ^= 1;
            for loader in [
                run(fresh(), &damaged, None),
                run(fresh(), &data, Some(Fault::Timeout(index))),
            ] {
                assert_eq!(loader.erase, index);
                assert_eq!(loader.bytes[index * 4096..], wired[index * 4096..]);
                recover(loader);
            }
        }
        for fault in [Fault::WrongSide, Fault::ShortPage, Fault::Replay] {
            let failed = run(fresh(), &data, Some(fault));
            assert_eq!(failed.erase, usize::from(fault == Fault::Replay));
            if failed.erase == 0 {
                assert!(failed.bytes == wired);
            } else {
                recover(failed);
            }
        }
        let mut interrupted = fresh();
        interrupted.cut = Some((22, true));
        let interrupted = run(interrupted, &data, None);
        let retry = run(
            Loader {
                bytes: interrupted.bytes,
                ..Default::default()
            },
            &data,
            None,
        );
        assert_eq!(retry.erase, 0);
        recover(retry);
        let mut late = fresh();
        late.corrupt_after = true;
        let mut late = run(late, &data, None);
        assert!(late.validated);
        assert_eq!(late.after, SIZE);
        late = Loader {
            bytes: late.bytes,
            ..Default::default()
        };
        assert!(!exercise(
            &mut late,
            Side::Right,
            &restore,
            stock_pages,
            None
        ));
        assert_eq!((late.erase, late.writes), (0, 0));
    }
}

#[test]
fn unknown_or_ambiguous_requests_never_reset_a_half() {
    let (_, a) = fixture(23808, EMPTY);
    let (_, duplicate) = fixture(23808, EMPTY);
    let (_, other) = fixture(40960, EMPTY);
    let side = Side::Left;
    let requests = [
        a.request(Side::Right),
        other.request(side),
        a.confirm(side),
        a.request(side),
    ];
    let catalogue = [a, duplicate];
    for request in requests {
        let mut loader = Loader::default();
        let (outcome, pulses, _) = simulate(
            &mut loader,
            Recovery::Half(side),
            Some(&catalogue),
            |port| {
                port.write_all(&hello(side)).ok()?;
                port.write_all(&request).ok()?;
                port.read_exact(&mut [0; 40]).ok()
            },
        );
        assert_eq!((outcome, pulses, loader.erase), (None, 0, 0));
    }
}

#[test]
#[ignore = "requires stock 2.6.0 keyscanner.bin and the wired brightness build"]
fn catalogue_restores_only_the_smallest_sufficient_prefix() {
    let original = stock();
    let mut wired = original.clone();
    install_fixture(
        &mut wired,
        &std::fs::read("../../../../target/half/defy-bright-lab.bin").unwrap(),
    );
    let (battery, small) = fixture(23808, WIRED);
    let (rf, large) = fixture(40960, WIRED);
    let plans = [
        large.restore(&original, digest(STOCK)).unwrap(),
        small.restore(&original, digest(STOCK)).unwrap(),
        large,
        small,
    ];
    for side in [Side::Left, Side::Right] {
        let fresh = || Loader {
            bytes: wired.clone(),
            ..Default::default()
        };
        let mut crossed = fresh();
        assert!(!exercise_catalogue(
            &mut crossed,
            side,
            &plans,
            3,
            &battery,
            Some(Fault::WrongPackage(2))
        ));
        assert_eq!((crossed.erase, crossed.rehearsal), (0, None));
        for (index, data, fault, restore) in [
            (3, &battery, Some(Fault::Timeout(5)), 1),
            (3, &battery, None, 1),
            (2, &rf, Some(Fault::Timeout(3)), 1),
            (2, &rf, Some(Fault::Timeout(7)), 0),
            (2, &rf, None, 0),
        ] {
            let mut loader = fresh();
            assert_eq!(
                exercise_catalogue(&mut loader, side, &plans, index, data, fault),
                fault.is_none()
            );
            let mut retry = Loader {
                bytes: loader.bytes,
                ..Default::default()
            };
            if restore == 0 {
                assert!(!exercise_catalogue(
                    &mut retry,
                    side,
                    &plans,
                    1,
                    &original[..plans[1].span()],
                    None
                ));
                assert_eq!((retry.erase, retry.rehearsal), (0, None));
            }
            let span = plans[restore].span();
            assert!(exercise_catalogue(
                &mut retry,
                side,
                &plans,
                restore,
                &original[..span],
                Some(Fault::WiderRequest(0))
            ));
            assert_eq!(retry.erase, span / PAGE_SIZE);
            assert!(retry.bytes == original);
        }
    }
}
