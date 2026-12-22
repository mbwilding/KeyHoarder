use super::*;
use embassy_futures::block_on;
use embedded_storage_async::nor_flash::{ErrorType, NorFlashErrorKind};

#[derive(Clone)]
pub(crate) struct Flash {
    bytes: [u8; 3 * PAGE as usize],
    left: usize,
}

impl Flash {
    pub(crate) fn new() -> Self {
        Self {
            bytes: [0xff; 3 * PAGE as usize],
            left: usize::MAX,
        }
    }

    fn at(address: u32, len: usize) -> usize {
        assert!(address >= BONDS.start && address + len as u32 <= BONDS.end);
        (address - BONDS.start) as usize
    }

    fn spend(&mut self) -> Result<(), NorFlashErrorKind> {
        self.left = self.left.checked_sub(1).ok_or(NorFlashErrorKind::Other)?;
        Ok(())
    }
}

impl ErrorType for Flash {
    type Error = NorFlashErrorKind;
}
impl ReadNorFlash for Flash {
    const READ_SIZE: usize = 1;
    async fn read(&mut self, offset: u32, data: &mut [u8]) -> Result<(), Self::Error> {
        let p = Self::at(offset, data.len());
        data.copy_from_slice(&self.bytes[p..p + data.len()]);
        Ok(())
    }
    fn capacity(&self) -> usize {
        BONDS.end as usize
    }
}

impl NorFlash for Flash {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = PAGE as usize;
    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Self::Error> {
        assert_eq!(from % PAGE, 0);
        assert_eq!(to - from, PAGE);
        let p = Self::at(from, Self::ERASE_SIZE);
        self.bytes[p..p + 128].fill(0xff);
        self.spend()?;
        self.bytes[p..p + Self::ERASE_SIZE].fill(0xff);
        Ok(())
    }

    async fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), Self::Error> {
        assert_eq!(offset % 4, 0);
        assert!(data.len().is_multiple_of(4));
        let p = Self::at(offset, data.len());
        for (i, word) in data.as_chunks::<4>().0.iter().enumerate() {
            let at = p + 4 * i;
            self.bytes[at] &= word[0];
            self.spend()?;
            self.bytes[at..at + 4].copy_from_slice(word);
        }
        Ok(())
    }
}

#[test]
fn five_distinct_peers_survive_reboots_and_forgetting_one_is_local() {
    block_on(async {
        let mut f = Flash::new();
        let mut peers = Bonds::load(&mut f).await.unwrap();
        assert_eq!(peers.selected(), 0);
        assert_eq!(peers.occupied(), [false; 5]);
        for i in 0..5 {
            peers = peers.select(&mut f, i).await.unwrap();
            assert!(peers.peer().is_none());
            peers = peers.pair(&mut f, &[i; MAX_PEER]).await.unwrap();
            let remaining = f.left;
            peers = peers
                .select(&mut f, i)
                .await
                .unwrap()
                .pair(&mut f, &[i; MAX_PEER])
                .await
                .unwrap();
            assert_eq!(f.left, remaining);
        }
        assert_eq!(peers.occupied(), [true; 5]);
        let peers = Bonds::load(&mut f).await.unwrap();
        assert_eq!(peers.selected(), 4);
        let peers = peers.forget(&mut f, 2).await.unwrap();
        assert_eq!(peers.selected(), 4);
        let peers = Bonds::load(&mut f).await.unwrap();
        assert_eq!(peers.selected(), 4);
        let remaining = f.left;
        let peers = peers.forget(&mut f, 2).await.unwrap();
        assert_eq!(f.left, remaining);
        assert_eq!(peers.occupied(), [true, true, false, true, true]);
        for slot in 0..5 {
            let peers = Bonds::load(&mut f)
                .await
                .unwrap()
                .select(&mut f, slot)
                .await
                .unwrap();
            let expected = [slot; MAX_PEER];
            assert_eq!(peers.peer(), (slot != 2).then_some(expected.as_slice()));
        }
    });
}

