// Appended to the private USB module for QEMU only.
static DELAYED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Defer the pair on each fresh Superkey upload packet.
pub fn schedule_pair(superkey: bool, step: usize, skip: usize) {
    let fresh = superkey && (skip..skip + 146).contains(&step) && (step - skip) % 2 == 0;
    assert!(!DELAYED.swap(fresh, Ordering::Relaxed));
}

/// Leave the normal injection marker in place on delayed turns.
pub fn delayed_pair() -> bool {
    DELAYED.load(Ordering::Relaxed)
}

#[inline(never)]
fn dma_poll() {
    core::hint::black_box(41);
}

#[inline(never)]
fn dma_done() {
    core::hint::black_box(42);
}

fn wait_step(r: pac::usbd::Usbd, i: usize, count: usize) {
    use crate::interrupt::InterruptExt;
    assert!(delayed_pair());
    dma_poll();
    let reverse = core::hint::black_box(env!("FIRST_SOCKET") == "2");
    let end = core::hint::black_box(if env!("DMA_POLLS") == "8" { 8 } else { 64 });
    match count {
        1 | 5 => {
            if (count == 1) ^ reverse {
                interrupt::TWISPI1.pend();
            } else {
                interrupt::GPIOTE.pend();
            }
        }
        n if n == end => {
            DELAYED.store(false, Ordering::Relaxed);
            r.events_endepout(i).write_value(1);
            dma_done();
        }
        _ => assert!(count < end),
    }
}
