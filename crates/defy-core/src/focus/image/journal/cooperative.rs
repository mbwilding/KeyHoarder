use super::{Error, Journal, PRIMARY, SIZE, STAGED, WORD, validation::Validation};
#[cfg(not(target_os = "none"))]
use crate::focus::image::{ble, eeprom::Metadata};
use crate::focus::{
    Focus,
    image::writer::{Completion, Failure, Input, Save, Step, TIMEOUT_MS, Writer, WriterStorage},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Idle,
    Wait(u32),
    More,
    Submitted(u64),
    ResetReady,
    Fault(Failure),
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Prepare,
    Stage,
    Validate(Validation),
    Restore,
    Copy,
    Retire,
    Mark {
        publish: bool,
        since: u32,
    },
    Fault(Failure),
}

impl Phase {
    fn startup(journal: &Journal) -> Self {
        if journal.marker == PRIMARY {
            Self::Prepare
        } else if journal.primary == journal.staged {
            Self::Retire
        } else {
            Self::Restore
        }
    }
}

#[derive(Default)]
pub struct Runtime {
    storage: WriterStorage,
    phase: Phase,
}

impl Runtime {
    pub fn open_parts<'a>(
        &'a mut self,
        slot: &'a mut core::mem::MaybeUninit<Journal>,
        primary: &[u8; SIZE],
        staged: &[u8; SIZE],
        marker: [u8; WORD],
    ) -> Result<(&'a mut Focus, Controller<'a>), Error> {
        let selected = Journal::select(primary, staged, marker)?;
        let (focus, save) = self.storage.open(selected)?;
        let journal = slot.write(Journal::erased());
        journal.primary.copy_from_slice(primary);
        journal.staged.copy_from_slice(staged);
        journal.marker = marker;
        self.phase = Phase::startup(journal);
        Ok((
            focus,
            Controller {
                journal,
                save,
                phase: &mut self.phase,
            },
        ))
    }

    pub fn open<'a>(
        &'a mut self,
        journal: &'a mut Journal,
    ) -> Result<(&'a mut Focus, Controller<'a>), Error> {
        let (focus, save) = self.storage.open(journal.selected())?;
        self.phase = Phase::startup(journal);
        Ok((
            focus,
            Controller {
                journal,
                save,
                phase: &mut self.phase,
            },
        ))
    }
}

pub struct Session<'a> {
    journal: &'a mut Journal,
    writer: Writer,
    phase: Phase,
}

impl<'a> Session<'a> {
    pub fn open(journal: &'a mut Journal) -> Result<Self, Error> {
        let writer = Writer::open(journal.selected())?;
        let phase = Phase::startup(journal);
        Ok(Self {
            journal,
            writer,
            phase,
        })
    }

    pub fn focus(&mut self) -> &mut Focus {
        &mut self.writer.focus
    }

    pub fn request_reset(&mut self) {
        self.writer.request_reset();
    }

    pub fn journal(&self) -> &Journal {
        self.journal
    }

    pub fn split(&mut self) -> (&mut Focus, Controller<'_>) {
        let (focus, save) = self.writer.parts();
        (
            focus,
            Controller {
                journal: self.journal,
                save,
                phase: &mut self.phase,
            },
        )
    }

    pub fn poll(&mut self, now: u32) -> Progress {
        let (focus, mut controller) = self.split();
        controller.poll(&mut Input::Live(focus), now)
    }
}

pub struct Controller<'a> {
    journal: &'a mut Journal,
    save: &'a mut Save,
    phase: &'a mut Phase,
}

