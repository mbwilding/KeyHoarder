use super::{get, put};
use embassy_nrf::pac::clock::{Clock, vals::Lfclksrc};
#[path = "../../../../../../tools/xtask/patches/embassy-nrf-clock/selector.rs"]
mod selector;
use selector::*;

const CLOCK: usize = 0x20006000;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Case {
    Cold,
    Rc,
    Crystal,
    Pending,
    TemporaryRc,
    Watchdog,
    Shared,
    Synth,
    NeverRunning,
    StillRunning,
    StillRequested,
    MissingEvent,
    WrongCopy,
    WrongSource,
    Lost,
    LastPoll,
    Late,
}

fn simulate(case: Case) -> Result<Clock, Fault> {
    use Case::*;
    let clock = unsafe { Clock::from_ptr(CLOCK as *mut ()) };
    let requested = u32::from(case != Cold);
    let source = match case {
        Rc => 0,
        Synth => 2,
        _ => 1,
    };
    let running = match case {
        Cold | Pending | NeverRunning => 0,
        TemporaryRc => RUNNING,
        _ => RUNNING | source,
    };
    for (offset, value) in [
        (8, 0),
        (12, 0),
        (0x308, 0),
        (0x104, 1),
        (0x414, requested),
        (0x418, running),
        (0x41c, source),
        (0x518, source),
    ] {
        put(CLOCK + offset, value);
    }
    let result = prepare(
        clock,
        case == Watchdog,
        case != Shared,
        |phase, n| match phase {
            Fault::Pending => {
                assert_eq!(get(CLOCK + 12), 0);
                if n == 2 && case != NeverRunning {
                    put(CLOCK + 0x418, RUNNING | 1);
                }
            }
            Fault::Stop => {
                assert_eq!(get(CLOCK + 12), 1);
                assert_eq!(get(CLOCK + 8), 0);
                assert_eq!(get(CLOCK + 0x518), 1);
                if n == 1 && case != StillRunning {
                    put(CLOCK + 0x418, 0);
                }
                if n == 2 && case != StillRequested {
                    put(CLOCK + 0x414, 0);
                }
            }
            Fault::Start => {
                assert_eq!(get(CLOCK + 8), 1);
                assert_eq!(get(CLOCK + 0x518), 0);
                if n == 0 {
                    assert_eq!(get(CLOCK + 0x104), 0);
                    assert_eq!(get(CLOCK + 0x414), 0);
                    assert_eq!(get(CLOCK + 0x418), 0);
                    put(CLOCK + 0x414, 1);
                    put(CLOCK + 0x41c, u32::from(case == WrongCopy));
                }
                let at = match case {
                    LastPoll => LIMIT - 1,
                    Late => LIMIT,
                    _ => 3,
                };
                if n == at {
                    put(CLOCK + 0x418, RUNNING | u32::from(case == WrongSource));
                    if case != MissingEvent {
                        put(CLOCK + 0x104, 1);
                    }
                }
            }
            Fault::Lost if case == Lost => put(CLOCK + 0x418, 0),
            Fault::Lost => (),
            _ => unreachable!(),
        },
    );
    if matches!(case, Watchdog | Shared) {
        assert_eq!(get(CLOCK + 0x308), 0);
    }
    if matches!(case, Cold | Rc | Watchdog | Shared | Synth | NeverRunning) {
        assert_eq!(get(CLOCK + 12), 0);
    }
    if matches!(
        case,
        Rc | Watchdog | Shared | Synth | NeverRunning | StillRunning | StillRequested
    ) {
        assert_eq!(get(CLOCK + 8), 0);
    }
    result.map(|()| clock)
}

pub(super) fn force(case: Case) -> bool {
    rc_ready(simulate(case).unwrap())
}

pub(super) fn controls() {
    use Case::*;
    for (case, fault) in [
        (Watchdog, Fault::Owner),
        (Shared, Fault::Owner),
        (Synth, Fault::Source),
        (NeverRunning, Fault::Pending),
        (StillRunning, Fault::Stop),
        (StillRequested, Fault::Stop),
        (MissingEvent, Fault::Start),
        (WrongCopy, Fault::Start),
        (WrongSource, Fault::Start),
        (Lost, Fault::Lost),
        (Late, Fault::Start),
    ] {
        assert_eq!(simulate(case).err(), Some(fault));
    }
    assert!(force(LastPoll));
}
