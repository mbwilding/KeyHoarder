use super::{
    Clock, Completion, Edit, Failure, Journal, REQUESTS_PER_COPY, ble, live, settle,
    verify_brightness,
};
use dygma_neuron_wireless::connection::channel::{Operation::*, select};
use std::{
    cell::Cell,
    future::poll_fn,
    pin::pin,
    task::{Context, Poll, Waker},
};

async fn wait_for_save(clock: &Clock) -> Result<(), Failure> {
    clock.idle.set(false);
    clock.flush.set(true);
    poll_fn(|_| {
        if let Some(failure) = clock.fault.get() {
            Poll::Ready(Err(failure))
        } else if clock.idle.get() {
            Poll::Ready(Ok(()))
        } else {
            Poll::Pending
        }
    })
    .await
}

#[test]
fn switching_waits_for_both_copies_and_stops_on_lost_callbacks() {
    let mut pages = *Journal::factory().selected();
    ble::replay(&mut pages).unwrap();
    ble::reconcile(&mut pages, &[10, 11]);
    let state = ble::replay(&mut pages).unwrap();
    for callback in [
        Some(Completion::Success),
        Some(Completion::Failed),
        Some(Completion::Rejected),
        None,
    ] {
        let timeout = callback.is_none();
        let mut min = u32::MAX;
        let mut max = 0;
        for ticket in 1..=2 * REQUESTS_PER_COPY {
            let mut journal = Journal::new(pages).unwrap();
            live(&mut journal, |io, clock, turn| {
                let start = u32::MAX - 500;
                clock.now.set(start);
                clock.hold.set(Some(ticket));
                crate::request(io, &mut || settle(turn), "led.brightness 44\n");
                io.limit_in(0x82, 1);
                io.send(1, b"macros.map\n");
                let mut reply = Vec::new();
                let mut held = None;
                let address = Cell::new(None);
                let advertised = Cell::new(false);
                let mut switch = pin!(select(11, 1, state.channel, false).run(
                    state.referenced,
                    async |op| {
                        match op {
                            Wait(ms) => {
                                let from = clock.now.get();
                                poll_fn(|_| {
                                    if clock.now.get().wrapping_sub(from) >= u32::from(ms) {
                                        Poll::Ready(())
                                    } else {
                                        Poll::Pending
                                    }
                                })
                                .await
                            }
                            Commit(channel) => clock.edit.set(Some(Edit::Channel(channel))),
                            Flush => wait_for_save(clock).await?,
                            UpdateAddress => {
                                let retried = if matches!(
                                    callback,
                                    Some(Completion::Failed | Completion::Rejected)
                                ) {
                                    (ticket - 1) % REQUESTS_PER_COPY + 1
                                } else {
                                    0
                                };
                                assert_eq!(clock.submitted.get(), 2 * REQUESTS_PER_COPY + retried);
                                assert!(!clock.recovering.get());
                                address.set(Some(clock.now.get()));
                            }
                            Advertise { filtered } => {
                                assert!(filtered);
                                assert_eq!(
                                    clock.now.get().wrapping_sub(address.get().unwrap()),
                                    800
                                );
                                advertised.set(true);
                            }
                            _ => (),
                        }
                        Ok::<(), Failure>(())
                    }
                ));
                let mut done = false;
                for elapsed in 0..2500 {
                    clock.now.set(start.wrapping_add(elapsed));
                    if held == Some(elapsed.wrapping_sub(499)) {
                        clock.completed.set(callback);
                    }
                    let result = switch
                        .as_mut()
                        .poll(&mut Context::from_waker(Waker::noop()));
                    if let Poll::Ready(status) = result {
                        if timeout {
                            assert_eq!(status, Err(Failure::Timeout));
                            assert!(address.get().is_none());
                            assert!(!advertised.get());
                            assert_eq!(elapsed, held.unwrap() + 501);
                            clock.completed.set(Some(Completion::Success));
                            turn();
                            assert_eq!(clock.accepted.get(), Some(false));
                        } else {
                            assert_eq!(status, Ok(()));
                            assert_eq!(clock.accepted.get(), Some(true));
                            assert!(advertised.get());
                        }
                        min = min.min(elapsed);
                        max = max.max(elapsed);
                        done = true;
                        break;
                    }
                    turn();
                    if clock.pending.get() == Some(ticket) {
                        held.get_or_insert(elapsed);
                    }
                    if elapsed % 5 == 0
                        && let Some(chunk) = io.recv(0x82)
                    {
                        reply.extend(chunk);
                    }
                }
                assert!(done);
                let body = reply.strip_suffix(b"\r\n.\r\n").unwrap();
                assert_eq!(
                    std::str::from_utf8(body)
                        .unwrap()
                        .split_ascii_whitespace()
                        .count(),
                    2048
                );
            });
            let published = !timeout || ticket > REQUESTS_PER_COPY;
            let mut selected = *journal.selected();
            assert_eq!(
                ble::replay(&mut selected).unwrap().channel,
                u8::from(published)
            );
            verify_brightness(&mut journal, if published { b"44 " } else { b"255 " });
        }
        let expected = match callback {
            Some(Completion::Success) => (1846, 1846),
            Some(Completion::Failed | Completion::Rejected) => (1898, 1995),
            None => (773, 1014),
        };
        assert_eq!((min, max), expected);
    }
}
