use super::bonded::{Bonding, Peer};
use super::*;
use crate::ble_host::bonds::{Bonds, Error, simulated::Flash};
use core::task::Poll;
use embassy_futures::block_on;
use embassy_futures::poll_once;
use keyboard_s140::Link;

const PARAMS: [u8; 13] = [0x13, 0, 13, 0, 3, 0, 0, 0, 0x35, 0, 16, 0, 0];
const REQUEST: [u8; 9] = [0x17, 0, 9, 0, 3, 0, 0, 0, 1];
const DH: [u8; 13] = [0x18, 0, 13, 0, 3, 0, 0, 0, 0, 0, 1, 32, 0];
const STATUS: [u8; 14] = [0x19, 0, 14, 0, 3, 0, 0, 0, 0, 8, 3, 0, 0, 0];
const SECURITY: [u8; 10] = [0x1a, 0, 10, 0, 3, 0, 0, 0, 0x21, 16];

#[test]
fn saved_slots_have_distinct_static_addresses_and_preserve_the_first() {
    for fill in [0, 0xff, 0x55] {
        for low in 0..=255 {
            let base = [2, low, fill, fill, fill, fill, fill | 0xc0];
            if (fill == 0 || fill == 0xff) && low == fill {
                assert!(bonded::local_address(base, 1).is_none());
                continue;
            }
            let slots: [_; 5] =
                core::array::from_fn(|i| bonded::local_address(base, i as u8).unwrap());
            assert_eq!(slots[0], base);
            for (i, addr) in slots.iter().enumerate() {
                assert!(!slots[..i].contains(addr));
                assert_eq!(addr[6] & 0xc0, 0xc0);
                assert_ne!(&addr[1..], &[0, 0, 0, 0, 0, 0xc0]);
                assert_ne!(&addr[1..], &[0xff; 6]);
            }
            assert!(bonded::local_address(base, 5).is_none());
        }
    }
    assert!(bonded::local_address([0, 1, 2, 3, 4, 5, 6], 1).is_none());
}

#[test]
fn just_works_accepts_all_host_io_capabilities_without_a_code() {
    assert_eq!(PARAMETERS, [0x34, 16, 16, 0, 0]);
    assert_eq!(bonded::PARAMETERS, [0x35, 16, 16, 1, 2]);
    let link = Link::new(3, 247).unwrap();
    let store = block_on(Bonds::load(&mut Flash::new())).unwrap();
    for io in 0..=4 {
        let mut params = PARAMS;
        params[8] = (io << 4) | 5;
        params[11] = 2;
        let mut pairing = Bonding::start(&store, 0).unwrap();
        assert_eq!(pairing.receive(&link, &params), Step::Parameters);
        assert_eq!(pairing.receive(&link, &DH), Step::Exchange(0x20010000));
        assert_eq!(pairing.receive(&link, &SECURITY), Step::Waiting);
        assert_eq!(pairing.receive(&link, &BONDED), Step::Ready);
    }
}

fn begin(link: &Link) -> Pairing {
    let mut p = Pairing::default();
    assert_eq!(p.receive(link, &PARAMS), Step::Parameters);
    assert_eq!(p.receive(link, &DH), Step::Exchange(0x20010000));
    p
}

fn start_bond(store: &Bonds, slot: u8, link: &Link) -> Bonding {
    let mut params = PARAMS;
    params[11] = 2;
    let mut pairing = Bonding::start(store, slot).unwrap();
    assert_eq!(pairing.receive(link, &params), Step::Parameters);
    assert_eq!(pairing.receive(link, &DH), Step::Exchange(0x20010000));
    pairing
}

const BONDED: [u8; 14] = [0x19, 0, 14, 0, 3, 0, 0, 0, 0, 12, 3, 0, 1, 2];

#[test]
fn volatile_pairing_cannot_create_a_saved_peer_and_bonding_requires_both_keys() {
    let store = block_on(Bonds::load(&mut Flash::new())).unwrap();
    let link = || Link::new(3, 247).unwrap();
    assert_eq!(begin(&link()).receive(&link(), &BONDED), Step::Reject);
    for (offset, value) in [(8, 1), (9, 8), (9, 4), (10, 1), (12, 0), (13, 0)] {
        let mut pairing = start_bond(&store, 1, &link());
        let mut status = BONDED;
        status[offset] = value;
        assert_eq!(pairing.receive(&link(), &status), Step::Reject);
        assert_eq!(pairing.receive(&link(), &SECURITY), Step::Reject);
    }
    let mut key = [5; 17];
    key[16] = 0x41;
    let mut id = [6; 23];
    id[16] = 0;
    for (at, value) in [
        (16, 0x40),
        (16, 0x42),
        (16, 0x43),
        (16, 0x23),
        (33, 4),
        (33, 2),
    ] {
        let mut pairing = start_bond(&store, 1, &link());
        assert_eq!(pairing.receive(&link(), &SECURITY), Step::Waiting);
        assert_eq!(pairing.receive(&link(), &BONDED), Step::Ready);
        let (mut bad_key, mut bad_id) = (key, id);
        if at < 17 {
            bad_key[at] = value;
        } else {
            bad_id[at - 17] = value;
        }
        assert!(pairing.finish(link(), &bad_key, &bad_id).is_none());
    }
    assert!(
        start_bond(&store, 1, &link())
            .finish(link(), &key, &id)
            .is_none()
    );
}