#[test]
fn channel_menu_clears_the_phone_and_preserves_the_desktop_and_laptop() {
    use crate::connection::channel::{Choice, Menu};
    block_on(async {
        let mut flash = Flash::new();
        let mut peers = Bonds::load(&mut flash).await.unwrap();
        for (slot, peer) in [b"desktop".as_slice(), b"phone", b"laptop"]
            .into_iter()
            .enumerate()
        {
            peers = peers
                .select(&mut flash, slot as u8)
                .await
                .unwrap()
                .pair(&mut flash, peer)
                .await
                .unwrap();
        }
        let mut menu = Menu::default();
        let mut sample =
            |top, below, mask, ms| menu.sample([top, below, 0, 0, 0], mask, peers.occupied(), ms);
        let all = u16::MAX;
        assert_eq!(sample(0, 0, all, 0), None);
        assert_eq!(sample(1 << 2, 0, all, 1), None);
        assert_eq!(sample(0, 0, all, 2), Some(Choice::Reconnect(1)));
        assert_eq!(sample(0, 1 << 2, all, 3), None);
        assert_eq!(sample(0, 1 << 2, all, 3002), None);
        assert_eq!(sample(0, 0, all, 3003), None);
        assert_eq!(sample(0, 1 << 2, all, 3004), None);
        assert_eq!(sample(0, 1 << 2, 0xff, 6004), None);
        assert_eq!(sample(0, 1 << 2, all, 6005), None);
        assert_eq!(sample(0, 0, all, 6006), None);
        assert_eq!(sample(0, 1 << 11, all, u32::MAX - 2999), None);
        assert_eq!(sample(0, 1 << 11, all, 0), Some(Choice::Forget(1)));
        assert_eq!(sample(0, 1 << 11, all, 3100), None);
        peers = peers.forget(&mut flash, 1).await.unwrap();
        assert_eq!(peers.peer(), Some(b"laptop".as_slice()));
        assert_eq!(peers.occupied(), [true, false, true, false, false]);
        let mut press = |top| menu.sample([top, 0, 0, 0, 0], all, peers.occupied(), 3101);
        assert_eq!(press(0), None);
        assert_eq!(press(1 << 2), None);
        assert_eq!(press(0), Some(Choice::Pair(1)));
        peers = peers
            .select(&mut flash, 1)
            .await
            .unwrap()
            .pair(&mut flash, b"replacement")
            .await
            .unwrap();
        assert_eq!(peers.peer(), Some(b"replacement".as_slice()));
        for (slot, expected) in [b"desktop".as_slice(), b"replacement", b"laptop"]
            .into_iter()
            .enumerate()
        {
            let peers = Bonds::load(&mut flash)
                .await
                .unwrap()
                .select(&mut flash, slot as u8)
                .await
                .unwrap();
            assert_eq!(peers.peer(), Some(expected));
        }
    });
}

#[test]
fn invalid_changes_and_foreign_formats_do_not_modify_flash() {
    block_on(async {
        let mut f = Flash::new();
        let peers = Bonds::load(&mut f).await.unwrap();
        assert_eq!(peers.select(&mut f, 5).await.err(), Some(Error::Slot));
        let peers = Bonds::load(&mut f).await.unwrap();
        assert_eq!(peers.forget(&mut f, 5).await.err(), Some(Error::Slot));
        for bad in [&[][..], &[0; MAX_PEER + 1]] {
            let peers = Bonds::load(&mut f).await.unwrap();
            assert_eq!(peers.pair(&mut f, bad).await.err(), Some(Error::Length));
        }
        assert_eq!(f.left, usize::MAX);
        settings_store::save(&mut f, LAYOUT, None, &[1; SIZE])
            .await
            .unwrap();
        let left = f.left;
        assert_eq!(Bonds::load(&mut f).await.err(), Some(Error::Format));
        assert_eq!(f.left, left);
    });
}

#[test]
fn interrupted_phone_removal_never_changes_the_selected_laptop_or_desktop() {
    block_on(async {
        let mut flash = Flash::new();
        let mut peers = Bonds::load(&mut flash).await.unwrap();
        for (id, name) in [b"desktop".as_slice(), b"phone", b"laptop"]
            .into_iter()
            .enumerate()
        {
            peers = peers
                .select(&mut flash, id as u8)
                .await
                .unwrap()
                .pair(&mut flash, name)
                .await
                .unwrap();
        }
        let mut clean = flash.clone();
        peers.forget(&mut clean, 1).await.unwrap();
        let steps = flash.left - clean.left;
        assert!(steps > 0);
        for before in 0..steps {
            let mut cut = flash.clone();
            cut.left = before;
            let peers = Bonds::load(&mut cut).await.unwrap();
            assert!(peers.forget(&mut cut, 1).await.is_err());
            let recovered = Bonds::load(&mut cut).await.unwrap();
            assert_eq!(recovered.selected(), 2);
            assert_eq!(recovered.peer(), Some(b"laptop".as_slice()));
            assert_eq!(recovered.peer_at(0), Some(b"desktop".as_slice()));
            assert!(matches!(recovered.peer_at(1), None | Some(b"phone")));
            assert_eq!(recovered.peer_at(3), None);
            assert_eq!(recovered.peer_at(4), None);
        }
    });
}

