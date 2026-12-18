use super::{Events, Output};
use defy_core::hid::{KEYBOARD_REPORT_BYTES, KEYBOARD_REPORT_ID};
use heapless::Deque;

const BITS: usize = (KEYBOARD_REPORT_BYTES - 1) * 8;

type Snapshot = [u8; KEYBOARD_REPORT_BYTES];
const UP: Snapshot = {
    let mut keys = [0; KEYBOARD_REPORT_BYTES];
    keys[0] = KEYBOARD_REPORT_ID;
    keys
};

pub(super) struct Tracker {
    accepted: Snapshot,
    tail: Snapshot,
    sent: u16,
    queued: u16,
    releases: Deque<(u16, u8), 512>,
    epoch: u32,
    incomplete: Option<u16>,
    deferred: Option<Snapshot>,
}

impl Default for Tracker {
    fn default() -> Self {
        Self {
            accepted: UP,
            tail: UP,
            sent: 0,
            queued: 0,
            releases: Deque::new(),
            epoch: 0,
            incomplete: None,
            deferred: None,
        }
    }
}

impl Tracker {
    pub(super) fn reset(&mut self) {
        self.accepted = UP;
        self.discard();
    }

    pub(super) fn discard(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.tail = self.accepted;
        self.queued = self.sent;
        self.releases.clear();
        self.deferred = None;
        self.incomplete = None;
    }

    pub(super) fn observe(&mut self, mut keys: Snapshot) -> Option<Snapshot> {
        if let Some(latest) = &mut self.deferred {
            *latest = keys;
            keys = intersection(self.tail, keys);
            if keys == self.tail {
                return None;
            }
        }
        self.queued = self.queued.wrapping_add(1);
        for (byte, (&prior, &next)) in self.tail.iter().zip(&keys).enumerate().skip(1) {
            let mut bits = prior & !next;
            while bits != 0 {
                let bit = byte as u8 * 8 + bits.trailing_zeros() as u8;
                if self.releases.push_back((self.queued, bit)).is_err() {
                    self.incomplete = Some(self.queued);
                    break;
                }
                bits &= bits - 1;
            }
        }
        self.tail = keys;
        Some(keys)
    }

    fn accepted(&mut self, bytes: &[u8]) -> Option<Snapshot> {
        self.epoch = self.epoch.wrapping_add(1);
        if bytes.len() == KEYBOARD_REPORT_BYTES && bytes[0] == KEYBOARD_REPORT_ID {
            self.accepted.copy_from_slice(bytes);
            self.sent = self.sent.wrapping_add(1);
            if self.incomplete == Some(self.sent) {
                self.incomplete = None;
            }
            while self
                .releases
                .front()
                .is_some_and(|&(seq, _)| seq == self.sent)
            {
                self.releases.pop_front();
            }
        }
        self.deferred.take().filter(|latest| *latest != self.tail)
    }

    fn replay(&mut self, live: Snapshot, mut emit: impl FnMut(Snapshot)) {
        self.tail = self.accepted;
        self.queued = self.sent;
        self.deferred = None;
        let mut keys = self.accepted;
        let mut previous = keys;
        // Reuse the space freed by each original release for its replacement.
        let count = self.releases.len();
        for i in 0..count {
            let (seq, bit) = self.releases.pop_front().unwrap();
            keys[usize::from(bit / 8)] &= !(1 << (bit % 8));
            if keys != previous && (i + 1 == count || self.releases.front().unwrap().0 != seq) {
                self.observe(keys);
                emit(keys);
                previous = keys;
            }
        }
        self.finish(keys, live, emit);
    }

    fn finish(&mut self, keys: Snapshot, live: Snapshot, mut emit: impl FnMut(Snapshot)) {
        let remaining = intersection(keys, live);
        if remaining != keys || self.accepted == UP {
            self.observe(remaining);
            emit(remaining);
        }
        self.deferred = Some(live);
    }
}

fn intersection(left: Snapshot, right: Snapshot) -> Snapshot {
    core::array::from_fn(|i| left[i] & right[i])
}

impl Events {
    pub(super) fn accepted(&self, bytes: &[u8]) {
        let latest = self.tracked.borrow_mut().accepted(bytes);
        if let Some(keys) = latest {
            self.output(Output::Keyboard(keys));
        }
    }

    pub fn release_log(&self) -> (usize, bool) {
        let tracker = self.tracked.borrow();
        (tracker.releases.len(), tracker.incomplete.is_some())
    }