#[test]
fn hosts_without_an_irk_need_a_stable_address_and_the_full_bond() {
    block_on(async {
        let mut flash = Flash::new();
        let mut store = Bonds::load(&mut flash).await.unwrap();
        let link = || Link::new(3, 247).unwrap();
        let mut event = [0; 44];
        event[..6].copy_from_slice(&[0x10, 0, 44, 0, 3, 0]);
        event[15] = 1;
        for addr in [
            [0; 7],
            [0, 255, 255, 255, 255, 255, 255],
            [1, 1, 2, 3, 4, 5, 6],
            [2, 0, 0, 0, 0, 0, 192],
            [2, 1, 2, 3, 4, 5, 65],
            [4, 1, 2, 3, 4, 5, 65],
            [6, 1, 2, 3, 4, 5, 6],
        ] {
            event[8..15].copy_from_slice(&addr);
            let mut p = Bonding::start(&store, 0)
                .unwrap()
                .connected(3, &event)
                .unwrap();
            assert_eq!(p.receive(&link(), &PARAMS), Step::Reject);
        }
        for (slot, addr) in [(0, [0, 1, 2, 3, 4, 5, 6]), (1, [2, 1, 2, 3, 4, 5, 193])] {
            event[8..15].copy_from_slice(&addr);
            let begin = || {
                let mut p = Bonding::start(&store, slot)
                    .unwrap()
                    .connected(3, &event)
                    .unwrap();
                assert_eq!(p.receive(&link(), &PARAMS), Step::Parameters);
                assert_eq!(p.receive(&link(), &DH), Step::Exchange(0x20010000));
                p
            };
            assert_eq!(begin().receive(&link(), &BONDED), Step::Reject);
            let mut status = BONDED;
            status[13] = 0;
            let mut p = begin();
            assert_eq!(p.receive(&link(), &status), Step::Waiting);
            assert_eq!(p.receive(&link(), &SECURITY), Step::Ready);
            let mut key = [5; 17];
            key[16] = 0x41;
            let (_, mut pending) = p.finish(link(), &key, &[0; 23]).unwrap();
            pending.save(&mut store, &mut flash, &[7; 9]).await.unwrap();
            store = Bonds::load(&mut flash).await.unwrap();
            let peer = Peer::at(&store, slot).unwrap();
            assert!(!peer.has_irk());
            let resume = peer.reconnect(&link(), &event).unwrap();
            assert!(resume.authorise(link()).is_none());
            for at in [4, 8, 9] {
                let mut bad = event;
                bad[at] ^= 1;
                assert!(peer.reconnect(&link(), &bad).is_none());
            }
        }
    });
}