impl Controller<'_> {
    #[cfg(not(target_os = "none"))]
    pub fn metadata_cycle(&mut self, now: u32, triggers: Metadata) -> Metadata {
        self.save.metadata_cycle(now, triggers)
    }

    #[cfg(not(target_os = "none"))]
    pub fn edit_ble(&mut self, edit: ble::Edit<'_>, now: u32) -> Result<(), ble::Error> {
        self.save.edit_ble(edit, now)
    }

    #[cfg(not(target_os = "none"))]
    pub fn request_flush(&mut self) {
        self.save.request_flush();
    }

    pub fn request_reset(&mut self) {
        self.save.request_reset();
    }

    pub fn staging(&self) -> bool {
        matches!(self.phase, Phase::Stage)
    }

    pub fn journal(&self) -> &Journal {
        self.journal
    }

    pub fn observe(&mut self, input: &mut Input<'_>, now: u32) -> bool {
        self.save.observe(input, now)
    }

    pub fn poll(&mut self, input: &mut Input<'_>, now: u32) -> Progress {
        match self.poll_deferred(input, now) {
            Progress::Submitted(ticket) => {
                assert!(self.complete(now, ticket, Completion::Success));
                Progress::More
            }
            other => other,
        }
    }

    pub fn complete(&mut self, now: u32, ticket: u64, result: Completion) -> bool {
        let Phase::Mark { publish, since } = *self.phase else {
            return self.save.complete(now, ticket, result);
        };
        if ticket != self.save.current_ticket() {
            return false;
        }
        if now.wrapping_sub(since) >= TIMEOUT_MS {
            *self.phase = Phase::Fault(Failure::Timeout);
            return false;
        }
        let expected = if publish { STAGED } else { PRIMARY };
        *self.phase = match result {
            Completion::Rejected => Phase::Fault(Failure::Rejected),
            Completion::Failed => Phase::Fault(Failure::Callback),
            Completion::Success if self.journal.marker != expected => Phase::Fault(if publish {
                Failure::WriteMismatch
            } else {
                Failure::EraseMismatch
            }),
            Completion::Success if publish => Phase::Restore,
            Completion::Success => Phase::Prepare,
        };
        true
    }

    /// The RAM operation takes effect before its simulated callback.
    pub fn poll_deferred(&mut self, input: &mut Input<'_>, now: u32) -> Progress {
        let progress = self.poll_request(input, now);
        if let Progress::Submitted(ticket) = progress {
            self.pending(ticket).unwrap().finish();
        }
        progress
    }

    /// Queue a simulated erase or program without changing either image.
    pub fn poll_request(&mut self, input: &mut Input<'_>, now: u32) -> Progress {
        self.request(input, now, false)
    }

    /// Also submit the simulated marker program and erase for separate completion.
    pub fn poll_transaction(&mut self, input: &mut Input<'_>, now: u32) -> Progress {
        self.request(input, now, true)
    }

    fn request(&mut self, input: &mut Input<'_>, now: u32, markers: bool) -> Progress {
        let journal = &mut self.journal;
        let save = &mut self.save;
        let step = match *self.phase {
            Phase::Prepare | Phase::Copy => save.poll_input(input, now, &journal.primary),
            Phase::Stage => save.poll_input(input, now, &journal.staged),
            Phase::Validate(check) => {
                save.observe(input, now);
                match check.advance(&journal.staged) {
                    Ok(Some(next)) => {
                        *self.phase = Phase::Validate(next);
                        return Progress::More;
                    }
                    Ok(None) => (),
                    Err(error) => {
                        *self.phase = Phase::Fault(Failure::Image(error));
                        return Progress::Fault(Failure::Image(error));
                    }
                }
                if markers {
                    *self.phase = Phase::Mark {
                        publish: true,
                        since: now,
                    };
                    return Progress::Submitted(save.reserve_marker());
                }
                journal.marker = STAGED;
                *self.phase = Phase::Restore;
                return Progress::More;
            }
            Phase::Restore => {
                save.observe(input, now);
                *self.phase = Phase::Copy;
                save.copy_snapshot(now, &journal.primary)
            }
            Phase::Retire => {
                save.observe(input, now);
                if markers {
                    *self.phase = Phase::Mark {
                        publish: false,
                        since: now,
                    };
                    return Progress::Submitted(save.reserve_marker());
                }
                journal.marker = PRIMARY;
                *self.phase = Phase::Prepare;
                return Progress::More;
            }
            Phase::Mark { since, .. } => {
                save.observe(input, now);
                let elapsed = now.wrapping_sub(since);
                if elapsed < TIMEOUT_MS {
                    return Progress::Wait(TIMEOUT_MS - elapsed);
                }
                *self.phase = Phase::Fault(Failure::Timeout);
                return Progress::Fault(Failure::Timeout);
            }
            Phase::Fault(error) => return Progress::Fault(error),
        };
        let ticket = match step {
            Step::Idle => return Progress::Idle,
            Step::Wait(delay) => return Progress::Wait(delay),
            Step::ResetReady => return Progress::ResetReady,
            Step::Fault(reason) => return Progress::Fault(reason),
            Step::Progress => {
                if save.finished() {
                    *self.phase = match *self.phase {
                        Phase::Stage => Phase::Validate(Validation::Scalars(0)),
                        Phase::Copy => Phase::Retire,
                        phase => phase,
                    };
                }
                return Progress::More;
            }
            Step::Erase { ticket } => {
                if *self.phase == Phase::Prepare {
                    *self.phase = Phase::Stage;
                }
                ticket
            }
            Step::Program { ticket, .. } => ticket,
        };
        Progress::Submitted(ticket)
    }

    pub fn pending(&mut self, ticket: u64) -> Option<super::Pending<'_>> {
        if let Phase::Mark { publish, .. } = *self.phase {
            return (self.save.current_ticket() == ticket)
                .then(|| super::Pending::marker(&mut self.journal.marker, publish));
        }
        let step = self.save.active()?.pending(ticket)?;
        Some(super::Pending::new(self.journal.inactive(), step))
    }
}