    pub async fn replay_batched_expiry(
        &self,
        budget: usize,
        separate_commit: bool,
        reports_per_poll: usize,
    ) -> bool {
        assert!(budget > 0);
        let (mut remaining, epoch, mut keys, mut queued) = {
            let tracker = self.tracked.borrow();
            (
                tracker.accepted,
                tracker.epoch,
                tracker.accepted,
                tracker.sent,
            )
        };
        // Only the first release of each accepted bit can change the host state.
        let mut keep = heapless::Vec::<(u16, u8), BITS>::new();
        let mut cursor = 0usize;
        let mut commit = !separate_commit;
        loop {
            {
                let mut tracker = self.tracked.borrow_mut();
                if !self.online()
                    || self.invalidate_hid.signaled()
                    || tracker.incomplete.is_some()
                    || tracker.epoch != epoch
                {
                    return false;
                }
                let end = tracker.releases.len().min(cursor.saturating_add(budget));
                for i in cursor..end {
                    let (seq, bit) = *tracker.releases.get(i).unwrap();
                    let byte = &mut remaining[usize::from(bit / 8)];
                    let mask = 1 << (bit % 8);
                    if *byte & mask != 0 {
                        *byte &= !mask;
                        keep.push((seq, bit)).unwrap();
                    }
                }
                cursor = end;
                if cursor == tracker.releases.len() {
                    if commit {
                        if reports_per_poll != 0 {
                            break;
                        }
                        tracker.releases.clear();
                        tracker.releases.extend(keep.iter().copied());
                        break;
                    }
                    commit = true;
                }
            }
            embassy_futures::yield_now().await;
        }
        if reports_per_poll == 0 {
            self.replay_tracked_expiry();
            return true;
        }

        // Stage whole groups privately so a cancelled future leaves the old FIFO intact.
        let mut bytes = heapless::Vec::<u8, { BITS * 3 }>::new();
        let mut count: usize = 0;
        let mut i = 0;
        while i < keep.len() {
            let seq = keep[i].0;
            queued = queued.wrapping_add(1);
            let tag = bytes.len();
            bytes.push(super::reports::RELEASE_TAG).unwrap();
            let mut last = None;
            while i < keep.len() && keep[i].0 == seq {
                let bit = keep[i].1;
                let index = bit / 8;
                let byte = &mut keys[usize::from(index)];
                *byte &= !(1 << (bit % 8));
                // Each original group visits the bitmap in ascending byte order.
                if last != Some(index) {
                    if last.is_some() {
                        bytes[tag] += 1;
                    }
                    bytes.extend_from_slice(&[index, *byte]).unwrap();
                    last = Some(index);
                } else {
                    *bytes.last_mut().unwrap() = *byte;
                }
                keep[i].0 = queued;
                i += 1;
            }
            count += 1;
            if count.is_multiple_of(reports_per_poll) || i == keep.len() {
                embassy_futures::yield_now().await;
                let tracker = self.tracked.borrow();
                if !self.online()
                    || self.invalidate_hid.signaled()
                    || tracker.incomplete.is_some()
                    || tracker.epoch != epoch
                    || tracker.releases.len() != cursor
                {
                    return false;
                }
            }
        }
        self.finish_expiry(|tracker, live| {
            tracker.releases.clear();
            tracker.releases.extend(keep.iter().copied());
            tracker.tail = keys;
            tracker.queued = queued;
            tracker.deferred = None;
            self.reports
                .append_releases(tracker.accepted, &bytes, count);
            tracker.finish(keys, live, |data| self.reports.try_keyboard(data).unwrap());
        });
        true
    }

    pub fn replay_tracked_expiry(&self) {
        if !self.online() || self.invalidate_hid.signaled() {
            return;
        }
        if self.tracked.borrow().incomplete.is_some() {
            return;
        }
        self.finish_expiry(|tracker, live| {
            tracker.replay(live, |keys| self.reports.try_keyboard(keys).unwrap())
        });
    }

