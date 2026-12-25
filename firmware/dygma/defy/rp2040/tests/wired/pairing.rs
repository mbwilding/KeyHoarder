use super::*;
use defy_half::pairing::{self, Sector, load, plan};
use dygma_protocol::rf::Address;

fn pair(sectors: &[Sector; 2], target: Address) -> [Half; 2] {
    let mut n = neuron();
    let mut halves = std::array::from_fn(|i| {
        let bytes = load(&sectors[i]).unwrap().map_or([255; 4], |a| *a.bytes());
        Half::with_stored_address([Side::Left, Side::Right][i], bytes)
    });
    for now in 0..=50 {
        if now == 50 {
            assert!(n.controller.request_rf_pairing(target));
        }
        for (i, half) in halves.iter_mut().enumerate() {
            if now == 50 {
                assert!(plan(&sectors[i], half, target).unwrap().is_none());
            }
            half.scan(
                &mut Socket(&mut n, [Port::One, Port::Two][i], now),
                now,
                [0; 5],
            )
            .unwrap();
            if now == 50 {
                assert_eq!(half.rf_address(), Some(target));
            }
        }
    }
    halves
}

#[test]
fn interrupted_pairing_can_retry_without_erasing_the_other_address() {
    let target = radio_startup::address();
    for (base, prior) in [
        (u32::MAX, None),
        (0, None),
        (0x76543210, None),
        (0x76543210, Address::new(0x12345679)),
    ] {
        let mut sector = [255; 4096];
        sector[..4].copy_from_slice(&base.to_le_bytes());
        if let Some(old) = prior {
            let halves = pair(&[sector; 2], old);
            let previous = plan(&sector, &halves[0], old).unwrap().unwrap();
            sector[256..512].copy_from_slice(&previous.page);
        }
        let mut sectors = [sector; 2];
        let halves = pair(&sectors, target);
        for (i, half) in halves.iter().enumerate() {
            let update = plan(&sectors[i], half, target).unwrap().unwrap();
            let mut bits = Vec::new();
            for (index, byte) in update.page.iter().enumerate() {
                for shift in 0..8 {
                    if byte & (1u8 << shift) == 0 {
                        bits.push((update.offset + index, 1u8 << shift));
                    }
                }
            }
            assert_eq!(bits.len(), 96);
            for _ in 0..2 {
                bits.reverse();
                let mut partial = sector;
                for (offset, mask) in &bits {
                    assert_eq!(load(&partial), Ok(prior.or(Address::new(base))));
                    let mut retry = partial;
                    let next = plan(&retry, half, target).unwrap().unwrap();
                    assert!(
                        retry[next.offset..next.offset + 256]
                            .iter()
                            .all(|&b| b == 255)
                    );
                    retry[next.offset..next.offset + 256].copy_from_slice(&next.page);
                    assert_eq!(load(&retry), Ok(Some(target)));
                    partial[*offset] &= !mask;
                }
                assert_eq!(load(&partial), Ok(Some(target)));
                assert_eq!(partial[..update.offset], sector[..update.offset]);
                sectors[i] = partial;
            }
            assert!(plan(&sectors[i], half, target).unwrap().is_none());
            if i == 0 {
                let restarted = pair(&sectors, target);
                assert!(plan(&sectors[0], &restarted[0], target).unwrap().is_none());
                assert!(plan(&sectors[1], &restarted[1], target).unwrap().is_some());
            }
        }
        for (side, sector) in [Side::Left, Side::Right].into_iter().zip(sectors) {
            let mut half =
                Half::with_stored_address(side, *load(&sector).unwrap().unwrap().bytes());
            let _radio = radio_startup::open(&mut half, side);
        }
    }
}

#[test]
fn full_or_unrecognised_storage_never_schedules_an_erase() {
    let mut sectors = [[255; 4096]; 2];
    for value in 1..=16 {
        let target = Address::new(value).unwrap();
        let halves = pair(&sectors, target);
        for (sector, half) in sectors.iter_mut().zip(&halves) {
            if value == 16 {
                assert!(matches!(
                    plan(sector, half, target),
                    Err(pairing::Error::Full)
                ));
                assert_eq!(load(sector), Ok(Address::new(15)));
                continue;
            }
            let update = plan(sector, half, target).unwrap().unwrap();
            sector[update.offset..update.offset + 256].copy_from_slice(&update.page);
            assert_eq!(load(sector), Ok(Some(target)));
        }
    }
    for index in [4, 255, 256, 272, 276, 280, 4095] {
        let mut damaged = sectors[0];
        damaged[index] = 0;
        assert_eq!(load(&damaged), Err(pairing::Error::ForeignData));
    }
}

struct Memory {
    sector: Sector,
    writes: usize,
    limit: usize,
    fail: bool,
}

impl pairing::Storage for Memory {
    fn sector(&self) -> &Sector {
        &self.sector
    }

    fn program(&mut self, update: &pairing::Update) -> Result<(), pairing::Error> {
        assert!(update.offset >= 256 && update.offset.is_multiple_of(256));
        let page = &mut self.sector[update.offset..update.offset + 256];
        assert!(page.iter().all(|&v| v == 255));
        self.writes += 1;
        page[..self.limit].copy_from_slice(&update.page[..self.limit]);
        if self.fail {
            Err(pairing::Error::Program)
        } else {
            Ok(())
        }
    }
}

#[test]
fn cable_pairing_persists_once_and_reboots_on_the_new_address() {
    let target = radio_startup::address();
    let mut original = [255; 4096];
    original[..4].copy_from_slice(&0x76543210u32.to_le_bytes());
    for (i, side) in [Side::Left, Side::Right].into_iter().enumerate() {
        for limit in 0..=24 {
            for fail in [false, true] {
                let mut memory = Memory {
                    sector: original,
                    writes: 0,
                    limit,
                    fail,
                };
                let mut half = pair(&[original; 2], target).into_iter().nth(i).unwrap();
                let expected = if fail {
                    Err(pairing::Error::Program)
                } else if limit < 24 {
                    Err(pairing::Error::Readback)
                } else {
                    Ok(true)
                };
                assert_eq!(half.save_pairing(&mut memory), expected);
                assert_eq!(half.save_pairing(&mut memory), Ok(false));
                assert_eq!(memory.writes, 1);
                let boot = Half::from_pairing_sector(side, &memory.sector).unwrap();
                assert_eq!(
                    boot.rf_address(),
                    if limit < 24 {
                        Address::new(0x76543210)
                    } else {
                        Some(target)
                    }
                );
                memory.fail = false;
                memory.limit = 256;
                let mut retry = pair(&[memory.sector; 2], target)
                    .into_iter()
                    .nth(i)
                    .unwrap();
                assert_eq!(retry.save_pairing(&mut memory), Ok(limit < 24));
                assert_eq!(original[..256], memory.sector[..256]);
                let mut rebooted = Half::from_pairing_sector(side, &memory.sector).unwrap();
                assert_eq!(rebooted.rf_address(), Some(target));
                let _radio = radio_startup::open(&mut rebooted, side);
            }
        }
    }
}
