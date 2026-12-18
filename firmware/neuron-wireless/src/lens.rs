use core::cell::Cell;
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, channel::Channel};

pub(super) struct Lens {
    queue: Channel<NoopRawMutex, [u8; 3], 16>,
    layer: Cell<Option<u8>>,
    holds: Cell<u8>,
}

impl Lens {
    pub fn new() -> Self {
        Self {
            queue: Channel::new(),
            layer: Cell::new(None),
            holds: Cell::new(0),
        }
    }

    pub fn enqueue(&self, event: [u8; 3]) {
        if self.queue.try_send(event).is_ok() {
            return;
        }
        // A later tap must not replace the release of an earlier hold.
        let group = |[_, kind, value]: [u8; 3]| if (kind, value) == (1, 0) { 5 } else { kind };
        let mut latest = [[0; 3]; 5];
        for old in core::iter::from_fn(|| self.queue.try_receive().ok()).chain([event]) {
            let pos = latest
                .iter()
                .position(|&e| group(e) == group(old))
                .unwrap_or(0);
            latest[pos..].rotate_left(1);
            latest[4] = old;
        }
        for old in latest {
            if old[0] != 0 {
                let _ = self.queue.try_send(old);
            }
        }
    }

    pub async fn receive(&self) -> [u8; 3] {
        self.queue.receive().await
    }

    pub fn delivered(&self, [_, kind, value]: [u8; 3]) {
        match (kind, value) {
            (2, layer) => self.layer.set(Some(layer)),
            (1 | 4, 2) => self.holds.set(self.holds.get() | (1 << kind)),
            (1 | 4, 0) => self.holds.set(self.holds.get() & !(1 << kind)),
            _ => {}
        }
    }

    pub fn resync(&self, layer: u8) {
        self.queue.clear();
        for kind in [1, 4] {
            if self.holds.get() & (1 << kind) != 0 {
                self.enqueue([0xaa, kind, 0]);
            }
        }
        if self.layer.get() != Some(layer) {
            self.enqueue([0xaa, 2, layer]);
        }
    }
}
