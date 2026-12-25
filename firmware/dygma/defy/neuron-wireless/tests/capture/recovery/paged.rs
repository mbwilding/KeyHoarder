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
    let bytes = synthetic_package(len);
    let image = Image::parse(&bytes).unwrap();
    assert!(Approval::install(&image, digest(source), digest(installed), [0; 32]).is_err());
    let approval =
        Approval::install(&image, digest(source), digest(installed), digest(package)).unwrap();
    (bytes, approval)
}

fn synthetic_package(len: usize) -> Vec<u8> {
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
    bytes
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

#[test]
#[ignore = "requires stock 2.6.0 keyscanner.bin and the wired brightness build"]
fn wired_return_requires_its_own_confirmation_and_preserves_the_suffix() {
    let original = stock();
    let mut wired = original.clone();
    install_fixture(
        &mut wired,
        &std::fs::read("../../../../target/half/defy-bright-lab.bin").unwrap(),
    );
    let (_, small) = fixture(23808, WIRED);
    let (rf, large) = fixture(40960, WIRED);
    let plans = [
        large.wired(&wired).unwrap(),
        small.wired(&wired).unwrap(),
        large.restore(&original, digest(STOCK)).unwrap(),
        large,
    ];
    for side in [Side::Left, Side::Right] {
        let fresh = |bytes| Loader {
            bytes,
            ..Default::default()
        };
        let mut installed = fresh(wired.clone());
        assert!(exercise_catalogue(
            &mut installed,
            side,
            &plans,
            3,
            &rf,
            None
        ));
        for (i, wrong) in [(0, 2), (2, 0), (0, 3), (0, 1)] {
            let mut crossed = fresh(installed.bytes.clone());
            assert!(!exercise_catalogue(
                &mut crossed,
                side,
                &plans,
                i,
                &wired[..plans[i].span()],
                Some(Fault::WrongPackage(wrong))
            ));
            assert_eq!((crossed.erase, crossed.rehearsal), (0, None));
        }
        let span = plans[0].span();
        let mut outside = fresh(installed.bytes.clone());
        outside.bytes[span] ^= 1;
        for mut denied in [outside, fresh(wired.clone())] {
            assert!(!exercise_catalogue(
                &mut denied,
                side,
                &plans,
                0,
                &wired[..span],
                None
            ));
            assert_eq!((denied.erase, denied.rehearsal), (0, None));
        }
        for (pages, index) in [(3, 1), (7, 0), (10, 0)] {
            let mut bytes = wired.clone();
            bytes[..pages * PAGE_SIZE].copy_from_slice(&rf[..pages * PAGE_SIZE]);
            bytes[..256].fill(255);
            let mut retry = fresh(bytes);
            let len = plans[index].span();
            assert!(exercise_catalogue(
                &mut retry,
                side,
                &plans,
                index,
                &wired[..len],
                Some(Fault::WiderRequest(0))
            ));
            assert_eq!(retry.erase, len / PAGE_SIZE);
            assert!(retry.bytes == wired);
        }
        let mut cut = fresh(installed.bytes);
        cut.cut = Some((22, true));
        assert!(!exercise_catalogue(
            &mut cut,
            side,
            &plans,
            0,
            &wired[..span],
            None
        ));
        assert!(cut.erase > 0);
        let mut retry = fresh(cut.bytes);
        assert!(exercise_catalogue(
            &mut retry,
            side,
            &plans,
            0,
            &wired[..span],
            None
        ));
        assert!(retry.bytes == wired);
    }
}

#[test]
#[ignore = "requires stock 2.6.0 keyscanner.bin and the wired brightness build"]
fn desktop_checks_target_and_follows_the_selected_return_size() {
    use defy_half_loader::paged::client::transfer;
    let original = stock();
    let mut wired = original.clone();
    install_fixture(
        &mut wired,
        &std::fs::read("../../../../target/half/defy-bright-lab.bin").unwrap(),
    );
    let (battery, small) = fixture(23808, WIRED);
    let (rf, large) = fixture(40960, WIRED);
    let plans = [
        large.wired(&wired).unwrap(),
        small.wired(&wired).unwrap(),
        large.restore(&original, digest(STOCK)).unwrap(),
        small.restore(&original, digest(STOCK)).unwrap(),
        small,
        large,
    ];
    for side in [Side::Left, Side::Right] {
        let run = |bytes: Vec<u8>, index: usize, target: &[u8]| {
            let mut loader = Loader {
                bytes,
                ..Default::default()
            };
            let (result, _, _) =
                simulate(&mut loader, Recovery::Half(side), Some(&plans), |port| {
                    transfer(port, side, &plans, plans[index].request(side), target).ok()
                });
            (result, loader)
        };
        for (source, op, dest) in [(&wired, 2, &original), (&original, 0, &wired)] {
            let (result, loader) = run(source.clone(), op, dest);
            assert_eq!(result, Some(plans[1].span()));
            assert_eq!(loader.erase, plans[1].span() / PAGE_SIZE);
            assert!(loader.finished && loader.bytes == *dest);
        }
        for (index, data) in [(4, &battery), (5, &rf)] {
            let mut target = wired.clone();
            let span = plans[index].span();
            target[..span].fill(255);
            target[..data.len()].copy_from_slice(data);
            let (result, loader) = run(wired.clone(), index, &target);
            assert_eq!(result, Some(span));
            assert!(loader.finished && loader.bytes == target);
            for (op, dest) in [(0, &wired), (2, &original)] {
                let (result, loader) = run(target.clone(), op, dest);
                assert_eq!(result, Some(span));
                assert_eq!(loader.erase, span / PAGE_SIZE);
                assert!(loader.finished && loader.bytes == *dest);
            }
            let (result, loader) = run(target, 0, &original);
            assert!(result.is_none());
            assert_eq!((loader.erase, loader.writes), (0, 0));
        }
    }
}

#[test]
fn desktop_handles_split_commands_and_refuses_corrupt_usb_reads() {
    use defy_half_loader::paged::client::transfer;
    use std::io;
    struct Link<'a, 'b> {
        port: &'a mut Cdc<'b>,
        offset: usize,
        damage: Option<usize>,
    }
    impl Read for Link<'_, '_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.port.read(buf)?;
            if let Some(at) = self.damage
                && (self.offset..self.offset + n).contains(&at)
            {
                buf[at - self.offset] ^= 1;
            }
            self.offset += n;
            Ok(n)
        }
    }
    impl Write for Link<'_, '_> {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.port.write(&buf[..buf.len().min(7)])
        }
        fn flush(&mut self) -> io::Result<()> {
            self.port.flush()
        }
    }
    let (mut target, plan) = fixture(40960, EMPTY);
    target.resize(SIZE, 0);
    let catalogue = [plan];
    let side = Side::Left;
    let after = 40 + SIZE + 8 + 40 + 10 * 8;
    for damage in [
        None,
        Some(0),
        Some(40),
        Some(40 + SIZE + 8),
        Some(after + SIZE - 1),
    ] {
        let mut loader = Loader {
            bytes: vec![0; SIZE],
            ..Default::default()
        };
        let (result, _, _) = simulate(
            &mut loader,
            Recovery::Half(side),
            Some(&catalogue),
            |port| {
                let mut link = Link {
                    port,
                    offset: 0,
                    damage,
                };
                transfer(
                    &mut link,
                    side,
                    &catalogue,
                    catalogue[0].request(side),
                    &target,
                )
                .ok()
            },
        );
        assert_eq!(result.is_some(), damage.is_none());
        assert_eq!(loader.finished, damage.is_none());
        assert_eq!(
            loader.erase,
            if damage.is_some_and(|at| at < after) {
                0
            } else {
                10
            }
        );
    }
}