impl Journal {
    fn inactive(&mut self) -> &mut [u8; super::SIZE] {
        if self.marker == PRIMARY {
            &mut self.staged
        } else {
            &mut self.primary
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus::image::{SIZE, journal::tests::fixture, restore, tests::send};

    #[test]
    fn metadata_delays_only_the_waiting_edit_and_explicit_flush_bypasses_it() {
        use crate::focus::image::BRIGHTNESS;
        let both = Metadata {
            connection: true,
            name: true,
        };
        let none = Metadata::default();
        for mode in 0..3 {
            let mut journal = Journal::factory();
            let mut runtime = Runtime::default();
            let (focus, mut controller) = runtime.open(&mut journal).unwrap();
            let base = u32::MAX - 1100;
            let t = |elapsed| base.wrapping_add(elapsed);
            send(focus, "led.brightness 42");
            assert_eq!(
                controller.poll(&mut Input::Live(focus), base),
                Progress::Wait(1001)
            );
            for _ in 0..512 {
                assert_eq!(
                    controller.poll(&mut Input::Live(focus), t(1001)),
                    Progress::More
                );
                if controller.staging() {
                    break;
                }
            }
            assert!(controller.staging());
            send(focus, "led.brightness 61");
            assert_eq!(controller.metadata_cycle(t(1002), both), none);
            for _ in 0..512 {
                match controller.poll(&mut Input::Live(focus), t(1002)) {
                    Progress::More => (),
                    Progress::Wait(1001) => break,
                    step => panic!("{step:?}"),
                }
            }
            assert!(!controller.journal().recovering());
            assert_eq!(controller.journal().selected()[BRIGHTNESS], 42);
            assert_eq!(controller.metadata_cycle(t(2200), none), none);
            assert_eq!(
                controller.poll(&mut Input::Live(focus), t(2200)),
                Progress::Wait(1001)
            );
            let save_at = match mode {
                0 => {
                    assert_eq!(controller.metadata_cycle(t(3002), none), none);
                    assert_eq!(controller.metadata_cycle(t(3003), none), both);
                    assert_eq!(controller.metadata_cycle(t(4003), none), none);
                    assert_eq!(
                        controller.poll(&mut Input::Live(focus), t(4003)),
                        Progress::Wait(1)
                    );
                    t(4004)
                }
                1 => {
                    controller.request_flush();
                    t(2200)
                }
                _ => {
                    controller.request_reset();
                    t(2200)
                }
            };
            assert!((0..512).any(
                |_| match controller.poll(&mut Input::Live(focus), save_at) {
                    Progress::More => false,
                    Progress::Idle if mode != 2 => true,
                    Progress::ResetReady if mode == 2 => true,
                    step => panic!("{step:?}"),
                }
            ));
            assert!(!controller.journal().recovering());
            assert_eq!(controller.journal().selected()[BRIGHTNESS], 61);
        }
    }

    #[test]
    fn retries_never_switch_to_a_damaged_destination() {
        let (old, new) = fixture();
        for restoring in [false, true] {
            for fail in 1..=3 {
                let mut journal = Journal::new(old).unwrap();
                if restoring {
                    journal.staged = new;
                    journal.marker = STAGED;
                }
                let mut session = Session::open(&mut journal).unwrap();
                if !restoring {
                    send(session.focus(), "led.brightness 17");
                }
                session.request_reset();
                let target = if restoring { Phase::Copy } else { Phase::Stage };
                let mut damaged = 0;
                let mut now = 0;
                let mut finished = false;
                for _ in 0..1024 {
                    let step = session.poll(now);
                    if session.phase == target
                        && damaged < fail
                        && session.journal.inactive()[1] == 1
                        && session.journal.inactive()[SIZE - 1] == old[SIZE - 1]
                    {
                        session.journal.inactive()[SIZE - 1] ^= 1;
                        damaged += 1;
                    }
                    if session.phase == target {
                        assert!(session.journal.selected() == if restoring { &new } else { &old });
                    }
                    match step {
                        Progress::More => (),
                        Progress::Wait(delay) => {
                            assert_eq!(delay, 50);
                            now += delay;
                        }
                        Progress::Fault(Failure::WriteMismatch) => {
                            assert_eq!(fail, 3);
                            assert_eq!(session.poll(now), step);
                            assert!(
                                session.journal.selected() == if restoring { &new } else { &old }
                            );
                            finished = true;
                            break;
                        }
                        Progress::ResetReady => {
                            assert!(fail < 3);
                            assert_eq!(session.journal.marker, PRIMARY);
                            assert_eq!(session.journal.primary[SIZE - 1], old[SIZE - 1]);
                            assert_eq!(
                                send(
                                    &mut restore(session.journal.selected()).unwrap(),
                                    "led.brightness"
                                ),
                                b"17 \r\n.\r\n"
                            );
                            finished = true;
                            break;
                        }
                        _ => panic!("unexpected step {step:?}"),
                    }
                }
                assert!(finished);
                assert_eq!(damaged, fail);
            }
        }
    }

    #[test]
    fn a_torn_staged_header_cannot_publish_or_release_reset() {
        let (old, _) = fixture();
        let mut journal = Journal::new(old).unwrap();
        let mut session = Session::open(&mut journal).unwrap();
        send(session.focus(), "led.brightness 47");
        session.request_reset();
        assert!((0..256).any(|_| {
            assert_eq!(session.poll(0), Progress::More);
            session.phase == Phase::Validate(Validation::Header)
        }));
        session.journal.staged[1] = 9;
        for now in [0, 5000] {
            assert_eq!(
                session.poll(now),
                Progress::Fault(Failure::Image(Error::Version(9)))
            );
            assert!(session.journal.selected() == &old);
        }
    }

    #[test]
    fn every_ble_publication_boundary_selects_a_whole_settings_image() {
        use crate::focus::image::{ble::Edit, save};
        let mut journal = Journal::factory();
        let original = *journal.selected();
        let mut first = original;
        ble::replay(&mut first).unwrap();
        ble::set_force(&mut first, true);
        let mut focus = restore(&first).unwrap();
        send(&mut focus, "led.brightness 43");
        save(&mut focus, &mut first).unwrap();
        let mut second = first;
        second[ble::CHANNEL] = 4;
        ble::set_force(&mut second, false);
        send(&mut focus, "led.brightness 91");
        save(&mut focus, &mut second).unwrap();
        let mut session = Session::open(&mut journal).unwrap();
        send(session.focus(), "led.brightness 43");
        session.split().1.edit_ble(Edit::Force(true), 0).unwrap();
        assert_eq!(session.poll(1000), Progress::Wait(1001));
        let mut queued = false;
        let mut published = 0;
        let mut previous = false;
        for _ in 0..1024 {
            let progress = session.poll(2001);
            let recovering = session.journal().recovering();
            if recovering && !previous {
                published += 1;
            }
            previous = recovering;
            let expected = [&original, &first, &second][published];
            assert!(session.journal().selected() == expected);
            if !queued && session.phase == Phase::Stage {
                queued = true;
                send(session.focus(), "led.brightness 91");
                let (_, mut ctrl) = session.split();
                ctrl.edit_ble(Edit::Force(false), 2001).unwrap();
                ctrl.edit_ble(Edit::Channel(4), 2001).unwrap();
                ctrl.request_flush();
            }
            match progress {
                Progress::More => (),
                Progress::Idle => {
                    assert_eq!(published, 2);
                    assert!(!recovering);
                    return;
                }
                step => panic!("{step:?}"),
            }
        }
        panic!("save did not finish");
    }
}