#[test]
fn after_restart_only_the_selected_identity_and_paired_link_can_type() {
    block_on(async {
        let mut flash = Flash::new();
        let mut store = Bonds::load(&mut flash).await.unwrap();
        let link = || Link::new(3, 247).unwrap();
        for slot in 0..5 {
            let mut pairing = start_bond(&store, slot, &link());
            assert_eq!(pairing.receive(&link(), &BONDED), Step::Waiting);
            assert_eq!(pairing.receive(&link(), &SECURITY), Step::Ready);
            let mut key = [slot + 1; 17];
            key[16] = 0x41;
            let mut id = [slot + 6; 23];
            id[16] = 0;
            let (connected, mut peer) = pairing.finish(link(), &key, &id).unwrap();
            assert!(connected.paired());
            peer.save(&mut store, &mut flash, &[slot; 16])
                .await
                .unwrap();
            assert_eq!(Bonding::start(&store, slot).err(), Some(Error::Occupied));
        }
        drop(store);
        let mut store = Bonds::load(&mut flash).await.unwrap();
        let mut connected = [0; 44];
        connected[..6].copy_from_slice(&[0x10, 0, 44, 0, 3, 0]);
        connected[8] = 1;
        connected[9..15].fill(10);
        connected[15] = 1;
        let mut info = [0; 28];
        info[..6].copy_from_slice(&[0x14, 0, 28, 0, 3, 0]);
        info[8..15].copy_from_slice(&connected[8..15]);
        info[26] = 1;
        for slot in 0..4 {
            store = store.select(&mut flash, slot).await.unwrap();
            let other = Peer::load(&store).unwrap();
            assert_eq!(other.attributes(), [slot; 16]);
            assert!(other.reconnect(&link(), &connected).is_none());
        }
        store = store.select(&mut flash, 4).await.unwrap();
        let peer = Peer::load(&store).unwrap();
        assert_eq!(peer.attributes(), [4; 16]);
        let start = || peer.reconnect(&link(), &connected).unwrap();
        for offset in [0, 2, 4, 9, 16, 25, 26] {
            let mut bad = info;
            bad[offset] ^= 1;
            let mut attempt = start();
            assert_eq!(attempt.receive(&bad, |_, _| panic!()), Step::Reject);
            assert_eq!(attempt.receive(&SECURITY, |_, _| panic!()), Step::Reject);
            assert!(attempt.authorise(link()).is_none());
        }
        let mut private = info;
        private[8..15].copy_from_slice(&[4, 1, 2, 3, 4, 5, 0x46]);
        let mut resolved = start();
        assert_eq!(
            resolved.receive(&private, |handle, _| handle == 3),
            Step::Waiting
        );
        assert_eq!(resolved.receive(&SECURITY, |_, _| panic!()), Step::Ready);
        assert!(resolved.authorise(link()).is_some());
        let mut direct = connected;
        direct[8] = 0;
        let mut unresolved = peer.reconnect(&link(), &direct).unwrap();
        assert_eq!(unresolved.receive(&private, |_, _| panic!()), Step::Reject);
        for offset in [4, 8, 14] {
            let mut invalid = private;
            invalid[offset] ^= 0x40;
            assert_eq!(start().receive(&invalid, |_, _| panic!()), Step::Reject);
        }
        for flags in 0..=u8::MAX {
            let mut request = info;
            request[26] = flags;
            let mut attempt = start();
            let valid = flags & 7 == 1;
            let step = attempt.receive(&request, |_, _| {
                assert!(valid);
                true
            });
            if valid {
                assert_eq!(step, Step::Waiting);
            } else {
                assert_eq!(step, Step::Reject);
                assert_eq!(attempt.rejection_detail(0x14), 0x314);
            }
            assert!(attempt.authorise(link()).is_none());
        }
        assert_eq!(start().receive(&SECURITY, |_, _| panic!()), Step::Reject);
        assert_eq!(start().receive(&info, |_, _| false), Step::Reject);
        for id in [0x12, 0x21, 0x22, 0x23, 0x24, 0x39, 0x55] {
            let update = [id, 0, 8, 0, 3, 0, 0, 0];
            let mut resume = start();
            assert_eq!(resume.receive(&update, |_, _| panic!()), Step::Forward);
            assert_eq!(resume.receive(&info, |_, _| true), Step::Waiting);
            assert_eq!(resume.receive(&update, |_, _| panic!()), Step::Forward);
            assert_eq!(resume.receive(&SECURITY, |_, _| panic!()), Step::Ready);
            assert!(resume.authorise(link()).is_some());
        }
        for level in [0x21, 0x31, 0x41] {
            let mut resume = start();
            assert_eq!(
                resume.receive(&info, |handle, key| handle == 3 && key[..16] == [5; 16]),
                Step::Waiting
            );
            let mut security = SECURITY;
            security[8] = level;
            let outcome = resume.receive(&security, |_, _| panic!());
            if level == LEVEL {
                assert_eq!(outcome, Step::Ready);
                let authorised = resume.authorise(link()).unwrap();
                assert!(authorised.paired());
            } else {
                assert_eq!(outcome, Step::Reject);
                assert!(resume.authorise(link()).is_none());
            }
        }
        let mut legacy = store.peer().unwrap().to_vec();
        legacy[2 + 16] = 0x43;
        store.commit(&mut flash, 4, &legacy).await.unwrap();
        let store = Bonds::load(&mut flash).await.unwrap();
        let peer = Peer::load(&store).unwrap();
        for level in [0x21, 0x41] {
            let mut resume = peer.reconnect(&link(), &connected).unwrap();
            assert_eq!(
                resume.receive(&info, |_, key| key[16] == 0x43),
                Step::Waiting
            );
            let mut security = SECURITY;
            security[8] = level;
            let step = resume.receive(&security, |_, _| panic!());
            if level == 0x41 {
                assert_eq!(step, Step::Ready);
                let mut link = resume.authorise(link()).unwrap();
                assert_eq!(
                    link.receive(&super::super::tests::service(), &SECURITY, |_, _| true),
                    super::super::Action::Close
                );
            } else {
                assert_eq!(step, Step::Reject);
                assert!(resume.authorise(link()).is_none());
            }
        }
        let store = store.forget(&mut flash, 4).await.unwrap();
        assert_eq!(Peer::load(&store).err(), Some(Error::Slot));
        assert_eq!(store.occupied(), [true, true, true, true, false]);
    });
}

#[test]
fn requires_both_pairing_success_and_full_strength_encryption_for_the_same_link() {
    let link = || Link::new(3, 247).unwrap();
    for (first, second) in [(&STATUS[..], &SECURITY[..]), (&SECURITY[..], &STATUS[..])] {
        let mut p = begin(&link());
        assert_eq!(p.receive(&link(), first), Step::Waiting);
        assert!(p.authorise(link()).is_none());
        let mut p = begin(&link());
        assert_eq!(p.receive(&link(), first), Step::Waiting);
        assert_eq!(p.receive(&link(), second), Step::Ready);
        let mut secured = p.authorise(link()).unwrap();
        assert!(secured.paired());
        let mut downgrade = SECURITY;
        downgrade[9] = 15;
        assert_eq!(
            secured.receive(&super::super::tests::service(), &downgrade, |_, _| true),
            super::super::Action::Close
        );
        let mut p = begin(&link());
        assert_eq!(p.receive(&link(), first), Step::Waiting);
        assert_eq!(p.receive(&link(), second), Step::Ready);
        assert!(p.authorise(Link::new(4, 247).unwrap()).is_none());
    }
}

