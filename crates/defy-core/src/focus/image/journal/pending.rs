use super::{SIZE, WORD};
use crate::focus::image::writer::Step;
use core::ops::Range;

pub(super) const PAGE: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Erase,
    Publish,
    Retire,
    Program { offset: usize },
}

/// A simulated request borrowed from the writer until completion or timeout.
pub struct Pending<'a> {
    operation: Operation,
    destination: &'a mut [u8],
    pub(super) source: &'a [u8],
}

impl<'a> Pending<'a> {
    pub(super) fn new(destination: &'a mut [u8; SIZE], step: Step<'a>) -> Self {
        match step {
            Step::Erase { .. } => Self {
                operation: Operation::Erase,
                destination,
                source: &[],
            },
            Step::Program { offset, bytes, .. } => Self {
                operation: Operation::Program { offset },
                destination: &mut destination[offset..offset + bytes.len()],
                source: bytes,
            },
            _ => unreachable!(),
        }
    }

    pub(super) fn marker(destination: &'a mut [u8; WORD], publish: bool) -> Self {
        Self {
            operation: if publish {
                Operation::Publish
            } else {
                Operation::Retire
            },
            destination,
            source: if publish {
                &super::STAGED
            } else {
                &super::PRIMARY
            },
        }
    }

    pub fn operation(&self) -> Operation {
        self.operation
    }

    fn stride(&self) -> usize {
        match self.operation {
            Operation::Erase => PAGE,
            Operation::Program { .. } | Operation::Publish | Operation::Retire => WORD,
        }
    }

    pub fn units(&self) -> usize {
        self.destination.len() / self.stride()
    }

    /// Apply whole pages for erase or whole words for program, relative to this request.
    pub fn apply(&mut self, units: Range<usize>) -> bool {
        if units.start > units.end || units.end > self.units() {
            return false;
        }
        match self.operation {
            Operation::Erase => {
                for page in &mut self.destination.as_chunks_mut::<PAGE>().0[units] {
                    page.fill(0xff);
                }
            }
            Operation::Retire => {
                if !units.is_empty() {
                    self.destination.fill(0xff);
                }
            }
            Operation::Program { .. } | Operation::Publish => {
                let dst = &mut self.destination.as_chunks_mut::<WORD>().0[units.clone()];
                let src = &self.source.as_chunks::<WORD>().0[units];
                for (to, &from) in dst.iter_mut().zip(src) {
                    *to = (u32::from_ne_bytes(*to) & u32::from_ne_bytes(from)).to_ne_bytes();
                }
            }
        }
        true
    }

