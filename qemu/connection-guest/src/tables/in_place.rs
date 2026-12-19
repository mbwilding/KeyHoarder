use super::*;
use header::USED;
use image::{
    journal::{Journal, Progress, Runtime},
    writer::{Completion, Input, Step, WriterStorage},
};

type Pages = [u8; image::SIZE];
const PAGE: usize = 4096;
const WORD: usize = 4;
const COPY: usize = image::SIZE / PAGE + image::SIZE / WORD;

#[derive(Debug, Default, PartialEq, Eq)]
struct Cuts {
    partial: usize,
    strict: usize,
    repaired: usize,
    recovered_used: usize,
    lost_tail: usize,
}

impl Cuts {
    #[inline(never)]
    fn record(&mut self, data: &Pages, old: &Pages, new: &Pages) {
        if data == old || data == new {
            return;
        }
        self.partial += 1;
        if image::restore(data).is_ok() {
            self.strict += 1;
            assert!(data[..USED] == new[..USED]);
        }
        let mut sealed = *data;
        image::seal(&mut sealed).unwrap();
        if let Ok(boot) = image::boot::replay(&sealed) {
            self.repaired += 1;
            self.recovered_used += usize::from(boot.buffer[..USED] == new[..USED]);
            self.lost_tail +=
                usize::from(boot.buffer[image::SIZE - WORD..] != new[image::SIZE - WORD..]);
        }
    }
}

#[inline(never)]
fn stock(old: &Pages, new: &Pages) {
    let mut pages = *old;
    let mut cuts = Cuts::default();
    for start in (0..image::SIZE).step_by(PAGE) {
        pages[start..start + PAGE].fill(255);
        cuts.record(&pages, old, new);
    }
    for start in (0..image::SIZE).step_by(WORD) {
        pages[start..start + WORD].copy_from_slice(&new[start..start + WORD]);
        cuts.record(&pages, old, new);
    }
    assert_eq!(&pages, new);
    assert_eq!(
        cuts,
        Cuts {
            partial: COPY - 1,
            strict: (image::SIZE - USED) / WORD,
            repaired: 2047,
            recovered_used: 334,
            lost_tail: 2046,
        }
    );
}

#[inline(never)]
fn direct(old: &Pages, new: &Pages) -> Cuts {
    let mut pages = *old;
    let mut storage = WriterStorage::default();
    let (focus, save) = storage.open(&pages).unwrap();
    volume::upload(focus, |focus| {
        assert!(matches!(
            save.poll(focus, 1, &pages),
            Step::Idle | Step::Wait(1001)
        ))
    });
    assert!(matches!(save.poll(focus, 1001, &pages), Step::Wait(1)));
    let mut cuts = Cuts::default();
    let mut units = 0;
    let mut requests = 0;
    for _ in 0..512 {
        let id = match save.poll(focus, 1002, &pages) {
            Step::Idle => break,
            Step::Progress => continue,
            Step::Erase { ticket } => {
                for start in (0..image::SIZE).step_by(PAGE) {
                    pages[start..start + PAGE].fill(255);
                    cuts.record(&pages, old, new);
                    units += 1;
                }
                ticket
            }
            Step::Program {
                ticket,
                offset,
                bytes,
            } => {
                for (i, word) in bytes.as_chunks::<WORD>().0.iter().enumerate() {
                    let start = offset + i * WORD;
                    assert_eq!(
                        start,
                        if units == COPY - 1 {
                            0
                        } else {
                            (units - 1) * WORD
                        }
                    );
                    assert_eq!(pages[start..start + WORD], [255; WORD]);
                    pages[start..start + WORD].copy_from_slice(word);
                    cuts.record(&pages, old, new);
                    units += 1;
                }
                ticket
            }
            _ => fail(b"direct save\0"),
        };
        requests += 1;
        assert!(save.complete(1002, id, Completion::Success));
    }
    assert!(matches!(save.poll(focus, 1002, &pages), Step::Idle));
    assert_eq!((units, requests), (COPY, 34));
    assert_eq!(&pages, new);
    assert_eq!(
        cuts,
        Cuts {
            partial: COPY - 1,
            strict: 0,
            repaired: 2047,
            recovered_used: 0,
            lost_tail: 2045,
        }
    );
    load(&pages);
    volume::readback(&mut image::restore(&pages).unwrap());
    cuts
}

#[inline(never)]
fn journal(old: &Pages, new: &Pages) -> Cuts {
    let mut journal = Journal::new(*old).unwrap();
    let mut runtime = Runtime::default();
    let (focus, mut controller) = runtime.open(&mut journal).unwrap();
    volume::upload(focus, |focus| {
        assert!(matches!(
            controller.poll_transaction(&mut Input::Live(focus), 1),
            Progress::Idle | Progress::Wait(1001)
        ))
    });
    assert_eq!(
        controller.poll_transaction(&mut Input::Live(focus), 1001),
        Progress::Wait(1)
    );
    let mut units = 0;
    let mut requests = 0;
    let mut cuts = Cuts::default();
    for _ in 0..1024 {
        let ticket = match controller.poll_transaction(&mut Input::Live(focus), 1002) {
            Progress::Idle => break,
            Progress::More => continue,
            Progress::Submitted(id) => id,
            _ => fail(b"journal save\0"),
        };
        requests += 1;
        for unit in 0..controller.pending(ticket).unwrap().units() {
            assert!(controller.pending(ticket).unwrap().apply(unit..unit + 1));
            units += 1;
            let state = controller.journal();
            assert_eq!(state.selected(), if units <= COPY { old } else { new });
            if units <= COPY + 1 {
                assert_eq!(state.primary(), old);
            } else if units > 2 * COPY {
                assert_eq!(state.primary(), new);
            }
            cuts.record(state.primary(), old, new);
        }
        assert!(controller.complete(1002, ticket, Completion::Success));
    }
    assert_eq!(
        controller.poll_transaction(&mut Input::Live(focus), 1002),
        Progress::Idle
    );
    assert_eq!((units, requests), (2 * (COPY + 1), 70));
    assert!(!controller.journal().recovering());
    cuts
}

pub(super) fn exercise(old: &Pages, new: &Pages) {
    stock(old, new);
    let in_place = direct(old, new);
    assert_eq!(journal(old, new), in_place);
    print(b"seal compared 2049 partial images and 4102 journal boundaries\n\0");
}
