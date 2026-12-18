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

const FRESH_REPORTS: usize = 4;
const EARLY_RELEASE_BITS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HidResume {
    Immediate,
    AfterService,
    ReleaseOnly,
    EarlyRelease,
}

struct Progress {
    policy: HidResume,
    committed: Option<u32>,
    pending: u16,
    allowance: u16,
}

struct Fresh {
    progress: Option<Progress>,
    epoch: u32,
    cutoff: usize,
    initial: Snapshot,
    reports: heapless::Vec<Snapshot, FRESH_REPORTS>,
    overflow: bool,
}

struct Capture<'a>(&'a Events);

struct Suppressed {
    keys: Snapshot,
    last_old: u16,
}

impl Drop for Capture<'_> {
    fn drop(&mut self) {
        let mut tracker = self.0.tracked.borrow_mut();
        tracker.fresh = None;
        self.0.resume_hid.signal(());
        tracker.epoch = tracker.epoch.wrapping_add(1);
    }
}

pub(super) struct Tracker {
    suppressed: Option<Suppressed>,
    fresh: Option<Fresh>,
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
            suppressed: None,
            fresh: None,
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
        self.suppressed = None;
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
        if let Some(fresh) = &mut self.fresh
            && fresh.epoch == self.epoch
            && keys != self.tail
        {
            fresh.overflow |= fresh.reports.push(keys).is_err();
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
        let prior = self.epoch;
        self.epoch = self.epoch.wrapping_add(1);
        if bytes.len() == KEYBOARD_REPORT_BYTES && bytes[0] == KEYBOARD_REPORT_ID {
            self.accepted.copy_from_slice(bytes);
            self.sent = self.sent.wrapping_add(1);
            if self.incomplete == Some(self.sent) {
                self.incomplete = None;
            }
            let before = self.releases.len();
            while self
                .releases
                .front()
                .is_some_and(|&(seq, _)| seq == self.sent)
            {
                self.releases.pop_front();
            }
            if let Some(fresh) = &mut self.fresh
                && fresh.epoch == prior
                && let Some(progress) = &mut fresh.progress
                && progress.allowance != 0
                && progress.pending != 0
            {
                // Only reports queued before capture can advance the old release boundary.
                progress.pending -= 1;
                progress.allowance -= 1;
                fresh.cutoff -= before - self.releases.len();
                fresh.epoch = self.epoch;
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
        if remaining != keys || (self.accepted == UP && self.queued == self.sent) {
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

    pub(super) async fn wait_for_recovery(&self) {
        while self.recovery_paused() {
            self.resume_hid.wait().await;
        }
    }

    fn recovery_paused(&self) -> bool {
        let tracker = self.tracked.borrow();
        tracker.fresh.as_ref().is_some_and(|fresh| {
            fresh.progress.as_ref().is_some_and(|p| {
                p.committed == Some(tracker.epoch)
                    || (fresh.epoch == tracker.epoch && p.allowance == 0)
            })
        })
    }

    pub(super) fn early_release(&self, report: &[u8]) -> Option<super::Report> {
        if report.len() != KEYBOARD_REPORT_BYTES || report[0] != KEYBOARD_REPORT_ID {
            return None;
        }
        let mut tracker = self.tracked.borrow_mut();
        let seq = tracker.sent.wrapping_add(1);
        let snapshot: Snapshot = report.try_into().unwrap();
        if let Some(mask) = &mut tracker.suppressed {
            // Restore continuous holds at the old queue boundary.
            mask.keys = intersection(mask.keys, snapshot);
            if seq == mask.last_old || mask.keys == UP {
                tracker.suppressed = None;
                return None;
            }
            let mut filtered = snapshot;
            for (byte, hidden) in filtered.iter_mut().zip(mask.keys).skip(1) {
                *byte &= !hidden;
            }
            return Some(super::Report::new(&filtered));
        }
        let fresh = tracker.fresh.as_ref()?;
        let progress = fresh.progress.as_ref()?;
        if progress.policy != HidResume::EarlyRelease
            || progress.allowance != 1
            || tracker.epoch != fresh.epoch
            || tracker.incomplete.is_some()
            || fresh.overflow
            || progress.pending < 2
        {
            return None;
        }
        let mut keys = intersection(tracker.accepted, snapshot);
        if keys == tracker.accepted {
            // Only look one snapshot ahead. A fallback must not reassert a released bit.
            let next = tracker.sent.wrapping_add(2);
            if report == tracker.accepted {
                return None;
            }
            for (i, &(seq, bit)) in tracker.releases.iter().take(fresh.cutoff).enumerate() {
                if seq != next {
                    break;
                }
                if i >= EARLY_RELEASE_BITS {
                    return None;
                }
                keys[usize::from(bit / 8)] &= !(1 << (bit % 8));
            }
        }
        if keys == tracker.accepted || keys == snapshot {
            return None;
        }
        let mut hidden = snapshot;
        for (byte, accepted) in hidden.iter_mut().zip(tracker.accepted).skip(1) {
            *byte &= !accepted;
        }
        tracker.suppressed = Some(Suppressed {
            keys: hidden,
            last_old: tracker.sent.wrapping_add(progress.pending),
        });
        Some(super::Report::new(&keys))
    }

    pub(super) fn defer_press(&self, report: &[u8]) -> bool {
        let mut tracker = self.tracked.borrow_mut();
        let epoch = tracker.epoch;
        let accepted = tracker.accepted;
        if let Some(fresh) = &mut tracker.fresh
            && fresh.epoch == epoch
            && let Some(progress) = &mut fresh.progress
            && matches!(
                progress.policy,
                HidResume::ReleaseOnly | HidResume::EarlyRelease
            )
            && progress.allowance == 1
        {
            let release = report.len() == KEYBOARD_REPORT_BYTES
                && report[0] == KEYBOARD_REPORT_ID
                && report != accepted
                && report
                    .iter()
                    .zip(accepted)
                    .all(|(new, old)| new & !old == 0);
            if !release {
                progress.allowance = 0;
                return true;
            }
        }
        false
    }

    pub fn capture_recovery_input(&self) -> impl Drop + '_ {
        self.capture_with_progress(0)
    }

    pub fn capture_with_progress(&self, writes: u16) -> impl Drop + '_ {
        self.capture_until_resume(writes, HidResume::Immediate)
    }

    pub fn capture_until_resume(&self, writes: u16, policy: HidResume) -> impl Drop + '_ {
        assert!(!matches!(policy, HidResume::ReleaseOnly | HidResume::EarlyRelease) || writes == 2);
        let mut tracker = self.tracked.borrow_mut();
        assert!(tracker.fresh.is_none());
        tracker.epoch = tracker.epoch.wrapping_add(1);
        let pending = tracker.queued.wrapping_sub(tracker.sent);
        tracker.fresh = Some(Fresh {
            progress: (writes > 0 && pending > 0).then_some(Progress {
                policy,
                committed: None,
                pending,
                allowance: writes.min(pending),
            }),
            epoch: tracker.epoch,
            cutoff: tracker.releases.len(),
            initial: tracker.tail,
            reports: heapless::Vec::new(),
            overflow: tracker.deferred.is_some(),
        });
        Capture(self)
    }

    pub async fn replay_batched_expiry(
        &self,
        budget: usize,
        separate_commit: bool,
        reports_per_poll: usize,
    ) -> bool {
        assert!(budget > 0);
        let (mut remaining, epoch, mut keys, mut queued, cutoff) = {
            let tracker = self.tracked.borrow();
            (
                tracker.accepted,
                tracker.epoch,
                tracker.accepted,
                tracker.sent,
                tracker.fresh.as_ref().map(|f| f.cutoff),
            )
        };
        if cutoff.is_some() && reports_per_poll == 0 {
            return false;
        }
        let valid = |tracker: &Tracker| {
            self.online()
                && !self.invalidate_hid.signaled()
                && tracker.incomplete.is_none()
                && tracker.epoch == epoch
                && tracker
                    .fresh
                    .as_ref()
                    .is_none_or(|f| !f.overflow && f.epoch == epoch)
        };
        // Only the first release of each accepted bit can change the host state.
        let mut keep = heapless::Vec::<(u16, u8), BITS>::new();
        let mut cursor = 0usize;
        let mut commit = !separate_commit;
        loop {
            {
                let mut tracker = self.tracked.borrow_mut();
                if !valid(&tracker) {
                    return false;
                }
                let end = tracker.releases.len().min(cursor.saturating_add(budget));
                for i in cursor..end.min(cutoff.unwrap_or(end)) {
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
        let mut bytes = heapless::Vec::<
            u8,
            { BITS * 3 + FRESH_REPORTS * (2 * KEYBOARD_REPORT_BYTES - 1) },
        >::new();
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
                if !valid(&tracker) || tracker.releases.len() != cursor {
                    return false;
                }
            }
        }
        if cutoff.is_some() {
            let length = {
                let tracker = self.tracked.borrow();
                let fresh = tracker.fresh.as_ref().unwrap();
                let mut prior = fresh.initial;
                for snapshot in &fresh.reports {
                    let tag = bytes.len();
                    bytes.push(super::reports::RELEASE_TAG).unwrap();
                    for index in 1..KEYBOARD_REPORT_BYTES {
                        // Only apply edges after the cutoff, never an old unaccepted press.
                        let next =
                            (keys[index] & snapshot[index]) | (snapshot[index] & !prior[index]);
                        if next == keys[index] {
                            continue;
                        }
                        if bytes.len() > tag + 1 {
                            bytes[tag] += 1;
                        }
                        bytes.extend_from_slice(&[index as u8, next]).unwrap();
                        let mut released = keys[index] & !next;
                        while released != 0 {
                            let bit = (index * 8) as u8 + released.trailing_zeros() as u8;
                            if keep.push((queued.wrapping_add(1), bit)).is_err() {
                                return false;
                            }
                            released &= released - 1;
                        }
                        keys[index] = next;
                    }
                    prior = *snapshot;
                    if bytes.len() == tag + 1 {
                        bytes.pop();
                    } else {
                        queued = queued.wrapping_add(1);
                        count += 1;
                    }
                }
                fresh.reports.len()
            };
            if length > 0 {
                embassy_futures::yield_now().await;
                let tracker = self.tracked.borrow();
                if !valid(&tracker)
                    || tracker
                        .fresh
                        .as_ref()
                        .is_none_or(|f| f.reports.len() != length)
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
            if let Some(progress) = tracker.fresh.as_mut().and_then(|f| f.progress.as_mut())
                && progress.policy != HidResume::Immediate
            {
                progress.committed = Some(tracker.epoch);
            }
        });
        true
    }

    pub fn replay_tracked_expiry(&self) {
        if !self.online() || self.invalidate_hid.signaled() {
            return;
        }
        if self.tracked.borrow().incomplete.is_some() || self.tracked.borrow().fresh.is_some() {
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
            tracker.suppressed = None;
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

    fn recover_fresh(events: &Events) -> bool {
        use core::{pin::pin, task::Poll};
        let mut recovery = pin!(events.replay_batched_expiry(171, true, 8));
        for _ in 0..40 {
            if let Poll::Ready(committed) = embassy_futures::poll_once(recovery.as_mut()) {
                return committed;
            }
        }
        panic!("recovery did not terminate")
    }

    fn backlog(reports: &[Snapshot]) -> Events {
        let events = Events::new();
        events.set_configured(true);
        events.invalidate_hid.reset();
        events.reports.clear();
        {
            let mut tracker = events.tracked.borrow_mut();
            tracker.reset();
            tracker.sent = u16::MAX - 2;
            tracker.queued = tracker.sent;
        }
        for keys in reports {
            events.output(Output::Keyboard(*keys));
        }
        events
    }

    #[test]
    fn early_release_keeps_continuous_modifiers_and_a_fresh_repress_across_wrap() {
        let held = chord(1, 0, 0);
        let first = chord(3, 16, 0);
        let both = chord(3, 16, 32);
        let second = chord(1, 0, 32);
        for mixed in [false, true] {
            let candidate = if mixed { second } else { both };
            let events = backlog(&[first, candidate, second, held, UP]);
            let capture = events.capture_until_resume(2, HidResume::EarlyRelease);
            for keys in [first, UP] {
                events.output(Output::Keyboard(keys));
            }
            events.accepted(&next_keyboard(&events));
            let pending = next_keyboard(&events);
            let replacement = events.early_release(&pending).unwrap();
            assert_eq!(replacement.bytes(), held);
            assert!(!events.defer_press(replacement.bytes()));
            events.accepted(replacement.bytes());
            assert!(events.recovery_paused());
            assert!(recover_fresh(&events));
            drop(capture);
            for keys in [UP, first, UP] {
                assert_eq!(next_keyboard(&events), keys);
                events.accepted(&keys);
            }
            assert_eq!(events.release_log(), (0, false));
        }
    }

    #[test]
    fn early_release_never_crosses_a_group_or_the_capture_boundary() {
        let first = chord(1, 16, 0);
        let both = chord(1, 16, 32);
        let more = chord(1, 24, 32);
        for old in [
            &[first, both][..],
            &[first, chord(1, 0, 32)],
            &[first, both, more, UP],
            &[first, both, first, UP],
        ] {
            let events = backlog(old);
            let _capture = events.capture_until_resume(2, HidResume::EarlyRelease);
            events.output(Output::Keyboard(UP));
            events.accepted(&next_keyboard(&events));
            let candidate = next_keyboard(&events);
            assert!(events.early_release(&candidate).is_none());
            assert!(events.defer_press(&candidate));
        }
        let events = backlog(&[first, both, chord(1, 0, 32), UP]);
        let _capture = events.capture_until_resume(2, HidResume::EarlyRelease);
        events.accepted(&next_keyboard(&events));
        let replacement = events.early_release(&next_keyboard(&events)).unwrap();
        assert_eq!(replacement.bytes(), chord(1, 0, 0));
    }

    #[test]
    fn lookahead_takes_whole_groups_or_defers() {
        for bits in [EARLY_RELEASE_BITS, EARLY_RELEASE_BITS + 1] {
            let mut first = UP;
            for bit in 0..bits {
                first[1 + bit / 8] |= 1 << (bit % 8);
            }
            let mut second = first;
            second[29] = 32;
            let events = backlog(&[first, second, chord(0, 0, 32), UP]);
            let _capture = events.capture_until_resume(2, HidResume::EarlyRelease);
            events.accepted(&next_keyboard(&events));
            let candidate = next_keyboard(&events);
            let release = events.early_release(&candidate);
            if bits == EARLY_RELEASE_BITS {
                assert_eq!(release.unwrap().bytes(), UP);
            } else {
                assert!(release.is_none());
                assert!(events.defer_press(&candidate));
            }
        }
    }

    #[test]
    fn overflow_blocks_early_release_even_with_a_known_release_at_the_front() {
        for saturate_log in [false, true] {
            let first = chord(1, 16, 0);
            let both = chord(1, 16, 32);
            let second = chord(1, 0, 32);
            let events = backlog(&[first, both, second, UP]);
            let mut full = [u8::MAX; KEYBOARD_REPORT_BYTES];
            full[0] = KEYBOARD_REPORT_ID;
            if saturate_log {
                events.output(Output::Keyboard(full));
                events.output(Output::Keyboard(UP));
            }
            let _capture = events.capture_until_resume(2, HidResume::EarlyRelease);
            events.accepted(&next_keyboard(&events));
            let pending = next_keyboard(&events);
            if saturate_log {
                for _ in 0..2 {
                    events.output(Output::Keyboard(full));
                    events.output(Output::Keyboard(UP));
                }
                assert_eq!(events.release_log(), (512, true));
            } else {
                for _ in 0..3 {
                    events.output(Output::Keyboard(first));
                    events.output(Output::Keyboard(UP));
                }
                assert!(!events.release_log().1);
            }
            assert!(events.early_release(&pending).is_none());
            assert!(events.defer_press(&pending));
            assert!(!recover_fresh(&events));
            assert!(!events.invalidate_hid.signaled());
        }
    }

    #[test]
    fn pending_projection_does_not_advance_usb_state_on_reset_or_cancellation() {
        for reset in [true, false] {
            let first = chord(1, 16, 0);
            let both = chord(1, 16, 32);
            let second = chord(1, 0, 32);
            let events = backlog(&[first, both, second, UP]);
            let capture = events.capture_until_resume(2, HidResume::EarlyRelease);
            events.accepted(&next_keyboard(&events));
            let pending = events.early_release(&next_keyboard(&events)).unwrap();
            assert_eq!(events.tracked.borrow().accepted, first);
            if reset {
                events.set_configured(false);
                events.set_configured(true);
                assert!(events.invalidate_hid.signaled());
                assert!(events.early_release(&both).is_none());
                assert_eq!(events.tracked.borrow().accepted, UP);
                assert!(events.tracked.borrow().suppressed.is_none());
                assert_eq!(events.release_log(), (0, false));
            } else {
                drop(capture);
                assert_eq!(events.tracked.borrow().accepted, first);
                events.accepted(pending.bytes());
                assert_eq!(events.tracked.borrow().accepted, chord(1, 0, 0));
                drain(&events, &[chord(1, 0, 0), UP]);
                assert_eq!(events.release_log(), (0, false));
            }
        }
    }

    fn drain(events: &Events, expected: &[Snapshot]) {
        for keys in expected {
            let raw = next_keyboard(events);
            let filtered = events.early_release(&raw);
            let sent = filtered
                .as_ref()
                .map_or(raw.as_slice(), super::super::Report::bytes);
            assert_eq!(sent, keys);
            events.accepted(sent);
        }
        assert!(events.tracked.borrow().suppressed.is_none());
    }

    #[test]
    fn cancelled_projection_masks_only_the_original_press_across_wrap() {
        let first = chord(3, 16, 0);
        let held = chord(1, 0, 0);
        let second = chord(1, 0, 32);
        let extra = chord(1, 8, 32);
        for candidate in [second, chord(3, 16, 32)] {
            for pending in [false, true] {
                let events = backlog(&[first, candidate, second, extra, held, second, UP]);
                let mut capture = Some(events.capture_until_resume(2, HidResume::EarlyRelease));
                events.accepted(&next_keyboard(&events));
                let projected = events.early_release(&next_keyboard(&events)).unwrap();
                assert_eq!(projected.bytes(), held);
                if pending {
                    drop(capture.take());
                }
                events.accepted(projected.bytes());
                drop(capture);
                assert!(events.early_release(&[4, 0]).is_none());
                events.accepted(&[4, 0]);
                events.output(Output::Keyboard(second));
                events.output(Output::Keyboard(UP));
                drain(
                    &events,
                    &[held, chord(1, 8, 0), held, second, UP, second, UP],
                );
                assert_eq!(events.release_log(), (0, false));
            }
        }
    }

    #[test]
    fn restarting_a_cancelled_scan_requires_the_original_fresh_boundary() {
        let first = chord(1, 16, 0);
        let both = chord(1, 16, 32);
        let second = chord(1, 0, 32);
        for pending in [false, true] {
            for recapture in [false, true] {
                let events = backlog(&[first, both, second, UP]);
                let mut capture = events.capture_until_resume(2, HidResume::EarlyRelease);
                events.accepted(&next_keyboard(&events));
                let replacement = events.early_release(&next_keyboard(&events)).unwrap();
                if !pending {
                    events.accepted(replacement.bytes());
                }
                events.output(Output::Keyboard(second));
                events.output(Output::Keyboard(UP));
                {
                    let scan = events.replay_batched_expiry(1, true, 1);
                    assert!(embassy_futures::poll_once(core::pin::pin!(scan)).is_pending());
                }
                if recapture {
                    drop(capture);
                    capture = events.capture_until_resume(2, HidResume::EarlyRelease);
                }
                if pending {
                    events.accepted(replacement.bytes());
                }
                assert!(events.tracked.borrow().suppressed.is_some());
                events.output(Output::Keyboard(first));
                events.output(Output::Keyboard(UP));
                assert!(recover_fresh(&events));
                assert!(events.tracked.borrow().suppressed.is_none());
                drop(capture);
                if recapture {
                    drain(&events, &[UP, first, UP]);
                } else {
                    drain(&events, &[UP, second, UP, first, UP]);
                }
                assert_eq!(events.release_log(), (0, false));
            }
        }
    }

    #[test]
    fn release_log_saturation_after_projection_does_not_unmask_stale_input() {
        let first = chord(1, 16, 0);
        let both = chord(1, 16, 32);
        let second = chord(1, 0, 32);
        let mut full = [u8::MAX; KEYBOARD_REPORT_BYTES];
        full[0] = KEYBOARD_REPORT_ID;
        let events = backlog(&[first, both, second, UP, full, UP]);
        let capture = events.capture_until_resume(2, HidResume::EarlyRelease);
        events.accepted(&next_keyboard(&events));
        let pending = events.early_release(&next_keyboard(&events)).unwrap();
        for keys in [full, UP, full, UP] {
            events.output(Output::Keyboard(keys));
        }
        assert_eq!(events.release_log(), (512, true));
        assert!(!recover_fresh(&events));
        drop(capture);
        events.accepted(pending.bytes());
        drain(&events, &[chord(1, 0, 0), UP, full, UP, full, UP, full, UP]);
        assert_eq!(events.release_log(), (0, false));
    }

    #[test]
    fn cancelled_projection_restores_a_continuous_hold_before_fresh_input() {
        let first = chord(1, 16, 0);
        let both = chord(1, 16, 32);
        let second = chord(1, 0, 32);
        let events = backlog(&[first, both, second, chord(1, 8, 32)]);
        let capture = events.capture_until_resume(2, HidResume::EarlyRelease);
        events.accepted(&next_keyboard(&events));
        let projected = events.early_release(&next_keyboard(&events)).unwrap();
        events.accepted(projected.bytes());
        for keys in [UP, second, UP, second, UP] {
            events.output(Output::Keyboard(keys));
        }
        assert!(!recover_fresh(&events));
        drop(capture);
        drain(
            &events,
            &[chord(1, 0, 0), chord(1, 8, 32), UP, second, UP, second, UP],
        );
        assert_eq!(events.release_log(), (0, false));
    }

    #[test]
    fn second_write_must_be_a_strict_subset_of_accepted_keys() {
        let accepted = chord(1, 16, 32);
        let short = [4, 0];
        for (candidate, defer) in [
            (&UP[..], false),
            (&chord(0, 16, 32)[..], false),
            (&chord(1, 0, 32)[..], false),
            (&chord(1, 16, 0)[..], false),
            (&accepted[..], true),
            (&chord(1, 16, 64)[..], true),
            (&chord(2, 0, 0)[..], true),
            (&chord(0, 32, 32)[..], true),
            (&short[..], true),
        ] {
            let events = Events::new();
            events.output(Output::Keyboard(accepted));
            events.output(Output::Keyboard(UP));
            let _capture = events.capture_until_resume(2, HidResume::ReleaseOnly);
            events.accepted(&next_keyboard(&events));
            assert_eq!(events.defer_press(candidate), defer);
            assert_eq!(events.recovery_paused(), defer);
        }
    }

    #[test]
    fn deferred_press_survives_cancellation_before_commit() {
        use core::pin::pin;
        use embassy_futures::poll_once;
        let events = Events::new();
        events.output(Output::Keyboard(chord(0, 0, 32)));
        events.output(Output::Keyboard(chord(1, 0, 0)));
        events.output(Output::Keyboard(UP));
        let capture = events.capture_until_resume(2, HidResume::ReleaseOnly);
        events.accepted(&next_keyboard(&events));
        let mixed = next_keyboard(&events);
        assert!(events.defer_press(&mixed));
        let mut wait = pin!(events.wait_for_recovery());
        assert!(poll_once(wait.as_mut()).is_pending());
        drop(capture);
        assert!(poll_once(wait).is_ready());
        assert!(!events.invalidate_hid.signaled());
        events.accepted(&mixed);
        assert_eq!(next_keyboard(&events), UP);
        events.accepted(&UP);
        assert_eq!(events.release_log(), (0, false));
    }

    #[test]
    fn post_commit_pause_ends_on_guard_drop_or_reset() {
        use core::pin::pin;
        use embassy_futures::poll_once;
        for reset in [false, true] {
            for policy in [HidResume::AfterService, HidResume::ReleaseOnly] {
                let events = staged_events();
                events.reports.clear();
                {
                    let mut tracker = events.tracked.borrow_mut();
                    tracker.reset();
                }
                let first = chord(1, 16, 0);
                let second = chord(1, 16, 32);
                for keys in [first, second, UP] {
                    events.output(Output::Keyboard(keys));
                }
                let capture = events.capture_until_resume(2, policy);
                events.accepted(&next_keyboard(&events));
                let pending = next_keyboard(&events);
                assert_eq!(pending, second);
                if !events.defer_press(&pending) {
                    events.accepted(&pending);
                }
                let mut wait = pin!(events.wait_for_recovery());
                assert!(poll_once(wait.as_mut()).is_pending());
                assert!(recover_fresh(&events));
                assert!(events.invalidate_hid.signaled());
                assert!(poll_once(wait.as_mut()).is_pending());
                if reset {
                    events.set_configured(false);
                    assert!(poll_once(wait).is_ready());
                    events.set_configured(true);
                    events.invalidate_hid.reset();
                    drop(capture);
                    assert_eq!(events.release_log(), (0, false));
                    assert_eq!(events.tracked.borrow().accepted, UP);
                } else {
                    drop(capture);
                    assert!(poll_once(wait).is_ready());
                    assert_eq!(next_keyboard(&events), UP);
                    events.accepted(&UP);
                    assert_eq!(events.release_log(), (0, false));
                }
            }
        }
    }

    #[test]
    fn accepted_releases_advance_the_boundary_across_sequence_wrap() {
        use core::{pin::pin, task::Poll};
        use embassy_futures::poll_once;
        for allowance in [1, 2, 3] {
            let events = staged_events();
            let capture = events.capture_with_progress(allowance);
            let tap = chord(0, 0, 32);
            events.output(Output::Keyboard(tap));
            events.output(Output::Keyboard(UP));
            let mut original = pin!(events.replay_batched_expiry(171, true, 8));
            assert!(poll_once(original.as_mut()).is_pending());
            for (i, report) in [tap, UP].into_iter().take(allowance.into()).enumerate() {
                assert!(!events.recovery_paused());
                assert_eq!(next_keyboard(&events), report);
                events.accepted(&report);
                assert_eq!(events.release_log(), (2 - i, false));
            }
            assert_eq!(poll_once(original), Poll::Ready(false));
            let mut wait = pin!(events.wait_for_recovery());
            assert!(poll_once(wait.as_mut()).is_pending());
            assert!(recover_fresh(&events));
            assert!(poll_once(wait).is_ready());
            drop(capture);
            if allowance == 1 {
                assert_eq!(next_keyboard(&events), UP);
                events.accepted(&UP);
            }
            for report in [tap, UP] {
                assert_eq!(next_keyboard(&events), report);
                events.accepted(&report);
            }
            assert_eq!(events.release_log(), (0, false));
        }
    }

    #[test]
    fn restarting_after_a_press_keeps_the_accepted_modifier_continuous() {
        let events = staged_events();
        let held = chord(1, 0, 0);
        let press = chord(1, 16, 0);
        events.reports.clear();
        {
            let mut tracker = events.tracked.borrow_mut();
            tracker.reset();
            tracker.observe(held);
            tracker.accepted(&held);
        }
        events.output(Output::Keyboard(press));
        events.output(Output::Keyboard(held));
        let _capture = events.capture_with_progress(1);
        assert_eq!(next_keyboard(&events), press);
        events.accepted(&press);
        let overlap = chord(1, 0, 32);
        for keys in [overlap, held, UP] {
            events.output(Output::Keyboard(keys));
        }
        assert!(recover_fresh(&events));
        for keys in [held, overlap, held, UP] {
            assert_eq!(next_keyboard(&events), keys);
            events.accepted(&keys);
        }
        assert_eq!(events.release_log(), (0, false));
    }

    #[test]
    fn two_accepted_presses_keep_both_release_groups_and_a_fresh_repress() {
        let events = Events::new();
        events.set_configured(true);
        events.invalidate_hid.reset();
        events.reports.clear();
        let a = chord(0, 16, 0);
        let b = chord(0, 0, 32);
        let both = chord(0, 16, 32);
        for keys in [a, both, b, UP, a, UP] {
            events.output(Output::Keyboard(keys));
        }
        let _capture = events.capture_with_progress(2);
        events.output(Output::Keyboard(b));
        events.output(Output::Keyboard(UP));
        for keys in [a, both] {
            assert_eq!(next_keyboard(&events), keys);
            events.accepted(&keys);
        }
        assert!(events.recovery_paused());
        assert!(recover_fresh(&events));
        for keys in [b, UP, b, UP] {
            assert_eq!(next_keyboard(&events), keys);
            events.accepted(&keys);
        }
        assert_eq!(events.release_log(), (0, false));
        while let core::task::Poll::Ready(report) =
            embassy_futures::poll_once(events.reports.receive())
        {
            assert_ne!(report.bytes()[0], KEYBOARD_REPORT_ID);
        }
    }

    #[test]
    fn paused_transport_resumes_on_reset_cancellation_or_saturation() {
        use core::pin::pin;
        use embassy_futures::poll_once;
        enum Change {
            Reset,
            Cancel,
            Saturate,
        }
        for change in [Change::Reset, Change::Cancel, Change::Saturate] {
            let events = staged_events();
            let capture = events.capture_with_progress(1);
            events.accepted(&next_keyboard(&events));
            let mut wait = pin!(events.wait_for_recovery());
            assert!(poll_once(wait.as_mut()).is_pending());
            match change {
                Change::Reset => {
                    events.set_configured(false);
                    assert!(poll_once(wait).is_ready());
                    events.set_configured(true);
                    events.invalidate_hid.reset();
                    assert!(!recover_fresh(&events));
                    assert_eq!(events.release_log(), (0, false));
                }
                Change::Cancel => {
                    let mut recovery = pin!(events.replay_batched_expiry(171, true, 8));
                    assert!(poll_once(recovery.as_mut()).is_pending());
                    drop(capture);
                    let _replacement = events.capture_with_progress(1);
                    assert!(poll_once(wait).is_ready());
                    assert_eq!(poll_once(recovery), core::task::Poll::Ready(false));
                    assert_eq!(next_keyboard(&events), UP);
                }
                Change::Saturate => {
                    let mut full = [u8::MAX; KEYBOARD_REPORT_BYTES];
                    full[0] = KEYBOARD_REPORT_ID;
                    for _ in 0..3 {
                        events.output(Output::Keyboard(full));
                        events.output(Output::Keyboard(UP));
                    }
                    assert_eq!(events.release_log(), (512, true));
                    assert!(!recover_fresh(&events));
                    drop(capture);
                    assert!(poll_once(wait).is_ready());
                    for report in [UP, full, UP, full, UP, full, UP] {
                        assert_eq!(next_keyboard(&events), report);
                        events.accepted(&report);
                    }
                    assert_eq!(events.release_log(), (0, false));
                }
            }
        }
    }

    #[test]
    fn retry_keeps_two_fresh_taps_without_reviving_a_stale_hold() {
        use core::{pin::pin, task::Poll};
        use embassy_futures::poll_once;
        let events = staged_events();
        let stale = chord(0, 4, 0);
        events.output(Output::Keyboard(stale));
        let capture = events.capture_recovery_input();
        let mut recovery = pin!(events.replay_batched_expiry(171, true, 1));
        for _ in 0..2 {
            assert!(poll_once(recovery.as_mut()).is_pending());
        }
        for keys in [chord(1, 4, 32), stale, chord(0, 20, 0), stale] {
            events.output(Output::Keyboard(keys));
        }
        assert_eq!(poll_once(recovery), Poll::Ready(false));
        assert!(recover_fresh(&events));
        drop(capture);
        for keys in [
            chord(0, 0, 32),
            UP,
            chord(1, 0, 32),
            UP,
            chord(0, 16, 0),
            UP,
        ] {
            assert_eq!(next_keyboard(&events), keys);
            events.accepted(&keys);
        }
        assert_eq!(events.release_log(), (0, false));
    }

    #[test]
    fn fresh_tap_from_all_up_emits_no_extra_release() {
        let events = Events::new();
        events.set_configured(true);
        events.invalidate_hid.reset();
        events.reports.clear();
        let _capture = events.capture_recovery_input();
        let down = chord(1, 8, 32);
        events.output(Output::Keyboard(down));
        events.output(Output::Keyboard(UP));
        assert!(recover_fresh(&events));
        for keys in [down, UP] {
            assert_eq!(next_keyboard(&events), keys);
            events.accepted(&keys);
        }
        while let core::task::Poll::Ready(report) =
            embassy_futures::poll_once(events.reports.receive())
        {
            assert_ne!(report.bytes()[0], KEYBOARD_REPORT_ID);
        }
        assert_eq!(events.release_log(), (0, false));
    }

    #[test]
    fn too_many_retained_release_bits_fall_back_without_cancelling() {
        let events = staged_events();
        let pending = next_keyboard(&events);
        let _capture = events.capture_recovery_input();
        let mut full = [u8::MAX; KEYBOARD_REPORT_BYTES];
        full[0] = KEYBOARD_REPORT_ID;
        events.output(Output::Keyboard(full));
        events.output(Output::Keyboard(UP));
        assert_eq!(events.release_log(), (BITS + 3, false));
        assert!(!recover_fresh(&events));
        assert!(!events.invalidate_hid.signaled());
        events.accepted(&pending);
        for keys in [UP, full, UP] {
            assert_eq!(next_keyboard(&events), keys);
            events.accepted(&keys);
        }
        assert_eq!(events.release_log(), (0, false));
    }

    #[test]
    fn capture_overflow_leaves_the_pending_write_and_fifo_intact() {
        let events = staged_events();
        let pending = next_keyboard(&events);
        let _capture = events.capture_recovery_input();
        let down = chord(0, 8, 0);
        let fresh = [down, UP, down, UP, down, UP];
        for keys in fresh {
            events.output(Output::Keyboard(keys));
        }
        assert!(!recover_fresh(&events));
        assert!(!events.invalidate_hid.signaled());
        events.accepted(&pending);
        for keys in core::iter::once(UP).chain(fresh) {
            assert_eq!(next_keyboard(&events), keys);
            events.accepted(&keys);
        }
        assert_eq!(events.release_log(), (0, false));
    }

    #[test]
    fn fresh_commit_checks_reset_progress_and_capture_cancellation() {
        use core::{pin::pin, task::Poll};
        use embassy_futures::poll_once;
        enum Change {
            Reset,
            Accepted,
            Cancel,
            Input,
        }
        for change in [
            Change::Reset,
            Change::Accepted,
            Change::Cancel,
            Change::Input,
        ] {
            let events = staged_events();
            let pending = next_keyboard(&events);
            let capture = events.capture_recovery_input();
            events.output(Output::Keyboard(chord(0, 8, 0)));
            events.output(Output::Keyboard(UP));
            let mut recovery = pin!(events.replay_batched_expiry(256, true, 8));
            for _ in 0..3 {
                assert!(poll_once(recovery.as_mut()).is_pending());
            }
            match change {
                Change::Reset => {
                    events.set_configured(false);
                    events.set_configured(true);
                    events.invalidate_hid.reset();
                }
                Change::Accepted => events.accepted(&pending),
                Change::Cancel => drop(capture),
                Change::Input => events.output(Output::Keyboard(chord(0, 16, 0))),
            }
            assert_eq!(poll_once(recovery), Poll::Ready(false));
            assert!(!events.invalidate_hid.signaled());
            if matches!(change, Change::Reset | Change::Accepted) {
                assert!(!recover_fresh(&events));
            }
            if matches!(change, Change::Reset) {
                assert_eq!(events.release_log(), (0, false));
            } else {
                for keys in [UP, chord(0, 8, 0), UP] {
                    assert_eq!(next_keyboard(&events), keys);
                }
                if matches!(change, Change::Input) {
                    assert_eq!(next_keyboard(&events), chord(0, 16, 0));
                }
            }
        }
    }

    #[test]
    fn fresh_release_of_a_continuously_held_modifier_follows_the_tap() {
        let events = staged_events();
        let held = chord(1, 0, 0);
        {
            let mut tracker = events.tracked.borrow_mut();
            tracker.reset();
            tracker.observe(held);
            tracker.accepted(&held);
        }
        let _capture = events.capture_recovery_input();
        for keys in [chord(1, 0, 32), held, UP] {
            events.output(Output::Keyboard(keys));
        }
        assert!(recover_fresh(&events));
        for keys in [chord(1, 0, 32), held, UP] {
            assert_eq!(next_keyboard(&events), keys);
            events.accepted(&keys);
        }
        assert_eq!(events.release_log(), (0, false));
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
