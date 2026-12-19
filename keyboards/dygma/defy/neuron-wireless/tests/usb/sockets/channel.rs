use super::bursts::with_turns;
use dygma_neuron_wireless::connection::channel::{Operation::*, select};
use std::{
    cell::Cell,
    future::poll_fn,
    pin::pin,
    task::{Context, Poll, Waker},
};

#[test]
fn channel_change_keeps_both_sockets_and_focus_running_across_clock_wrap() {
    for (flush_ms, failure) in [(0, false), (400, false), (400, true)] {
        with_turns(|io, _, turn| {
            let start = u32::MAX - 400;
            let clock = Cell::new(start);
            let staged = Cell::new(2);
            let stored = Cell::new(2);
            let advertised = Cell::new(false);
            let delay = async |ms| {
                let from = clock.get();
                poll_fn(|_| {
                    if clock.get().wrapping_sub(from) >= ms {
                        Poll::Ready(())
                    } else {
                        Poll::Pending
                    }
                })
                .await
            };
            let mut job = pin!(select(10, 1, 2, false).run(
                [true, false, false, false, false],
                async |op| {
                    match op {
                        Wait(ms) => delay(u32::from(ms)).await,
                        Commit(channel) => staged.set(channel),
                        Flush => {
                            delay(flush_ms).await;
                            if failure {
                                return Err(());
                            }
                            stored.set(staged.get());
                        }
                        UpdateAddress => assert_eq!(stored.get(), 0),
                        Advertise { filtered } => {
                            assert!(filtered);
                            advertised.set(true);
                        }
                        _ => (),
                    }
                    Ok(())
                }
            ));
            io.limit_in(0x82, 1);
            io.send(1, b"macros.map\n");
            let mut reply = Vec::new();
            let end = if failure {
                200 + flush_ms
            } else {
                1000 + flush_ms
            };
            for elapsed in 0..=end {
                clock.set(start.wrapping_add(elapsed));
                let result = job.as_mut().poll(&mut Context::from_waker(Waker::noop()));
                assert_eq!(
                    result,
                    if elapsed < end {
                        Poll::Pending
                    } else if failure {
                        Poll::Ready(Err(()))
                    } else {
                        Poll::Ready(Ok(()))
                    }
                );
                assert_eq!(staged.get(), if elapsed < 200 { 2 } else { 0 });
                assert_eq!(
                    stored.get(),
                    if failure || elapsed < 200 + flush_ms {
                        2
                    } else {
                        0
                    }
                );
                assert_eq!(advertised.get(), !failure && elapsed == end);
                turn();
                if elapsed % 4 == 0
                    && let Some(packet) = io.recv(0x82)
                {
                    reply.extend(packet);
                }
            }
            let data = reply.strip_suffix(b"\r\n.\r\n").unwrap();
            assert_eq!(
                std::str::from_utf8(data)
                    .unwrap()
                    .split_ascii_whitespace()
                    .count(),
                2048
            );
            assert_eq!(io.recv(0x82), None);
        });
    }
}
