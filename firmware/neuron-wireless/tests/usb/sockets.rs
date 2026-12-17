use defy_core::wired::Port;
use embassy_futures::join::join;
use neuron_wireless::wired::{Bridge, Socket};
use std::{
    cell::{Cell, RefCell},
    future::poll_fn,
    pin::pin,
    task::{Context, Poll, Waker},
};

#[derive(Default)]
struct Half {
    armed: RefCell<Vec<u8>>,
    request: Cell<Option<Vec<u8>>>,
}

impl Socket for &Half {
    async fn exchange(&mut self, tx: &[u8], rx: &mut [u8]) -> Option<usize> {
        assert!(self.armed.replace(tx.to_vec()).is_empty());
        poll_fn(|_| {
            let Some(data) = self.request.take() else {
                return Poll::Pending;
            };
            self.armed.take();
            Poll::Ready(rx.get_mut(..data.len()).map(|buf| {
                buf.copy_from_slice(&data);
                data.len()
            }))
        })
        .await
    }
}

#[test]
fn concurrent_sockets_rearm_independently_after_short_and_overflowed_requests() {
    super::session(|io, events, usb| {
        let bridge = Bridge::new(events);
        let one = Half::default();
        let two = Half::default();
        let ms = Cell::new(u32::MAX - 500);
        let mut sockets = pin!(join(
            bridge.serve(Port::One, &one, || ms.get()),
            bridge.serve(Port::Two, &two, || ms.get()),
        ));
        let mut poll = || {
            assert!(
                sockets
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            );
        };
        let check = |a, b| {
            assert_eq!(*one.armed.borrow(), [2, a]);
            assert_eq!(*two.armed.borrow(), [2, b]);
        };
        poll();
        check(0x82, 0x82);
        one.request.set(Some(vec![2, 1]));
        poll();
        check(0x80, 0x82);
        ms.set(499);
        bridge.tick(ms.get(), [true; 2]);
        poll();
        check(0x80, 0x82);
        assert!(events.mouse(0, 1, 0, 0, 0));
        usb();
        assert_eq!(io.recv(0x83).unwrap()[0], 2);

        one.request.set(Some(vec![0, 0]));
        two.request.set(Some(vec![2, 1]));
        poll();
        check(0x82, 0x80);
        one.request.set(Some(vec![0; 131]));
        two.request.set(Some(vec![2]));
        poll();
        poll();
        check(0x81, 0x81);
        one.request.set(Some(vec![2, 1]));
        poll();
        check(0x80, 0x81);
    });
}
