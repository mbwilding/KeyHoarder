use core::{
    cell::{Cell, RefCell},
    task::Context,
};
use defy_core::focus::image::{
    journal::{Controller, Progress},
    writer::{Completion, Input},
};

pub(crate) struct Storage<'a, const MARKERS: bool> {
    pub(crate) controller: RefCell<Controller<'a>>,
    pub(crate) clock: Cell<u32>,
    polled: Cell<bool>,
    pub(crate) idle: Cell<bool>,
    pub(crate) tickets: Cell<u64>,
    pub(crate) boundary: Cell<u64>,
    pending: Cell<Option<(u64, usize)>>,
    cut: u64,
}

impl<'a, const MARKERS: bool> Storage<'a, MARKERS> {
    pub(crate) fn new(controller: Controller<'a>, cut: u64) -> Self {
        Self {
            controller: RefCell::new(controller),
            clock: Cell::new(0),
            polled: Cell::new(false),
            idle: Cell::new(false),
            tickets: Cell::new(0),
            boundary: Cell::new(0),
            pending: Cell::new(None),
            cut,
        }
    }
    pub(crate) fn begin_turn(&self, split: bool) -> bool {
        let deferred = split && self.pending.get().is_some();
        self.polled.set(deferred);
        deferred
    }

    pub(crate) fn expects_cut(&self) -> bool {
        self.cut != 0
    }

    pub(crate) fn interrupted(&self) -> bool {
        self.expects_cut() && self.boundary.get() == self.cut
    }

    fn transaction(&self, save: &mut Controller<'_>, input: &mut Input<'_>, now: u32) -> Progress {
        if self.pending.get().is_none() {
            return save.poll_transaction(input, now);
        }
        save.observe(input, now);
        self.advance(save);
        Progress::More
    }

    pub(crate) fn advance(&self, save: &mut Controller<'_>) {
        use defy_core::focus::image::journal::Operation;
        let (ticket, first) = self.pending.get().unwrap();
        let now = self.clock.get();
        let mut request = save.pending(ticket).unwrap();
        if first == request.units() {
            assert!(save.complete(now, ticket, Completion::Success));
            self.tickets.set(ticket);
            self.pending.set(None);
        } else {
            let stride = match request.operation() {
                Operation::Program { .. } => 64,
                _ => 1,
            };
            let end = (first + stride).min(request.units());
            assert!(request.apply(first..end));
            self.pending.set(Some((ticket, end)));
            self.boundary.set(self.boundary.get() + 1);
        }
    }

    pub(crate) fn service(&self, input: &mut Input<'_>, cx: &mut Context<'_>) {
        let mut save = self.controller.borrow_mut();
        let now = self.clock.get();
        if self.polled.replace(true) {
            save.observe(input, now);
            return;
        }
        self.idle.set(false);
        let progress = if MARKERS {
            self.transaction(&mut save, input, now)
        } else {
            save.poll_deferred(input, now)
        };
        match progress {
            Progress::Idle => {
                self.idle.set(true);
                return;
            }
            Progress::Wait(_) => return,
            Progress::More => (),
            Progress::Submitted(ticket) => {
                assert_eq!(ticket, self.tickets.get() + 1);
                self.boundary.set(self.boundary.get() + 1);
                if MARKERS {
                    self.pending.set(Some((ticket, 0)));
                } else {
                    self.tickets.set(ticket);
                    if self.interrupted() {
                        return;
                    }
                    assert!(save.complete(now, ticket, Completion::Success));
                }
            }
            p => panic!("journal {p:?}"),
        }
        cx.waker().wake_by_ref();
    }
}