#[test]
fn failure_cannot_be_repaired_by_a_late_success() {
    let link = Link::new(3, 247).unwrap();
    for (data, at, value) in [
        (&SECURITY[..], 8, 0x31),
        (&SECURITY, 9, 15),
        (&SECURITY, 4, 4),
        (&STATUS, 8, 0x81),
        (&STATUS, 8, 0x84),
        (&STATUS, 9, 0),
        (&STATUS, 10, 1),
        (&STATUS, 0, 0x11),
        (&STATUS, 2, 11),
        (&REQUEST, 8, 1),
    ] {
        let mut bytes = [0; 14];
        let bad = &mut bytes[..data.len()];
        bad.copy_from_slice(data);
        bad[at] = value;
        let mut p = begin(&link);
        assert_eq!(p.receive(&link, bad), Step::Reject);
        assert_eq!(p.receive(&link, &STATUS), Step::Reject);
        assert_eq!(p.receive(&link, &SECURITY), Step::Reject);
        assert!(p.authorise(Link::new(3, 247).unwrap()).is_none());
    }
    for (index, value) in [(8, 0x40), (8, 0x54), (8, 0x84), (10, 15)] {
        let mut params = PARAMS;
        params[index] = value;
        assert_eq!(Pairing::default().receive(&link, &params), Step::Reject);
    }
    let mut p = Pairing::default();
    assert_eq!(p.receive(&link, &PARAMS), Step::Parameters);
    assert_eq!(p.receive(&link, &STATUS), Step::Reject);
}

#[test]
fn advertising_waits_for_live_scanners_and_a_clean_release() {
    let pad = Keypad::default();
    assert_eq!(pad.missing(), 3);
    for (columns, held, missing) in [(0xff, 0, 2), (0xff00, 0, 1), (0xffff, 4, 0)] {
        pad.filter([held, 0, 0, 0, 0], columns, 0);
        assert_eq!(pad.missing(), missing);
        assert!(poll_once(pad.wait_ready()).is_pending());
    }
    pad.filter([0; 5], u16::MAX, 1);
    pad.filter([0; 5], 0xff, 2);
    assert!(poll_once(pad.wait_ready()).is_pending());
    pad.filter([0; 5], u16::MAX, 3);
    assert!(poll_once(pad.wait_ready()).is_ready());
    pad.filter([0; 5], 0xff, 4);
    assert!(poll_once(pad.wait_ready()).is_pending());
}

#[test]
fn pairing_suppresses_keys_until_both_scanners_report_release() {
    let pad = Keypad::default();
    for rows in [[2, 0, 0, 0, 0], [0, 0, 1 << 12, 0, 0]] {
        assert_eq!(pad.filter(rows, u16::MAX, 0), [0; 5]);
    }
    assert!(!pad.connected());
    assert!(pad.resume());
    pad.filter([0; 5], 0, 0);
    assert_eq!(pad.filter([2, 0, 0, 0, 0], u16::MAX, 0), [0; 5]);
    pad.filter([0; 5], u16::MAX, 0);
    assert_eq!(pad.filter([2, 0, 0, 0, 0], u16::MAX, 0), [2, 0, 0, 0, 0]);
}

#[test]
fn returning_to_usb_requires_a_continuous_hold_then_a_clean_release() {
    let pad = Keypad::default();
    let both = u16::MAX;
    let corners = [0x8001, 0, 0, 0, 0];
    pad.filter(corners, both, 0);
    pad.filter(corners, both, 1500);
    pad.filter([0; 5], both, 1501);
    assert!(pad.resume());
    pad.filter([0; 5], both, 1504);
    for (columns, rows) in [
        (0xff, corners),
        (both, [0x8001, 2, 0, 0, 0]),
        (both, [1, 0, 0, 0, 0]),
        (both, [0x8000, 0, 0, 0, 0]),
    ] {
        assert_eq!(pad.filter(corners, both, 2000), [0; 5]);
        assert_eq!(pad.filter(rows, columns, 2900)[0], 0);
        pad.filter(corners, both, 3000);
        pad.filter(corners, both, 3999);
        pad.filter([0; 5], both, 4000);
        assert!(poll_once(pad.wait_for_usb()).is_pending());
    }
    pad.filter(corners, both, u32::MAX - 499);
    pad.filter(corners, both, 500);
    pad.filter([1, 0, 0, 0, 0], both, 501);
    pad.filter([0; 5], 0xff, 502);
    assert!(poll_once(pad.wait_for_usb()).is_pending());
    pad.filter([0; 5], both, 503);
    assert!(poll_once(pad.wait_for_usb()).is_ready());
}

#[test]
fn both_strips_chase_during_pairing_then_restore_the_layer_without_changing_settings() {
    pairing_lights(None);
}