    pub(super) fn finish(self) {
        match self.operation {
            Operation::Erase => self.destination[..SIZE].fill(0xff),
            Operation::Program { .. } => self.destination.copy_from_slice(self.source),
            Operation::Publish | Operation::Retire => unreachable!(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus::image::{
        journal::{Journal, Progress, Session, tests::fixture},
        tests::send,
        writer::{Completion, Failure, Input},
    };

    fn start(journal: &mut Journal) -> Session<'_> {
        journal.staged.fill(0x5a);
        let mut session = Session::open(journal).unwrap();
        for line in [
            "settings.defaultLayer 3",
            "led.brightness 17",
            "macros.map 3 4 0",
        ] {
            send(session.focus(), line);
        }
        session.request_reset();
        session
    }

    fn restart(journal: &Journal, expected: &[u8; SIZE]) {
        assert!(journal.selected() == expected);
        let mut copy =
            Journal::from_parts(journal.primary, journal.staged, journal.marker).unwrap();
        let mut session = Session::open(&mut copy).unwrap();
        assert!((0..256).any(|_| session.poll(0) == Progress::Idle));
        assert!(!copy.recovering());
        assert!(copy.selected() == expected);
    }

    #[test]
    fn every_page_and_word_boundary_restarts_from_the_selected_copy() {
        let (old, new) = fixture();
        for reversed in [false, true] {
            let mut journal = Journal::new(old).unwrap();
            let mut session = start(&mut journal);
            let (focus, mut controller) = session.split();
            let mut cuts = 0;
            let mut requests = 0;
            for _ in 0..512 {
                match controller.poll_request(&mut Input::Live(focus), 0) {
                    Progress::More => continue,
                    Progress::Submitted(ticket) => {
                        requests += 1;
                        let expected = if ticket <= 34 { &old } else { &new };
                        assert!(controller.pending(ticket + 1).is_none());
                        let count = controller.pending(ticket).unwrap().units();
                        assert!(!controller.pending(ticket).unwrap().apply(0..count + 1));
                        restart(controller.journal(), expected);
                        cuts += 1;
                        for i in 0..count {
                            let unit = if reversed { count - i - 1 } else { i };
                            assert!(controller.pending(ticket).unwrap().apply(unit..unit + 1));
                            restart(controller.journal(), expected);
                            cuts += 1;
                        }
                        assert!(controller.complete(0, ticket, Completion::Success));
                        assert!(controller.pending(ticket).is_none());
                    }
                    Progress::ResetReady => break,
                    other => panic!("{other:?}"),
                }
            }
            assert_eq!(requests, 68);
            assert_eq!(cuts, 2 * (SIZE / PAGE + SIZE / WORD) + requests);
            assert!(!controller.journal().recovering());
            assert!(controller.journal().primary == new);
        }
    }

    #[test]
    fn missing_page_body_or_header_never_completes_reset_on_false_success() {
        for recovery in [false, true] {
            for fail_at in [
                Operation::Erase,
                Operation::Program { offset: SIZE - 256 },
                Operation::Program { offset: 0 },
            ] {
                let (old, new) = fixture();
                let mut journal = Journal::new(old).unwrap();
                let mut session = start(&mut journal);
                let (focus, mut controller) = session.split();
                let mut now = 0;
                let mut failures = 0;
                let mut fault = None;
                for _ in 0..1600 {
                    match controller.poll_request(&mut Input::Live(focus), now) {
                        Progress::More => (),
                        Progress::Wait(delay) => now += delay,
                        Progress::Submitted(ticket) => {
                            let target = controller.journal().recovering() == recovery;
                            let mut pending = controller.pending(ticket).unwrap();
                            let skip = target && pending.operation() == fail_at;
                            failures += usize::from(skip);
                            assert!(pending.apply(0..pending.units() - usize::from(skip)));
                            assert!(controller.complete(now, ticket, Completion::Success));
                        }
                        Progress::Fault(reason) => {
                            fault = Some(reason);
                            break;
                        }
                        other => panic!("{other:?}"),
                    }
                }
                assert_eq!(failures, 3);
                assert_eq!(
                    fault,
                    Some(if fail_at == Operation::Erase {
                        Failure::EraseMismatch
                    } else {
                        Failure::WriteMismatch
                    })
                );
                restart(controller.journal(), if recovery { &new } else { &old });
            }
        }
    }

    #[test]
    fn rejected_and_expired_requests_cannot_mutate_the_simulated_pages() {
        let (old, _) = fixture();
        let mut journal = Journal::new(old).unwrap();
        let mut session = start(&mut journal);
        let (focus, mut controller) = session.split();
        let mut input = Input::Live(focus);
        let now = u32::MAX - 100;
        assert!(
            (0..256).any(|_| controller.poll_request(&mut input, now) == Progress::Submitted(1))
        );
        assert!(controller.complete(now, 1, Completion::Rejected));
        assert!(controller.pending(1).is_none());
        assert_eq!(controller.poll_request(&mut input, now), Progress::Wait(50));
        assert_eq!(
            controller.poll_request(&mut input, now + 50),
            Progress::More
        );
        assert_eq!(
            controller.poll_request(&mut input, now + 50),
            Progress::Submitted(2)
        );
        assert!(controller.pending(2).is_some());
        assert!(!controller.complete(now + 50, 1, Completion::Success));
        assert_eq!(
            controller.poll_request(&mut input, 449),
            Progress::Fault(Failure::Timeout)
        );
        assert!(controller.pending(2).is_none());
        assert!(!controller.complete(450, 2, Completion::Success));
        assert!(controller.journal().staged.iter().all(|&b| b == 0x5a));
        restart(controller.journal(), &old);
    }

    #[test]
    fn marker_outcomes_gate_primary_mutation_and_reset_across_wrap() {
        let (old, new) = fixture();
        for target in [Operation::Publish, Operation::Retire] {
            for outcome in [
                Some(Completion::Rejected),
                Some(Completion::Failed),
                Some(Completion::Success),
                None,
            ] {
                for applied in [false, true] {
                    let mut journal = Journal::new(old).unwrap();
                    let mut session = start(&mut journal);
                    let (focus, mut controller) = session.split();
                    let mut input = Input::Live(focus);
                    let mut now = u32::MAX - 100;
                    let mut requests = 0;
                    let mut result = None;
                    for _ in 0..520 {
                        match controller.poll_transaction(&mut input, now) {
                            Progress::More => (),
                            Progress::Submitted(ticket) => {
                                requests += 1;
                                assert_eq!(ticket, requests);
                                let operation = controller.pending(ticket).unwrap().operation();
                                match ticket {
                                    35 => assert_eq!(operation, Operation::Publish),
                                    70 => assert_eq!(operation, Operation::Retire),
                                    _ => assert!(matches!(
                                        operation,
                                        Operation::Erase | Operation::Program { .. }
                                    )),
                                }
                                if operation == target {
                                    let publishing = target == Operation::Publish;
                                    restart(
                                        controller.journal(),
                                        if publishing { &old } else { &new },
                                    );
                                    assert!(controller.pending(ticket - 1).is_none());
                                    assert!(!controller.complete(
                                        now,
                                        ticket - 1,
                                        Completion::Success
                                    ));
                                    if applied {
                                        let mut active = controller.pending(ticket).unwrap();
                                        assert_eq!(active.units(), 1);
                                        assert!(!active.apply(0..2));
                                        assert!(active.apply(0..1));
                                    }
                                    assert_eq!(
                                        controller.journal().recovering(),
                                        publishing == applied
                                    );
                                    restart(
                                        controller.journal(),
                                        if publishing && !applied { &old } else { &new },
                                    );
                                    now = now.wrapping_add(499);
                                    assert_eq!(
                                        controller.poll_transaction(&mut input, now),
                                        Progress::Wait(1)
                                    );
                                    if let Some(status) = outcome {
                                        assert!(controller.complete(now, ticket, status));
                                    } else {
                                        now = now.wrapping_add(1);
                                        assert!(!controller.complete(
                                            now,
                                            ticket,
                                            Completion::Success
                                        ));
                                    }
                                    assert!(controller.pending(ticket).is_none());
                                    assert!(!controller.complete(now, ticket, Completion::Success));
                                } else {
                                    let mut request = controller.pending(ticket).unwrap();
                                    assert!(request.apply(0..request.units()));
                                    assert!(controller.complete(now, ticket, Completion::Success));
                                }
                            }
                            other => {
                                result = Some(other);
                                break;
                            }
                        }
                    }
                    let expected = match outcome {
                        None => Progress::Fault(Failure::Timeout),
                        Some(Completion::Rejected) => Progress::Fault(Failure::Rejected),
                        Some(Completion::Failed) => Progress::Fault(Failure::Callback),
                        Some(Completion::Success) if applied => Progress::ResetReady,
                        _ => Progress::Fault(if target == Operation::Publish {
                            Failure::WriteMismatch
                        } else {
                            Failure::EraseMismatch
                        }),
                    };
                    assert_eq!(result, Some(expected));
                    assert_eq!(controller.poll_transaction(&mut input, now), expected);
                    if expected != Progress::ResetReady && target == Operation::Publish {
                        assert_eq!(requests, 35);
                        assert!(controller.journal().primary == old);
                    } else {
                        assert_eq!(requests, 70);
                        assert!(controller.journal().primary == new);
                    }
                }
            }
        }
    }
}