#[test]
fn wired_comparison_never_confirms_an_erase() {
    use defy_half_loader::paged::client::check_source;
    let (_, plan) = fixture(40960, EMPTY);
    let catalogue = [plan];
    let expected = vec![0; SIZE];
    for side in [Side::Left, Side::Right] {
        for damaged in [false, true] {
            let mut loader = Loader {
                bytes: expected.clone(),
                ..Default::default()
            };
            loader.bytes[SIZE - 1] = u8::from(damaged);
            let (matches, _, _) = simulate(
                &mut loader,
                Recovery::Half(side),
                Some(&catalogue),
                |port| check_source(port, side, &catalogue[0], &expected).ok(),
            );
            assert_eq!(matches.is_some(), !damaged);
            assert_eq!((loader.erase, loader.writes), (0, 0));
        }
    }
}

#[test]
fn interrupted_comparison_reports_stage_without_confirming_erase() {
    use defy_half_loader::paged::client::check_source;
    use std::io;

    struct Cut<'a> {
        reply: &'a [u8],
        sent: Vec<u8>,
    }
    impl Read for Cut<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.reply.is_empty() {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            self.reply.read(buf)
        }
    }
    impl Write for Cut<'_> {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.sent.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let (_, plan) = fixture(40960, EMPTY);
    let expected = vec![0; SIZE];
    for side in [Side::Left, Side::Right] {
        let request = plan.request(side);
        let mut reply = request.to_vec();
        reply.extend_from_slice(&expected);
        reply.extend_from_slice(&tag(side, BEFORE));
        reply.extend_from_slice(&request);
        for (cut, message) in [
            (0, "initial request acknowledgement: 0/40"),
            (39, "initial request acknowledgement: 39/40"),
            (40, "source scanner image: 0/221184"),
            (40 + 102401, "source scanner image: 102401/221184"),
            (40 + SIZE - 1, "source scanner image: 221183/221184"),
            (40 + SIZE + 3, "source marker: 3/8"),
            (48 + SIZE + 39, "selected plan: 39/40"),
        ] {
            let mut link = Cut {
                reply: &reply[..cut],
                sent: Vec::new(),
            };
            let error = check_source(&mut link, side, &plan, &expected).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
            assert!(error.to_string().contains(message), "{error}");
            assert_eq!(&link.sent[..8], &hello(side));
            assert_eq!(&link.sent[8..], &request);
        }
    }
}