#[test]
fn reconnecting_either_scanner_preserves_the_chase() {
    for side in 0..2 {
        pairing_lights(Some(side));
    }
}

fn pairing_lights(restart: Option<usize>) {
    use crate::{Events, bridge::Bridge};
    use defy_half::{Half, Spi};
    use dygma_protocol::{Error, Side, spi::MAX_TRANSFER};
    use dygma_split_link::wired::Port;

    struct Socket<'a>(&'a Bridge<'a>, Port, u32);
    impl Spi for Socket<'_> {
        fn exchange(&mut self, bytes: &mut [u8]) -> Result<(), Error> {
            let mut reply = [255; MAX_TRANSFER];
            let n = self.0.response(self.1, &mut reply);
            assert!(n <= bytes.len());
            self.0.transfer(self.1, self.2, bytes)?;
            bytes.copy_from_slice(&reply[..bytes.len()]);
            Ok(())
        }
    }

    struct MissedPoll;
    impl Spi for MissedPoll {
        fn exchange(&mut self, bytes: &mut [u8]) -> Result<(), Error> {
            assert_eq!(bytes.len(), 2);
            bytes.fill(255);
            Ok(())
        }
    }

    let events = Events::new();
    events.display.borrow_mut().state.palette[..4].copy_from_slice(&[255, 0, 0, 0]);
    let pad = Keypad::temporary();
    let bridge = Bridge::pairing(&events, &pad);
    let mut halves = [Half::new(Side::Left), Half::new(Side::Right)];
    let mut visited = [false; 53];
    for now in 0..2300 {
        bridge.tick(now, [true; 2]);
        if now == 2220 {
            assert!(pad.resume());
            events.set_configured(true);
        }
        for (i, port) in [Port::One, Port::Two].into_iter().enumerate() {
            let rows = [0; 5];
            if restart == Some(i) && now == 1814 {
                assert!(halves[i].scan(&mut MissedPoll, now, rows).is_err());
                assert!(!halves[i].online());
            } else {
                halves[i]
                    .scan(&mut Socket(&bridge, port, now), now, rows)
                    .unwrap();
            }
            if now >= 2250 {
                assert_eq!(halves[i].lights().rgbw(35), [255, 0, 0, 0]);
                assert_eq!(halves[i].lights().layer(), Some(0));
            }
        }
        if now == 60 || now == 100 {
            let lit = |i: usize| {
                (0..35)
                    .filter(|&key| halves[i].lights().rgbw(key) != [0; 4])
                    .count()
            };
            assert_eq!(lit(0), 6);
            assert_eq!(lit(1), 6);
            assert_eq!(halves[1].lights().rgbw(18), [0; 4]);
        }
        if (16..2220).contains(&now) {
            let [left, right] = halves
                .each_ref()
                .map(|half| half.lights().strip_buffer(255));
            assert_eq!(left, right, "chase out of sync at {now} ms");
            assert_eq!(left.iter().filter(|&&v| v != 0).count(), 2);
            for (seen, colour) in visited.iter_mut().zip(left) {
                *seen |= colour != 0;
            }
        }
        assert_eq!(events.display.borrow().mode(), 0);
    }
    assert_eq!(visited, [true; 53]);
}

#[test]
fn slot_subscriptions_only_refresh_for_the_same_peer() {
    block_on(async {
        let mut flash = Flash::new();
        let mut store = Bonds::load(&mut flash).await.unwrap();
        let mut key = [5; 17];
        key[16] = 0x41;
        let mut identity = [6; 23];
        identity[16] = 0;
        for slot in [0, 3] {
            identity[17] = slot + 1;
            let link = Link::new(3, 247).unwrap();
            let mut bond = start_bond(&store, slot, &link);
            assert_eq!(bond.receive(&link, &BONDED), Step::Waiting);
            assert_eq!(bond.receive(&link, &SECURITY), Step::Ready);
            let (_, mut pending) = bond.finish(link, &key, &identity).unwrap();
            pending
                .save(&mut store, &mut flash, &[slot; 3])
                .await
                .unwrap();
        }
        for invalid in [&[][..], &[1; bonded::MAX_ATTRIBUTES + 1][..]] {
            let mut pending = Peer::refresh(&store, 0).unwrap();
            assert_eq!(
                pending.save(&mut store, &mut flash, invalid).await,
                Err(Error::Length)
            );
            assert_eq!(store.selected(), 3);
        }
        Peer::refresh(&store, 0)
            .unwrap()
            .save(&mut store, &mut flash, &[8; bonded::MAX_ATTRIBUTES])
            .await
            .unwrap();
        let mut store = Bonds::load(&mut flash).await.unwrap();
        assert_eq!(store.selected(), 0);
        assert_eq!(
            Peer::load(&store).unwrap().attributes(),
            [8; bonded::MAX_ATTRIBUTES]
        );
        assert_eq!(Peer::at(&store, 3).unwrap().attributes(), [3; 3]);
        let mut stale = Peer::refresh(&store, 0).unwrap();
        store.clear(&mut flash, 0).await.unwrap();
        assert_eq!(
            stale.save(&mut store, &mut flash, &[9]).await,
            Err(Error::Slot)
        );
        assert_eq!(
            Bonds::load(&mut flash).await.unwrap().occupied(),
            [false, false, false, true, false]
        );
    });
}

