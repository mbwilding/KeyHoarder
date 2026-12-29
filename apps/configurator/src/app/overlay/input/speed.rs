use super::{Calculation, Speed, SpeedMode};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const STEP: Duration = Duration::from_millis(250);
const PAUSE: Duration = Duration::from_secs(3);
const TRIGGER: Duration = Duration::from_secs(2);
const HZ: i64 = 4;
const KEEP: i64 = (Speed::HISTORY.1 + Speed::WINDOW.1) as i64 * HZ;

fn tick(duration: Duration) -> i64 {
    (duration.as_millis() / STEP.as_millis()) as i64
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Graph {
    pub wpm: u16,
    pub points: Vec<Option<u16>>,
}

struct Bucket {
    tick: i64,
    start: i64,
    count: u32,
}

#[derive(Default)]
pub(super) struct Meter {
    origin: Option<Instant>,
    pub(super) last: Option<Instant>,
    recent: VecDeque<Instant>,
    triggered: bool,
    paused: Duration,
    bins: VecDeque<Bucket>,
    cache: RefCell<Option<(i64, Speed, Graph)>>,
}

impl Meter {
    pub(super) fn press(&mut self, now: Instant, options: Speed) {
        let last = self.last.replace(now).unwrap_or(now);
        let gap = now.duration_since(last);
        if gap >= Duration::from_secs(options.idle.into()) {
            self.triggered = false;
        }
        self.recent.push_back(now);
        while self.recent.len() > usize::from(Speed::THRESHOLD.1)
            || now.duration_since(self.recent[0]) > TRIGGER
        {
            self.recent.pop_front();
        }
        self.triggered |= self.recent.len() >= usize::from(options.threshold);

        if gap >= PAUSE && options.calculation == Calculation::Active {
            // Keep each burst in its own bucket, including isolated key presses.
            self.paused += gap - STEP;
        }
        if self.origin.is_none() {
            self.cache.get_mut().take();
        }
        let origin = *self.origin.get_or_insert(now);
        let at = tick(now.duration_since(origin) - self.paused);
        if let Some(last) = self.bins.back_mut()
            && last.tick == at
        {
            last.count += 1;
            return;
        }
        let start = if gap >= PAUSE && options.calculation == Calculation::Bursts {
            at
        } else {
            self.bins.back().map_or(0, |b| b.start)
        };
        self.bins.push_back(Bucket {
            tick: at,
            start,
            count: 1,
        });
        while self.bins[0].tick < at - KEEP {
            self.bins.pop_front();
        }
    }

    fn visible(&self, now: Instant, options: Speed) -> bool {
        match options.mode {
            SpeedMode::Always => true,
            SpeedMode::Off => false,
            SpeedMode::Typing => {
                self.triggered
                    && self.last.is_some_and(|last| {
                        now.duration_since(last) < Duration::from_secs(options.idle.into())
                    })
            }
        }
    }

    fn cutoff(&self, options: Speed) -> i64 {
        let Some((last, origin)) = self.last.zip(self.origin) else {
            return 0;
        };
        let last = tick(last.duration_since(origin));
        match options.calculation {
            Calculation::Active => last + 1,
            Calculation::Bursts => last + tick(PAUSE),
            Calculation::Continuous => last + i64::from(options.window) * HZ + 1,
        }
    }

    pub(super) fn graph(&self, now: Instant, options: Speed) -> Option<Graph> {
        if !self.visible(now, options) {
            return None;
        }
        let elapsed = now.duration_since(self.origin.unwrap_or(now));
        let at = tick(elapsed).min(self.cutoff(options));
        let mut cache = self.cache.borrow_mut();
        if let Some((cached, settings, graph)) = &*cache
            && *cached == at
            && *settings == options
        {
            return Some(graph.clone());
        }
        let latest = self.bins.back().map_or(0, |b| b.tick + 1);
        let end = match options.calculation {
            Calculation::Active => latest,
            _ => at.max(latest),
        };
        let graph = self.rolling(end, options);
        *cache = Some((at, options, graph.clone()));
        Some(graph)
    }

    // One sliding sum over quarter-second counts, including the warmup before the visible graph.
    fn rolling(&self, end: i64, options: Speed) -> Graph {
        let length = i64::from(options.history) * HZ;
        let window = i64::from(options.window) * HZ;
        let mut points = Vec::with_capacity(length as usize);
        let (mut lo, mut hi, mut count) = (0, 0, 0u32);
        for at in end - length + 1..=end {
            while let Some(bin) = self.bins.get(hi).filter(|b| b.tick < at) {
                count += bin.count;
                hi += 1;
            }
            let Some(last) = hi.checked_sub(1).and_then(|i| self.bins.get(i)) else {
                points.push(None);
                continue;
            };
            let from = last.start.max(at - window);
            while lo < hi && self.bins[lo].tick < from {
                count -= self.bins[lo].count;
                lo += 1;
            }
            if options.calculation == Calculation::Bursts && at - last.tick >= tick(PAUSE) {
                points.push(None);
                continue;
            }
            let seconds = (at - from).max(HZ) as f32 / HZ as f32;
            points.push(Some((count as f32 * 12. / seconds).round() as u16));
        }
        Graph {
            wpm: points.last().copied().flatten().unwrap_or(0),
            points,
        }
    }

    pub(super) fn wake(&self, now: Instant, options: Speed) -> Option<Duration> {
        if !self.visible(now, options) {
            return None;
        }
        let last = self.last?;
        let age = now.duration_since(last);
        let elapsed = now.duration_since(self.origin?);
        let hide = (options.mode == SpeedMode::Typing)
            .then(|| Duration::from_secs(options.idle.into()).saturating_sub(age));
        if tick(elapsed) >= self.cutoff(options) {
            return hide;
        }
        let wait = STEP - Duration::from_nanos((elapsed.as_nanos() % STEP.as_nanos()) as u64);
        Some(hide.map_or(wait, |h| h.min(wait)))
    }
}