    fn finish_expiry(&self, replay: impl FnOnce(&mut Tracker, Snapshot)) {
        self.cancel_hid();
        {
            let mut tracker = self.tracked.borrow_mut();
            tracker.epoch = tracker.epoch.wrapping_add(1);
        }
        let mut keyboard = self.keyboard.borrow_mut();
        let mut live = UP;
        let mut consumer = [0; 9];
        let mut capture = |out| match out {
            Output::Keyboard(keys) => live = keys,
            Output::Consumer(data) => consumer = data,
            _ => self.output(out),
        };
        keyboard.reconnect(&mut capture);
        keyboard.scan_rows(self.scanned.each_ref().map(|row| row.get()), || {}, capture);
        self.rescan.set(false);
        replay(&mut self.tracked.borrow_mut(), live);
        self.output(Output::Consumer(consumer));
        self.mouse(0, 0, 0, 0, 0);
        self.system(super::SystemControl::Released);
        self.lens.resync(keyboard.top_layer());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use heapless::Vec;

    fn chord(modifiers: u8, low: u8, high: u8) -> Snapshot {
        let mut data = UP;
        data[1] = modifiers;
        data[2] = low;
        data[29] = high;
        data
    }

    fn recover(state: &mut Tracker, live: Snapshot) -> Vec<Snapshot, 8> {
        let mut reports = Vec::new();
        state.replay(live, |keys| reports.push(keys).unwrap());
        reports
    }

    #[test]
    fn queued_release_survives_earlier_ack_and_sequence_wrap() {
        let mut state = Tracker {
            sent: u16::MAX - 1,
            queued: u16::MAX - 1,
            ..Tracker::default()
        };
        let both = chord(1, 16, 32);
        let high = chord(0, 0, 32);
        for data in [both, high, both, UP] {
            state.observe(data);
        }
        state.accepted(&both);
        assert_eq!(recover(&mut state, UP).as_slice(), [high, UP]);
        assert_eq!(recover(&mut state, UP).as_slice(), [high, UP]);
        assert_eq!(state.accepted(&high), None);
        assert_eq!(recover(&mut state, UP).as_slice(), [UP]);
        state.accepted(&UP);
        assert!(state.releases.is_empty());
    }

    #[test]
    fn new_presses_wait_for_progress_and_a_continuous_hold_survives() {
        let mut state = Tracker::default();
        let high = chord(0, 0, 32);
        let both = chord(0, 16, 32);
        state.observe(high);
        state.accepted(&high);
        state.observe(both);
        assert!(recover(&mut state, both).is_empty());
        assert_eq!(state.observe(high), None);
        assert_eq!(state.accepted(&[4, 0]), None);
        state.observe(UP);
        state.observe(high);
        assert_eq!(recover(&mut state, high).as_slice(), [UP]);
        assert_eq!(state.accepted(&UP), Some(high));
    }

    #[test]
    fn batched_expiry_keeps_grouped_releases_and_includes_late_arrivals() {
        use core::{pin::pin, task::Poll};
        use embassy_futures::poll_once;

        let events = Events::new();
        events.set_configured(true);
        events.invalidate_hid.reset();
        let first = chord(1, 16, 32);
        let last = chord(0, 0, 32);
        {
            let mut tracker = events.tracked.borrow_mut();
            tracker.reset();
            tracker.observe(first);
            tracker.accepted(&first);
            tracker.observe(last);
        }
        let mut recovery = pin!(events.replay_batched_expiry(1, true, 0));
        assert!(poll_once(recovery.as_mut()).is_pending());
        assert!(poll_once(recovery.as_mut()).is_pending());
        events.output(Output::Keyboard(UP));
        assert_eq!(poll_once(recovery.as_mut()), Poll::Ready(true));
        for expected in [last, UP] {
            let Poll::Ready(report) = poll_once(events.reports.receive()) else {
                panic!()
            };
            assert_eq!(report.bytes(), expected);
        }
    }

    #[test]
    fn abandoned_batch_cannot_replace_a_new_session_or_a_successful_write() {
        use core::{pin::pin, task::Poll};
        use embassy_futures::poll_once;

        for reset in [false, true] {
            let events = Events::new();
            events.set_configured(true);
            events.invalidate_hid.reset();
            let mut recovery = pin!(events.replay_batched_expiry(8, true, 0));
            assert!(poll_once(recovery.as_mut()).is_pending());
            if reset {
                events.set_configured(false);
                events.set_configured(true);
                events.invalidate_hid.reset();
            } else {
                events.accepted(&UP);
            }
            events.output(Output::Keyboard(chord(1, 16, 0)));
            events.output(Output::Keyboard(UP));
            assert_eq!(poll_once(recovery.as_mut()), Poll::Ready(false));
            assert!(!events.invalidate_hid.signaled());
            assert_eq!(events.release_log(), (2, false));
        }
    }

    fn staged_events() -> Events {
        let events = Events::new();
        events.set_configured(true);
        events.invalidate_hid.reset();
        events.reports.clear();
        let first = chord(1, 16, 32);
        {
            let mut tracker = events.tracked.borrow_mut();
            tracker.reset();
            tracker.sent = u16::MAX - 1;
            tracker.queued = tracker.sent;
            tracker.observe(first);
            tracker.accepted(&first);
        }
        events.output(Output::Keyboard(chord(0, 0, 32)));
        events.output(Output::Keyboard(UP));
        events
    }

    fn next_keyboard(events: &Events) -> Snapshot {
        while let core::task::Poll::Ready(report) =
            embassy_futures::poll_once(events.reports.receive())
        {
            if report.bytes()[0] == KEYBOARD_REPORT_ID {
                return report.bytes().try_into().unwrap();
            }
        }
        panic!("missing keyboard report")
    }

    #[test]
    fn staged_groups_wrap_and_fresh_presses_wait_for_usb_progress() {
        use core::{pin::pin, task::Poll};
        use embassy_futures::poll_once;
        let events = staged_events();
        let mut recovery = pin!(events.replay_batched_expiry(256, true, 1));
        for _ in 0..2 {
            assert!(poll_once(recovery.as_mut()).is_pending());
        }
        events.scan_rows([1, 0, 0, 0, 0], &mut || {});
        assert!(poll_once(recovery.as_mut()).is_pending());
        assert_eq!(poll_once(recovery.as_mut()), Poll::Ready(true));
        assert!(events.invalidate_hid.signaled());
        assert_eq!(events.release_log(), (3, false));
        for (expected, remaining) in [(chord(0, 0, 32), 1), (UP, 0)] {
            assert_eq!(next_keyboard(&events), expected);
            events.accepted(&expected);
            assert_eq!(events.release_log(), (remaining, false));
        }
        let mut escape = UP;
        escape[7] = 2;
        assert_eq!(next_keyboard(&events), escape);
    }

    #[test]
    fn staged_batches_abandon_on_reset_progress_or_new_releases() {
        use core::{pin::pin, task::Poll};
        use embassy_futures::poll_once;
        #[derive(Clone, Copy, PartialEq)]
        enum Interrupt {
            Reset,
            Accepted,
            Release,
            Cancel,
        }
        use Interrupt::*;
        for polls in 1..=3 {
            for (scenario, entries) in [(Reset, 0), (Accepted, 1), (Release, 4), (Cancel, 3)] {
                let events = staged_events();
                let pending = next_keyboard(&events);
                {
                    let mut recovery = pin!(events.replay_batched_expiry(256, true, 1));
                    for _ in 0..polls {
                        assert!(poll_once(recovery.as_mut()).is_pending());
                    }
                    match scenario {
                        Reset => {
                            events.set_configured(false);
                            events.set_configured(true);
                            events.invalidate_hid.reset();
                        }
                        Accepted => events.accepted(&pending),
                        Release => {
                            events.output(Output::Keyboard(chord(1, 0, 0)));
                            events.output(Output::Keyboard(UP));
                        }
                        Cancel => {}
                    }
                    if matches!(scenario, Reset | Accepted) || (scenario == Release && polls > 1) {
                        assert_eq!(poll_once(recovery.as_mut()), Poll::Ready(false));
                    }
                }
                assert!(!events.invalidate_hid.signaled());
                assert_eq!(events.release_log(), (entries, false));
                if scenario != Reset {
                    assert_eq!(next_keyboard(&events), UP);
                }
                if scenario == Release {
                    assert_eq!(next_keyboard(&events), chord(1, 0, 0));
                    assert_eq!(next_keyboard(&events), UP);
                }
            }
        }
    }

    #[test]
    fn saturation_during_reconstruction_preserves_pending_and_queued_reports() {
        use core::{pin::pin, task::Poll};
        use embassy_futures::poll_once;
        let events = staged_events();
        let pending = next_keyboard(&events);
        let mut recovery = pin!(events.replay_batched_expiry(256, true, 1));
        for _ in 0..2 {
            assert!(poll_once(recovery.as_mut()).is_pending());
        }
        let mut full = UP;
        full[1..].fill(u8::MAX);
        for _ in 0..3 {
            events.output(Output::Keyboard(full));
            events.output(Output::Keyboard(UP));
        }
        assert_eq!(events.release_log(), (512, true));
        assert_eq!(poll_once(recovery), Poll::Ready(false));
        assert!(!events.invalidate_hid.signaled());
        events.accepted(&pending);
        for expected in [UP, full, UP, full, UP, full, UP] {
            assert_eq!(next_keyboard(&events), expected);
            events.accepted(&expected);
        }
        assert_eq!(events.release_log(), (0, false));
    }

    #[test]
    fn one_group_can_release_all_bits_without_splitting_the_report() {
        use core::{pin::pin, task::Poll};
        use embassy_futures::poll_once;
        let events = staged_events();
        let mut full = [u8::MAX; KEYBOARD_REPORT_BYTES];
        full[0] = KEYBOARD_REPORT_ID;
        {
            let mut tracker = events.tracked.borrow_mut();
            tracker.reset();
            tracker.observe(full);
            tracker.accepted(&full);
            tracker.observe(UP);
        }
        let mut recovery = pin!(events.replay_batched_expiry(128, true, 1));
        for _ in 0..3 {
            assert!(poll_once(recovery.as_mut()).is_pending());
        }
        assert_eq!(poll_once(recovery), Poll::Ready(true));
        assert_eq!(events.release_log(), (BITS, false));
        assert_eq!(next_keyboard(&events), UP);
        events.accepted(&UP);
        assert_eq!(events.release_log(), (0, false));
        while let Poll::Ready(report) = poll_once(events.reports.receive()) {
            assert_ne!(report.bytes()[0], KEYBOARD_REPORT_ID);
        }
    }

    #[test]
    fn repeated_expiry_restarts_from_usb_acceptance_even_after_dequeue() {
        use core::{pin::pin, task::Poll};
        use embassy_futures::poll_once;
        for accepted in [false, true] {
            let events = staged_events();
            let expire = || {
                let mut recovery = pin!(events.replay_batched_expiry(256, true, 8));
                assert!(poll_once(recovery.as_mut()).is_pending());
                assert!(poll_once(recovery.as_mut()).is_pending());
                assert_eq!(poll_once(recovery), Poll::Ready(true));
                events.invalidate_hid.reset();
            };
            expire();
            let pending = next_keyboard(&events);
            assert_eq!(pending, chord(0, 0, 32));
            if accepted {
                events.accepted(&pending);
            }
            expire();
            if !accepted {
                assert_eq!(next_keyboard(&events), pending);
                events.accepted(&pending);
            }
            assert_eq!(next_keyboard(&events), UP);
            events.accepted(&UP);
            assert_eq!(events.release_log(), (0, false));
        }
    }

    #[test]
    fn staged_expiry_can_restore_every_keyboard_bit_individually() {
        use core::pin::pin;
        use embassy_futures::poll_once;
        let events = staged_events();
        let mut keys = [u8::MAX; KEYBOARD_REPORT_BYTES];
        keys[0] = KEYBOARD_REPORT_ID;
        {
            let mut tracker = events.tracked.borrow_mut();
            tracker.reset();
            tracker.observe(keys);
            tracker.accepted(&keys);
            for bit in (8..KEYBOARD_REPORT_BYTES * 8).rev() {
                keys[bit / 8] &= !(1 << (bit % 8));
                tracker.observe(keys);
            }
        }
        let mut recovery = pin!(events.replay_batched_expiry(256, true, 8));
        for _ in 0..1 + BITS.div_ceil(8) {
            assert!(poll_once(recovery.as_mut()).is_pending());
        }
        assert_eq!(poll_once(recovery), core::task::Poll::Ready(true));
        keys[1..].fill(u8::MAX);
        for bit in (8..KEYBOARD_REPORT_BYTES * 8).rev() {
            keys[bit / 8] &= !(1 << (bit % 8));
            assert_eq!(next_keyboard(&events), keys);
            events.accepted(&keys);
            assert_eq!(events.release_log(), (bit - 8, false));
        }
    }

    #[test]
    fn incomplete_history_prevents_expiry_until_the_missing_release_is_accepted() {
        let events = Events::new();
        events.set_configured(true);
        let mut full = UP;
        full[1..].fill(255);
        {
            let mut state = events.tracked.borrow_mut();
            state.reset();
            for _ in 0..3 {
                state.observe(full);
                state.observe(UP);
            }
            assert_eq!(state.incomplete, Some(6));
        }
        events.invalidate_hid.reset();
        events.replay_tracked_expiry();
        assert!(!events.invalidate_hid.signaled());
        for _ in 0..3 {
            events.accepted(&full);
            events.accepted(&UP);
        }
        assert!(events.tracked.borrow().incomplete.is_none());
        events.replay_tracked_expiry();
        assert!(events.invalidate_hid.signaled());
        events.set_configured(false);
        assert!(events.tracked.borrow().deferred.is_none());
    }
}