#[test]
fn the_scanner_menu_requires_a_clean_gesture_before_removing_a_device() {
    use dygma_connection::channel::Choice;
    let keypad = Keypad::default();
    let mut menu = core::pin::pin!(keypad.choose([false, true, false, false, true]));
    assert!(poll_once(menu.as_mut()).is_pending());
    let down = [0, 1 << 2, 0, 0, 0];
    for (time, rows, columns) in [
        (0, down, u16::MAX),
        (900, down, u16::MAX),
        (3200, [0; 5], u16::MAX),
        (3300, down, u16::MAX),
        (3500, down, 0xff),
        (6600, down, u16::MAX),
        (6800, [0; 5], u16::MAX),
        (6900, down, u16::MAX),
        (7899, down, u16::MAX),
    ] {
        assert_eq!(keypad.filter(rows, columns, time), [0; 5]);
        assert!(poll_once(menu.as_mut()).is_pending());
    }
    assert_eq!(keypad.filter(down, u16::MAX, 7900), [0; 5]);
    assert_eq!(poll_once(menu.as_mut()), Poll::Ready(Choice::Forget(1)));
    let mut refreshed = core::pin::pin!(keypad.choose([false, false, false, false, true]));
    assert!(poll_once(refreshed.as_mut()).is_pending());
    assert_eq!(keypad.advertising().unwrap().paired, 1 << 4);
    for (time, rows) in [
        (9901, down),
        (13000, down),
        (13001, [0; 5]),
        (13002, [1 << 2, 0, 0, 0, 0]),
    ] {
        assert_eq!(keypad.filter(rows, u16::MAX, time), [0; 5]);
        assert!(poll_once(refreshed.as_mut()).is_pending());
    }
    keypad.filter([0; 5], u16::MAX, 13003);
    assert_eq!(poll_once(refreshed.as_mut()), Poll::Ready(Choice::Pair(1)));
}

#[test]
fn mapped_bluetooth_reopens_after_release_and_can_switch_then_exit() {
    use dygma_connection::channel::Choice;
    let pad = Keypad::mapped();
    let top = [1, 0, 0, 0, 0];
    for (pos, expected) in [(0, Choice::Reconnect(1)), (17, Choice::Exit)] {
        assert!(pad.resume());
        pad.filter([0; 5], u16::MAX, 0);
        let mut key = [0; 5];
        key[pos / 16] = 1 << (pos % 16);
        assert_eq!(pad.filter_mapped(key, u16::MAX, 1, |p| p == pos), [0; 5]);
        assert!(poll_once(pad.wait_for_usb()).is_pending());
        pad.filter([0; 5], u16::MAX, 2);
        assert!(poll_once(pad.wait_for_usb()).is_ready());
        assert!(pad.reopen());
        let mut menu = core::pin::pin!(pad.choose([true, true, false, false, false]));
        assert!(poll_once(menu.as_mut()).is_pending());
        assert!(!pad.reopen());
        pad.filter(top, u16::MAX, 3);
        assert!(poll_once(menu.as_mut()).is_pending());
        pad.filter([0; 5], u16::MAX, 4);
        pad.filter(if pos == 0 { [4, 0, 0, 0, 0] } else { top }, u16::MAX, 5);
        pad.filter([0; 5], u16::MAX, 6);
        assert_eq!(poll_once(menu.as_mut()), Poll::Ready(expected));
    }
}

#[test]
fn cancelling_during_pairing_allows_a_fresh_slot_selection() {
    use dygma_connection::channel::Choice;
    let pad = Keypad::mapped();
    let sample = |top| assert_eq!(pad.filter([top, 0, 0, 0, 0], u16::MAX, 0), [0; 5]);
    for (key, expected) in [(8, Choice::Pair(2)), (2, Choice::Reconnect(0))] {
        let mut menu = core::pin::pin!(pad.choose([true, false, false, false, false]));
        assert!(poll_once(menu.as_mut()).is_pending());
        sample(0);
        sample(key);
        sample(0);
        assert_eq!(poll_once(menu.as_mut()), Poll::Ready(expected));
        assert!(poll_once(pad.wait_for_cancel()).is_pending());
        if key == 8 {
            sample(4);
            sample(0);
            sample(1);
            assert!(poll_once(pad.wait_for_cancel()).is_ready());
            sample(0);
        }
    }
    assert!(pad.resume());
}

