use super::{Clock, Lfclksrc};
pub(super) const RUNNING: u32 = 1 << 16;
pub(super) const LIMIT: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fault {
    Owner,
    Source,
    Pending,
    Stop,
    Start,
    Lost,
}

pub(super) fn rc_ready(clock: Clock) -> bool {
    clock.lfclkstat().read().0 == RUNNING
        && clock.lfclkrun().read().status()
        && clock.lfclksrccopy().read().0 == 0
        && clock.lfclksrc().read().0 == 0
}

pub(super) fn prepare(
    clock: Clock,
    watchdog: bool,
    exclusive: bool,
    mut step: impl FnMut(Fault, usize),
) -> Result<(), Fault> {
    if watchdog || !exclusive {
        return Err(Fault::Owner);
    }
    let mut wait = |phase, ready: fn(Clock) -> bool| {
        for n in 0..LIMIT {
            step(phase, n);
            if ready(clock) {
                return Ok(());
            }
        }
        Err(phase)
    };
    clock.intenclr().write(|w| w.set_lfclkstarted(true));
    if clock.lfclkrun().read().status() && !clock.lfclkstat().read().state() {
        wait(Fault::Pending, |c| c.lfclkstat().read().state())?;
    }
    if clock.lfclkstat().read().state() {
        if rc_ready(clock) {
            return Ok(());
        }
        if clock.lfclkstat().read().0 > RUNNING + 1
            || clock.lfclksrccopy().read().0 > 1
            || clock.lfclksrc().read().0 > 1
        {
            return Err(Fault::Source);
        }
        clock.events_lfclkstarted().write_value(0);
        clock.tasks_lfclkstop().write_value(1);
        wait(Fault::Stop, |c| {
            !c.lfclkstat().read().state() && !c.lfclkrun().read().status()
        })?;
    }
    clock.lfclksrc().write(|w| w.set_src(Lfclksrc::Rc));
    clock.events_lfclkstarted().write_value(0);
    clock.tasks_lfclkstart().write_value(1);
    wait(Fault::Start, |c| {
        c.events_lfclkstarted().read() == 1 && rc_ready(c)
    })?;
    step(Fault::Lost, 0);
    rc_ready(clock).then_some(()).ok_or(Fault::Lost)
}