#[test]
fn a_new_pairing_and_its_selection_commit_together() {
    block_on(async {
        let mut flash = Flash::new();
        let peers = Bonds::load(&mut flash)
            .await
            .unwrap()
            .pair_new(&mut flash, 1, b"desktop")
            .await
            .unwrap()
            .pair_new(&mut flash, 2, b"laptop")
            .await
            .unwrap()
            .select(&mut flash, 1)
            .await
            .unwrap();
        let mut saved = flash.clone();
        peers.pair_new(&mut saved, 4, b"phone").await.unwrap();
        let steps = flash.left - saved.left;
        assert!(steps > 0);
        let mut old = 0;
        let mut new = 0;
        for before in 0..=steps {
            let mut cut = flash.clone();
            cut.left = before;
            let peers = Bonds::load(&mut cut).await.unwrap();
            let committed = peers.pair_new(&mut cut, 4, b"phone").await.is_ok();
            assert_eq!(committed, before == steps);
            let recovered = Bonds::load(&mut cut).await.unwrap();
            assert_eq!(recovered.peer_at(1), Some(b"desktop".as_slice()));
            assert_eq!(recovered.peer_at(2), Some(b"laptop".as_slice()));
            match (recovered.selected(), recovered.peer_at(4)) {
                (1, None) if !committed => old += 1,
                (4, Some(b"phone")) => new += 1,
                _ => panic!("inconsistent peer selection"),
            }
        }
        assert!(old > 0 && new > 0);
        let remaining = saved.left;
        for (slot, data, expected) in [
            (4, b"other".as_slice(), Error::Occupied),
            (5, b"other", Error::Slot),
            (3, b"", Error::Length),
        ] {
            let peers = Bonds::load(&mut saved).await.unwrap();
            assert_eq!(
                peers.pair_new(&mut saved, slot, data).await.err(),
                Some(expected)
            );
        }
        assert_eq!(saved.left, remaining);
    });
}

#[test]
fn every_interrupted_peer_save_recovers_a_complete_record() {
    block_on(async {
        let mut f = Flash::new();
        let peers = Bonds::load(&mut f)
            .await
            .unwrap()
            .pair(&mut f, b"first")
            .await
            .unwrap();
        let peers = peers
            .select(&mut f, 4)
            .await
            .unwrap()
            .pair(&mut f, b"old")
            .await
            .unwrap();
        let mut clean = f.clone();
        peers.pair(&mut clean, b"new").await.unwrap();
        let steps = f.left - clean.left;
        assert!(steps > 0);
        for before in 0..steps {
            let mut cut = f.clone();
            cut.left = before;
            let peers = Bonds::load(&mut cut).await.unwrap();
            assert!(peers.pair(&mut cut, b"new").await.is_err());
            let recovered = Bonds::load(&mut cut).await.unwrap();
            assert_eq!(recovered.selected(), 4);
            assert_eq!(recovered.occupied(), [true, false, false, false, true]);
            assert!(matches!(recovered.peer(), Some(b"old" | b"new")));
            cut.left = usize::MAX;
            let first = recovered.select(&mut cut, 0).await.unwrap();
            assert_eq!(first.peer(), Some(b"first".as_slice()));
        }
    });
}

#[test]
fn single_word_switches_survive_torn_writes_and_log_rollover() {
    block_on(async {
        let mut f = Flash::new();
        let mut peers = Bonds::load(&mut f)
            .await
            .unwrap()
            .pair(&mut f, b"one")
            .await
            .unwrap();
        for turn in 1..=1024 {
            let selected = (turn % 5) as u8;
            let before = f.left;
            if matches!(turn, 1 | 2 | 1022 | 1023 | 1024) {
                let mut complete = f.clone();
                let old = peers.selected();
                Bonds::load(&mut complete)
                    .await
                    .unwrap()
                    .select(&mut complete, selected)
                    .await
                    .unwrap();
                for boundary in 0..before - complete.left {
                    let mut cut = f.clone();
                    cut.left = boundary;
                    let interrupted = Bonds::load(&mut cut).await.unwrap();
                    assert!(interrupted.select(&mut cut, selected).await.is_err());
                    let restored = Bonds::load(&mut cut).await.unwrap();
                    assert!([old, selected].contains(&restored.selected()));
                    assert_eq!(restored.occupied(), [true, false, false, false, false]);
                    cut.left = usize::MAX;
                    restored.select(&mut cut, selected).await.unwrap();
                    assert_eq!(Bonds::load(&mut cut).await.unwrap().selected(), selected);
                }
            }
            peers = peers.select(&mut f, selected).await.unwrap();
            if (2..=1022).contains(&turn) {
                assert_eq!(before - f.left, 1);
            }
            assert_eq!(Bonds::load(&mut f).await.unwrap().selected(), selected);
        }
        let selected = peers.selected();
        peers.pair(&mut f, b"another").await.unwrap();
        let peers = Bonds::load(&mut f).await.unwrap();
        assert_eq!(peers.selected(), selected);
        assert_eq!(peers.peer(), Some(b"another".as_slice()));
    });
}

#[test]
fn replacing_or_removing_a_peer_retires_its_old_copy_after_commit() {
    block_on(async {
        let mut flash = Flash::new();
        let first = [0x45; MAX_PEER];
        let next = [0x72; MAX_PEER];
        let peers = Bonds::load(&mut flash)
            .await
            .unwrap()
            .pair(&mut flash, &first)
            .await
            .unwrap();
        let peers = peers.pair(&mut flash, &next).await.unwrap();
        assert!(!flash.bytes.windows(MAX_PEER).any(|window| window == first));
        let peers = peers.forget(&mut flash, 0).await.unwrap();
        assert!(peers.peer().is_none());
        assert!(!flash.bytes.windows(MAX_PEER).any(|window| window == next));
        let again = Bonds::load(&mut flash).await.unwrap();
        assert_eq!(again.occupied(), [false; 5]);
    });
}