#[test]
fn dock_starts_saved_reconnect_on_press_but_waits_for_the_selecting_hand_to_type() {
    use dygma_connection::channel::Choice;
    let pad = Keypad::docked();
    let mut menu = core::pin::pin!(pad.choose([true, false, false, false, false]));
    assert!(poll_once(menu.as_mut()).is_pending());
    let left = 0xff;
    let right = 0xff00;
    for (ms, columns, top, below) in [
        (0, left, 2, 0),
        (1, left, 0, 0),
        (4, left, 0, 2),
        (900, left, 0, 2),
        (3101, left, 0, 0),
        (3102, left, 6, 0),
        (3103, right, 0, 0),
        (3104, u16::MAX, 2, 0),
        (3105, u16::MAX, 0, 0),
        (3106, u16::MAX, 2, 1),
        (3107, u16::MAX, 2, 1),
        (3108, left, 0, 0),
    ] {
        assert_eq!(pad.filter([top, below, 0, 0, 0], columns, ms), [0; 5]);
        assert!(poll_once(menu.as_mut()).is_pending());
    }
    pad.filter([2, 0, 0, 0, 0], left, 3109);
    assert!(poll_once(pad.wait_ready()).is_ready());
    assert_eq!(poll_once(menu.as_mut()), Poll::Ready(Choice::Reconnect(0)));
    assert!(pad.resume());
    pad.filter([0; 5], right, 3110);
    let letter = [0, 0, 4, 0, 0];
    assert_eq!(pad.filter(letter, left, 3111), [0; 5]);
    pad.filter([0; 5], left, 3112);
    assert_eq!(pad.filter(letter, left, 3113), letter);
    let other = [0, 0, 0x400, 0, 0];
    assert_eq!(pad.filter(other, u16::MAX, 3114), other);
}

#[test]
fn dock_menu_keeps_the_host_until_a_different_saved_slot_is_chosen() {
    use dygma_connection::channel::Choice;
    let pad = Keypad::docked();
    let occupied = [true, true, false, false, false];
    let empty = [0; 5];
    let letter = [0, 0, 8, 0, 0];
    let mut menu = core::pin::pin!(pad.choose(occupied));
    assert!(poll_once(menu.as_mut()).is_pending());
    assert!(pad.advertising().is_none());
    pad.filter(empty, u16::MAX, 0);
    pad.filter([2, 0, 0, 0, 0], u16::MAX, 1);
    assert_eq!(poll_once(menu.as_mut()), Poll::Ready(Choice::Reconnect(0)));
    assert!(pad.advertising().is_none());
    assert!(pad.resume());
    pad.filter(empty, u16::MAX, 2);
    for (position, choice) in [(0, 1), (0, 2), (17, 0), (0, 4)] {
        let mut key = empty;
        key[position / 16] = 1 << (position % 16);
        let scan = |rows, ms| pad.filter_mapped(rows, 0xff, ms, |p| p == position);
        assert_eq!(scan(key, 3), empty);
        assert_eq!(scan(empty, 4), empty);
        assert!(poll_once(pad.wait_for_usb()).is_pending());
        assert!(pad.pairing());
        assert!(pad.advertising().is_none());
        assert_eq!(scan(letter, 5), empty);
        scan(empty, 6);
        scan([0, 8, 0, 0, 0], 7);
        scan(empty, 8);
        assert!(pad.pairing());
        assert!(pad.advertising().is_none());
        let selected = if choice == 0 {
            key
        } else {
            [choice, 0, 0, 0, 0]
        };
        assert_eq!(scan(selected, 9), empty);
        if choice == 4 {
            assert!(poll_once(pad.wait_for_usb()).is_ready());
            assert!(pad.reopen());
            assert_eq!(
                poll_once(pad.choose(occupied)),
                Poll::Ready(Choice::Reconnect(1))
            );
            assert!(pad.resume());
        }
        assert_eq!(scan(selected, 10), empty);
        assert_eq!(scan(empty, 11), empty);
        assert!(poll_once(pad.wait_for_usb()).is_pending());
        assert!(pad.advertising().is_none());
        assert_eq!(scan(letter, 12), letter);
        scan(empty, 13);
    }
}

#[test]
fn dropped_host_in_dock_menu_retries_only_the_active_saved_slot() {
    use dygma_connection::channel::Choice;
    let pad = Keypad::docked();
    let occupied = [true, true, false, false, false];
    let empty = [0; 5];
    let mut menu = core::pin::pin!(pad.choose(occupied));
    assert!(poll_once(menu.as_mut()).is_pending());
    assert!(!pad.retry_dock_menu());
    pad.filter(empty, 255, 0);
    pad.filter([4, 0, 0, 0, 0], 255, 1);
    assert_eq!(poll_once(menu.as_mut()), Poll::Ready(Choice::Reconnect(1)));
    assert!(pad.resume());
    pad.filter(empty, 255, 2);
    assert!(!pad.retry_dock_menu());
    pad.filter_mapped([1, 0, 0, 0, 0], 255, 3, |pos| pos == 0);
    pad.filter(empty, 255, 4);
    assert!(pad.retry_dock_menu());
    assert!(!pad.retry_dock_menu());
    assert_eq!(
        poll_once(pad.choose(occupied)),
        Poll::Ready(Choice::Reconnect(1))
    );
    pad.filter(empty, 255, 5);
    assert!(poll_once(pad.wait_ready()).is_ready());
    assert!(pad.resume());
    pad.filter(empty, 255, 6);
    assert_eq!(pad.filter([0, 0, 8, 0, 0], 255, 7), [0, 0, 8, 0, 0]);
}

