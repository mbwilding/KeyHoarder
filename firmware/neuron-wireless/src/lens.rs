use core::{
    cell::{Cell, RefCell},
    future::poll_fn,
    task::Poll,
};
use embassy_sync::waitqueue::WakerRegistration;
use heapless::Deque;

const REPORTS_BEFORE_LENS: u8 = 4;

pub(super) struct Lens {
    waited: Cell<u8>,
    queue: RefCell<Deque<[u8; 3], 16>>,
    reader: RefCell<WakerRegistration>,
    layer: Cell<Option<u8>>,
    holds: Cell<u8>,
}

impl Lens {
    pub fn new() -> Self {
        Self {
            waited: Cell::new(0),
            queue: RefCell::new(Deque::new()),
            reader: RefCell::new(WakerRegistration::new()),
            layer: Cell::new(None),
            holds: Cell::new(0),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.queue.borrow().is_empty()
    }

    pub fn enqueue(&self, event: [u8; 3]) {
        let mut queue = self.queue.borrow_mut();
        if queue.push_back(event).is_err() {
            // A later tap must not replace the release of an earlier hold.
            let group = |[_, kind, value]: [u8; 3]| {
                if (kind, value) == (1, 0) {
                    1u8
                } else {
                    1 << kind
                }
            };
            let mut seen = group(event);
            // Move the newest event per group ahead of the unread entries.
            for _ in 0..queue.len() {
                let old = queue.pop_back().unwrap();
                let bit = group(old);
                if seen & bit == 0 {
                    seen |= bit;
                    queue.push_front(old).unwrap();
                }
            }
            queue.push_back(event).unwrap();
        }
        if queue.len() == 1 {
            drop(queue);
            self.reader.take().wake();
        }
    }

    pub fn ordinary_delivered(&self) {
        if !self.is_empty() {
            self.waited.set(self.waited.get().saturating_add(1));
        }
    }

    pub fn interleave(&self, reports: &super::Reports) -> Option<[u8; 3]> {
        if self.waited.get() < REPORTS_BEFORE_LENS {
            return None;
        }
        let mut queue = self.queue.borrow_mut();
        let paired = matches!(queue.front()?, [_, 1 | 4, 2] | [_, 2 | 3, 1..=u8::MAX]);
        if reports.can_yield_to_lens(paired) {
            queue.pop_front()
        } else {
            None
        }
    }

    pub async fn receive(&self) -> [u8; 3] {
        poll_fn(|cx| {
            if let Some(event) = self.queue.borrow_mut().pop_front() {
                Poll::Ready(event)
            } else {
                self.reader.borrow_mut().register(cx.waker());
                Poll::Pending
            }
        })
        .await
    }

    pub fn delivered(&self, [_, kind, value]: [u8; 3]) {
        self.waited.set(0);
        match (kind, value) {
            (2, layer) => self.layer.set(Some(layer)),
            (1 | 4, 2) => self.holds.set(self.holds.get() | (1 << kind)),
            (1 | 4, 0) => self.holds.set(self.holds.get() & !(1 << kind)),
            _ => {}
        }
    }

    pub fn resync(&self, layer: u8) {
        self.waited.set(0);
        self.queue.borrow_mut().clear();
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

#[cfg(test)]
mod tests {
    extern crate std;

    use self::std::{sync::Arc, task::Wake};
    use super::Lens;
    use core::task::Poll;
    use embassy_futures::poll_once;

    #[test]
    fn cancelled_receive_does_not_consume_the_next_wake_or_event() {
        use core::{
            pin::pin,
            sync::atomic::{AtomicUsize, Ordering::Relaxed},
            task::{Context, Waker},
        };
        #[derive(Default)]
        struct Counter(AtomicUsize);
        impl Wake for Counter {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Relaxed);
            }
        }

        let lens = Lens::new();
        let counter = Arc::new(Counter::default());
        let waker = Waker::from(counter.clone());
        let mut cx = Context::from_waker(&waker);
        for layer in [2, 3] {
            {
                let mut pending = pin!(lens.receive());
                assert!(pending.as_mut().poll(&mut cx).is_pending());
                lens.enqueue([0xaa, 2, layer]);
                assert_eq!(counter.0.load(Relaxed), usize::from(layer - 1));
            }
            deliver(&lens, 2, layer);
        }
    }

    fn deliver(lens: &Lens, kind: u8, value: u8) {
        let event = [0xaa, kind, value];
        assert_eq!(poll_once(lens.receive()), Poll::Ready(event));
        lens.delivered(event);
    }

    #[test]
    fn repeated_overflow_keeps_both_hold_releases_before_a_later_tap() {
        let lens = Lens::new();
        for kind in [1, 4] {
            lens.enqueue([0xaa, kind, 2]);
            deliver(&lens, kind, 2);
        }
        let edges = [[1, 0], [4, 0], [1, 1], [3, 0]];
        for [kind, value] in edges {
            lens.enqueue([0xaa, kind, value]);
        }
        for i in 0..49 {
            lens.enqueue([0xaa, 2, i % 10]);
        }
        for [kind, value] in edges {
            deliver(&lens, kind, value);
        }
        deliver(&lens, 2, 8);
        assert!(poll_once(lens.receive()).is_pending());
        lens.resync(8);
        assert!(poll_once(lens.receive()).is_pending());
    }

    #[test]
    fn overflow_orders_all_five_groups_by_last_occurrence_across_wraps() {
        let mut latest = [[1, 3], [1, 0], [4, 0], [3, 0], [2, 9]];
        for _ in 0..latest.len() {
            for offset in 0..16 {
                let lens = Lens::new();
                for _ in 0..4 {
                    lens.enqueue([0xaa, 2, 0]);
                }
                for _ in 0..offset {
                    deliver(&lens, 2, 0);
                    lens.enqueue([0xaa, 2, 0]);
                }
                for _ in 0..2 {
                    for [kind, value] in [[2, 1], [3, 1], [1, 2], [4, 2]] {
                        lens.enqueue([0xaa, kind, value]);
                    }
                }
                for [kind, value] in latest {
                    lens.enqueue([0xaa, kind, value]);
                }
                for [kind, value] in latest {
                    deliver(&lens, kind, value);
                }
                assert!(poll_once(lens.receive()).is_pending());
            }
            latest.rotate_left(1);
        }
    }
}