#[test]
fn initial_timeout_leaves_both_scanners_running() {
    let (_, plan) = fixture(40960, EMPTY);
    for side in [Side::Left, Side::Right] {
        let mut request = hello(side).to_vec();
        request.extend_from_slice(&plan.request(side));
        for len in 0..request.len() {
            let mut loader = Loader::default();
            let (_, pulses, _) = simulate::<()>(
                &mut loader,
                Recovery::Half(side),
                Some(core::slice::from_ref(&plan)),
                |port| {
                    port.write_all(&request[..len]).unwrap();
                    None
                },
            );
            assert_eq!((pulses, loader.erase, loader.writes), (0, 0, 0));
        }
    }
}

#[test]
#[ignore = "requires stock 2.6.0 keyscanner.bin"]
fn stock_dock_round_trip_over_usb() {
    use defy_half_loader::paged::client::{preview_from_stock, transfer};
    use sha2::{Digest, Sha256};

    let original = stock();
    let package = std::env::var_os("DEFY_DOCK_IMAGE").map_or_else(
        || synthetic_package(51_968),
        |path| std::fs::read(path).unwrap(),
    );
    println!(
        "Dock USB replay {} bytes, SHA256 {:02x?}",
        package.len(),
        Sha256::digest(&package)
    );
    let span = 13 * PAGE_SIZE;
    assert_eq!(package.len().next_multiple_of(PAGE_SIZE), span);
    let mut target = original.clone();
    target[..span].fill(255);
    target[..package.len()].copy_from_slice(&package);
    let wired = Approval::install(
        &Image::parse(&package).unwrap(),
        digest(WIRED),
        Sha256::digest(&target).into(),
        Sha256::digest(&package).into(),
    )
    .unwrap();
    let restore = wired.restore(&original, digest(STOCK)).unwrap();
    let direct = preview_from_stock(&wired, &restore, &original, &target).unwrap();
    let plans = [direct, restore];
    for side in [Side::Left, Side::Right] {
        let run = |loader: &mut Loader, controller: &[Approval], index: usize, dest: &[u8]| {
            simulate(loader, Recovery::Half(side), Some(controller), |port| {
                transfer(port, side, &plans, plans[index].request(side), dest).ok()
            })
            .0
        };
        let fresh = || Loader {
            bytes: original.clone(),
            ..Default::default()
        };
        use defy_half_loader::paged::client::{check_source, matches_source};
        assert!(!matches_source(&wired, &original));
        assert!(matches_source(&plans[0], &original));
        for damage in [None, Some(0), Some(span), Some(SIZE - 1)] {
            let mut loader = fresh();
            if let Some(at) = damage {
                loader.bytes[at] ^= 1;
            }
            let (matched, _, _) =
                simulate(&mut loader, Recovery::Half(side), Some(&plans), |port| {
                    check_source(port, side, &plans[0], &original).ok()
                });
            assert_eq!(matched.is_some(), damage.is_none());
            assert_eq!((loader.erase, loader.writes), (0, 0));
        }
        let mut old = fresh();
        assert_eq!(
            run(&mut old, std::slice::from_ref(&wired), 0, &target),
            None
        );
        assert_eq!((old.erase, old.writes), (0, 0));
        for offset in [0, span - 1, span, SIZE - 1] {
            let mut damaged = fresh();
            damaged.bytes[offset] ^= 1;
            assert_eq!(run(&mut damaged, &plans, 0, &target), None);
            assert_eq!((damaged.erase, damaged.writes), (0, 0));
        }
        let mut loader = fresh();
        assert_eq!(run(&mut loader, &plans, 0, &target), Some(span));
        assert!(loader.finished && loader.bytes == target);
        assert_eq!(loader.erase, 13);
        for operation in [1, 17, 103, loader.erase + loader.writes] {
            let mut interrupted = fresh();
            interrupted.cut = Some((operation, true));
            assert_eq!(run(&mut interrupted, &plans, 0, &target), None);
            assert_eq!(interrupted.erase + interrupted.writes, operation);
            assert!(!interrupted.finished);
            assert_eq!(interrupted.bytes[span..], original[span..]);
            let mut retry = Loader {
                bytes: interrupted.bytes,
                ..Default::default()
            };
            assert_eq!(run(&mut retry, &plans, 1, &original), Some(span));
            assert!(retry.finished && retry.bytes == original);
        }
        let mut back = Loader {
            bytes: loader.bytes,
            ..Default::default()
        };
        assert_eq!(run(&mut back, &plans, 1, &original), Some(span));
        assert!(back.finished && back.bytes == original);
        assert_eq!(back.erase, 13);
    }
}