#[test]
fn dock_pairs_an_empty_slot_and_lists_it_once_saved() {
    use dygma_connection::channel::Choice;
    let pad = Keypad::docked();
    let empty = [0; 5];
    {
        let mut menu = core::pin::pin!(pad.choose([false, true, false, false, false]));
        assert!(poll_once(menu.as_mut()).is_pending());
        pad.filter(empty, u16::MAX, 0);
        pad.filter([2, 0, 0, 0, 0], u16::MAX, 1);
        assert_eq!(poll_once(menu.as_mut()), Poll::Ready(Choice::Pair(0)));
    }
    let lights = pad.selector().unwrap();
    assert_eq!(lights.selected, Some(0));
    pad.filter(empty, u16::MAX, 2);
    assert!(pad.resume());
    assert!(pad.selector().is_none());
    pad.filter(empty, u16::MAX, 20);
    pad.saved(0);
    let scan = |rows, ms| pad.filter_mapped(rows, u16::MAX, ms, |p| p == 0);
    scan([1, 0, 0, 0, 0], 21);
    scan(empty, 22);
    assert_eq!(pad.selector().unwrap().paired, 3);
    assert_eq!(pad.selector().unwrap().connected, Some(0));
}

#[test]
fn dock_removal_needs_a_continuous_one_second_hold_on_a_live_half() {
    use dygma_connection::channel::Choice;
    for (keys, mask, slot) in [(2u16, 0xffu16, 0), (1 << 12, 0xff00, 2)] {
        for (lost, second, removed) in [(None, 0, true), (Some(500), 0, false), (None, 4, false)] {
            let pad = Keypad::docked();
            let mut menu = core::pin::pin!(pad.choose([true, false, true, false, false]));
            assert!(poll_once(menu.as_mut()).is_pending());
            let start = u32::MAX - 300;
            pad.filter([0; 5], u16::MAX, start);
            for ms in 1..1001 {
                let gone = lost == Some(ms);
                let row = if gone {
                    0
                } else {
                    keys | if ms > 10 { second } else { 0 }
                };
                let columns = if gone { !mask } else { u16::MAX };
                pad.filter([0, row, 0, 0, 0], columns, start.wrapping_add(ms));
            }
            assert!(poll_once(menu.as_mut()).is_pending());
            pad.filter(
                [0, keys | second, 0, 0, 0],
                u16::MAX,
                start.wrapping_add(1001),
            );
            assert_eq!(
                poll_once(menu.as_mut()),
                if removed {
                    Poll::Ready(Choice::Forget(slot))
                } else {
                    Poll::Pending
                }
            );
        }
    }
}

#[test]
fn removing_from_the_connected_dock_menu_keeps_or_drops_the_right_host() {
    use dygma_connection::channel::Choice;
    let empty = [0; 5];
    for removed in [0u8, 1] {
        let pad = Keypad::docked();
        let mut occupied = [true, true, false, false, false];
        {
            let mut menu = core::pin::pin!(pad.choose(occupied));
            assert!(poll_once(menu.as_mut()).is_pending());
            pad.filter(empty, u16::MAX, 0);
            pad.filter([2, 0, 0, 0, 0], u16::MAX, 1);
            assert_eq!(poll_once(menu.as_mut()), Poll::Ready(Choice::Reconnect(0)));
        }
        assert!(pad.resume());
        pad.filter(empty, u16::MAX, 2);
        let scan = |rows, ms| pad.filter_mapped(rows, u16::MAX, ms, |p| p == 0);
        scan([1, 0, 0, 0, 0], 3);
        scan(empty, 4);
        assert_eq!(pad.selector().unwrap().connected, Some(0));
        let hold = [0, 2 << removed, 0, 0, 0];
        scan(hold, 5);
        assert!(poll_once(pad.wait_for_usb()).is_pending());
        scan(hold, 1004);
        assert!(poll_once(pad.wait_for_usb()).is_pending());
        scan(hold, 1005);
        assert!(poll_once(pad.wait_for_usb()).is_ready());
        assert_eq!(
            poll_once(pad.choose(occupied)),
            Poll::Ready(Choice::Forget(removed))
        );
        occupied[usize::from(removed)] = false;
        let mut next = core::pin::pin!(pad.choose(occupied));
        if removed == 1 {
            assert_eq!(poll_once(next.as_mut()), Poll::Ready(Choice::Reconnect(0)));
            continue;
        }
        assert!(poll_once(next.as_mut()).is_pending());
        let lights = pad.selector().unwrap();
        assert_eq!((lights.paired, lights.connected), (2, None));
        scan(hold, 3006);
        scan(hold, 6100);
        assert!(poll_once(next.as_mut()).is_pending());
        scan(empty, 6101);
        scan([2, 0, 0, 0, 0], 6102);
        assert_eq!(poll_once(next.as_mut()), Poll::Ready(Choice::Pair(0)));
    }
}

pub(in crate::ble_host) fn paired(link: Link) -> Link {
    let mut p = begin(&link);
    assert_eq!(p.receive(&link, &STATUS), Step::Waiting);
    assert_eq!(p.receive(&link, &SECURITY), Step::Ready);
    p.authorise(link).unwrap()
}
