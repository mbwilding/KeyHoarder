//! HID over GATT delivery for a single encrypted host.
use super::{Events, Report};
use embassy_futures::select::{Either, select};
use hid_reports::OutputReport;
use hid_reports::bluetooth::Session;
pub use hid_reports::bluetooth::{Error, Input, Protocol};
pub mod gatt;

#[derive(Debug, PartialEq, Eq)]
pub enum Progress<E> {
    Idle,
    Skipped,
    Sent,
    Busy(E),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Subscription(Input, bool),
    Protocol(Protocol),
    Suspend(bool),
    Leds(Protocol, u8),
    PayloadLimit(usize),
    Credit,
}

#[derive(Clone, Copy, Debug)]
pub enum NotifyError {
    Busy,
    Closed,
}

pub struct Connection<'a> {
    events: &'a Events,
    session: Session,
    pending: Option<Report>,
}

pub struct Endpoint<'a>(&'a Events);

impl<'a> Endpoint<'a> {
    pub fn new(events: &'a mut Events) -> Self {
        Self(events)
    }

    pub fn reborrow(&mut self) -> Endpoint<'_> {
        Endpoint(self.0)
    }

    pub fn events(&self) -> &'a Events {
        self.0
    }

    pub fn encrypted(self) -> Connection<'a> {
        self.0.set_configured(true);
        Connection {
            events: self.0,
            session: Session::default(),
            pending: None,
        }
    }
}

impl<'a> Connection<'a> {
    /// Create only after encryption is established. Drop on disconnect or loss of encryption.
    pub fn encrypted(events: &'a mut Events) -> Self {
        Endpoint::new(events).encrypted()
    }

    pub fn events(&self) -> &'a Events {
        self.events
    }

    pub fn subscribe(&mut self, input: Input, on: bool) {
        if self.session.subscribed(input) == on {
            return;
        }
        self.session.subscribe(input, on);
        if self.events.online() && self.session.keyboard_input() == input {
            self.events.release();
        }
    }

    pub fn protocol(&mut self, protocol: Protocol) {
        let prior = self.session.keyboard_input();
        self.session.set_protocol(protocol);
        if prior != self.session.keyboard_input() && self.events.online() {
            self.events.release();
        }
    }

    pub fn suspend(&mut self, suspended: bool) {
        if self.events.suspended.replace(suspended) == suspended {
            return;
        }
        self.pending = None;
        self.session.suspend(suspended);
        if !suspended {
            self.events.enable_lighting();
        }
        self.events.transition();
    }

    pub fn leds(&self, protocol: Protocol, data: &[u8]) -> bool {
        let Some(OutputReport::Leds(bits)) = self.session.leds(protocol, data) else {
            return false;
        };
        self.events.leds.set(bits);
        true
    }

    pub fn service<E>(
        &mut self,
        payload_limit: usize,
        notify: impl FnOnce(Input, &[u8]) -> Result<(), E>,
    ) -> Result<Progress<E>, Error> {
        match embassy_futures::poll_once(self.notify_next(payload_limit, notify)) {
            core::task::Poll::Ready(progress) => progress,
            core::task::Poll::Pending => Ok(Progress::Idle),
        }
    }

    /// The cancellation safe event receiver must return None on disconnect or loss of encryption.
    pub async fn run(
        mut self,
        mut payload_limit: usize,
        mut receive: impl AsyncFnMut() -> Option<Event>,
        mut notify: impl FnMut(Input, &[u8]) -> Result<(), NotifyError>,
    ) -> Result<(), Error> {
        let mut credit = true;
        let mut required = 0;
        loop {
            let event = if credit && payload_limit >= required && self.events.online() {
                match select(receive(), self.notify_next(payload_limit, &mut notify)).await {
                    Either::First(event) => event,
                    Either::Second(result) => {
                        match result {
                            Ok(Progress::Busy(NotifyError::Closed)) => return Ok(()),
                            Ok(Progress::Busy(NotifyError::Busy)) => credit = false,
                            Err(Error::PayloadTooSmall(size)) => required = size,
                            Err(error) => return Err(error),
                            Ok(_) => (),
                        }
                        continue;
                    }
                }
            } else {
                receive().await
            };
            match event {
                None => return Ok(()),
                Some(Event::Credit) => credit = true,
                Some(Event::PayloadLimit(size)) => payload_limit = size,
                Some(Event::Leds(protocol, leds)) => {
                    self.leds(protocol, &[leds]);
                }
                Some(Event::Subscription(input, on)) => {
                    self.subscribe(input, on);
                    required = 0;
                }
                Some(Event::Protocol(protocol)) => {
                    self.protocol(protocol);
                    required = 0;
                }
                Some(Event::Suspend(on)) => {
                    self.suspend(on);
                    required = 0;
                }
            }
        }
    }

    /// Select against connection events. After Busy, wait for transmit credit.
    pub async fn notify_next<E>(
        &mut self,
        payload_limit: usize,
        notify: impl FnOnce(Input, &[u8]) -> Result<(), E>,
    ) -> Result<Progress<E>, Error> {
        if !self.events.online() {
            return Ok(Progress::Idle);
        }
        if self.events.invalidate_hid.signaled() {
            self.events.invalidate_hid.reset();
            self.pending = None;
        }
        if self.pending.is_none() {
            self.pending = Some(self.events.reports.receive().await);
        }
        let Some(report) = &self.pending else {
            return Ok(Progress::Idle);
        };
        let progress = match self.session.send(report.bytes(), payload_limit, notify)? {
            Some(Err(error)) => return Ok(Progress::Busy(error)),
            Some(Ok(())) => {
                #[cfg(feature = "hid-tracking")]
                self.events.accepted(report.bytes());
                Progress::Sent
            }
            None => Progress::Skipped,
        };
        self.pending = None;
        Ok(progress)
    }
}

impl Drop for Connection<'_> {
    fn drop(&mut self) {
        self.events.set_configured(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hid_reports::{KEYBOARD_REPORT_BYTES, KEYBOARD_REPORT_ID, SystemControl};
    use keyboard_engine::keyboard::Output;

    fn queue_keyboard(connection: &Connection<'_>, pressed: bool) {
        let mut report = [0; KEYBOARD_REPORT_BYTES];
        report[0] = KEYBOARD_REPORT_ID;
        report[2] = u8::from(pressed) << 4;
        connection.events().output(Output::Keyboard(report));
    }

    fn drain(connection: &mut Connection<'_>) {
        for _ in 0..16 {
            if connection.service(29, |_, _| Ok::<_, ()>(())).unwrap() == Progress::Idle {
                return;
            }
        }
        panic!("queue did not drain");
    }

    #[test]
    fn run_waits_for_mtu_and_credit_and_checks_disconnect_before_retry() {
        use core::{cell::Cell, pin::pin, task::Poll};
        use embassy_futures::poll_once;
        use embassy_sync::{blocking_mutex::raw::NoopRawMutex, channel::Channel};

        let mut events = Events::new();
        let mut connection = Connection::encrypted(&mut events);
        connection.subscribe(Input::Keyboard, true);
        drain(&mut connection);
        queue_keyboard(&connection, true);
        queue_keyboard(&connection, false);
        let producer = connection.events();
        let input = Channel::<NoopRawMutex, Option<Event>, 4>::new();
        let attempts = Cell::new(0);
        let mut task = pin!(connection.run(
            20,
            async || input.receive().await,
            |kind, data| {
                assert_eq!(kind, Input::Keyboard);
                let attempt = attempts.get();
                assert!(attempt < 3);
                assert_eq!(data[1], if attempt < 2 { 16 } else { 0 });
                attempts.set(attempt + 1);
                if attempt == 1 {
                    Ok(())
                } else {
                    Err(NotifyError::Busy)
                }
            }
        ));
        for event in [
            Event::PayloadLimit(28),
            Event::Credit,
            Event::Leds(Protocol::Report, 3),
        ] {
            input.try_send(Some(event)).unwrap();
            assert!(poll_once(task.as_mut()).is_pending());
            assert_eq!(attempts.get(), 0);
        }
        assert_eq!(producer.leds(), 3);
        input.try_send(Some(Event::PayloadLimit(29))).unwrap();
        for _ in 0..8 {
            assert!(poll_once(task.as_mut()).is_pending());
            assert_eq!(attempts.get(), 1);
        }
        input.try_send(Some(Event::Credit)).unwrap();
        assert!(poll_once(task.as_mut()).is_pending());
        assert_eq!(attempts.get(), 3);
        input.try_send(Some(Event::Credit)).unwrap();
        input.try_send(None).unwrap();
        assert_eq!(poll_once(task.as_mut()), Poll::Ready(Ok(())));
        assert_eq!(attempts.get(), 3);
        assert!(!producer.online());
        assert_eq!(producer.leds(), 0);
    }

    #[test]
    fn boot_switch_unblocks_a_short_payload_and_a_closed_sender_ends_the_session() {
        use core::{pin::pin, task::Poll};
        use embassy_futures::poll_once;
        use embassy_sync::{blocking_mutex::raw::NoopRawMutex, channel::Channel};

        let mut events = Events::new();
        let mut connection = Connection::encrypted(&mut events);
        connection.subscribe(Input::Keyboard, true);
        connection.subscribe(Input::BootKeyboard, true);
        drain(&mut connection);
        queue_keyboard(&connection, true);
        let input = Channel::<NoopRawMutex, Option<Event>, 1>::new();
        let mut sent = 0;
        {
            let mut task = pin!(connection.run(
                8,
                async || input.receive().await,
                |kind, data| {
                    assert_eq!(kind, Input::BootKeyboard);
                    assert_eq!(data, [0; 8]);
                    sent += 1;
                    Err(NotifyError::Closed)
                },
            ));
            assert!(poll_once(task.as_mut()).is_pending());
            input
                .try_send(Some(Event::Protocol(Protocol::Boot)))
                .unwrap();
            assert_eq!(poll_once(task.as_mut()), Poll::Ready(Ok(())));
        }
        assert_eq!(sent, 1);
        assert!(!events.online());
    }

    #[test]
    fn an_idle_wait_can_be_cancelled_and_invalidation_discards_the_pending_press() {
        let mut events = Events::new();
        let mut connection = Connection::encrypted(&mut events);
        connection.subscribe(Input::Keyboard, true);
        drain(&mut connection);
        assert!(
            embassy_futures::poll_once(connection.notify_next::<()>(29, |_, _| unreachable!()))
                .is_pending()
        );
        queue_keyboard(&connection, true);
        assert_eq!(
            connection.service(29, |_, _| Err(())),
            Ok(Progress::Busy(()))
        );
        connection.events().release();
        assert_eq!(
            connection.service(29, |_, keys| {
                assert_eq!(keys, &[0; 29]);
                Ok::<_, ()>(())
            }),
            Ok(Progress::Sent)
        );
    }

    #[test]
    fn a_busy_host_gets_the_press_then_release_without_duplicates() {
        let mut events = Events::new();
        let mut connection = Connection::encrypted(&mut events);
        connection.subscribe(Input::Keyboard, true);
        drain(&mut connection);
        queue_keyboard(&connection, true);
        assert_eq!(
            connection.service::<()>(20, |_, _| unreachable!()),
            Err(Error::PayloadTooSmall(29))
        );
        assert_eq!(connection.service(29, |_, _| Err(7)), Ok(Progress::Busy(7)));
        queue_keyboard(&connection, false);
        for bits in [16, 0] {
            assert_eq!(
                connection.service(29, |input, bytes| {
                    assert_eq!(input, Input::Keyboard);
                    assert_eq!(bytes.len(), 29);
                    assert_eq!(bytes[1], bits);
                    Ok::<_, ()>(())
                }),
                Ok(Progress::Sent)
            );
        }
        assert_eq!(
            connection.service::<()>(29, |_, _| unreachable!()),
            Ok(Progress::Idle)
        );
    }

    #[test]
    fn disconnect_isolates_subscriptions_leds_and_pending_keys() {
        let mut events = Events::new();
        {
            let mut connection = Connection::encrypted(&mut events);
            connection.subscribe(Input::Keyboard, true);
            drain(&mut connection);
            assert!(connection.leds(Protocol::Report, &[3]));
            assert_eq!(connection.events().leds(), 3);
            queue_keyboard(&connection, true);
            assert_eq!(
                connection.service(29, |_, _| Err(())),
                Ok(Progress::Busy(()))
            );
        }
        assert!(!events.online());
        assert_eq!(events.leds(), 0);
        let mut next = Connection::encrypted(&mut events);
        assert_eq!(
            next.service::<()>(29, |_, _| unreachable!()),
            Ok(Progress::Skipped)
        );
        next.subscribe(Input::Keyboard, true);
        assert_eq!(
            next.service(29, |_, bytes| {
                assert_eq!(bytes, &[0; 29]);
                Ok::<_, ()>(())
            }),
            Ok(Progress::Sent)
        );
        drain(&mut next);
    }

    #[test]
    fn protocol_change_and_suspend_cancel_blocked_reports() {
        let mut events = Events::new();
        let mut connection = Connection::encrypted(&mut events);
        connection.subscribe(Input::Keyboard, true);
        connection.subscribe(Input::BootKeyboard, true);
        drain(&mut connection);
        queue_keyboard(&connection, true);
        assert_eq!(
            connection.service(29, |_, _| Err(())),
            Ok(Progress::Busy(()))
        );
        connection.protocol(Protocol::Boot);
        assert!(!connection.leds(Protocol::Report, &[1]));
        assert!(connection.leds(Protocol::Boot, &[1]));
        for _ in 0..2 {
            assert_eq!(
                connection.service(8, |input, bytes| {
                    assert_eq!(input, Input::BootKeyboard);
                    assert_eq!(bytes, &[0; 8]);
                    Ok::<_, ()>(())
                }),
                Ok(Progress::Sent)
            );
            drain(&mut connection);
            queue_keyboard(&connection, true);
            assert_eq!(
                connection.service(8, |_, _| Err(())),
                Ok(Progress::Busy(()))
            );
            connection.suspend(true);
            assert_eq!(
                connection.service::<()>(8, |_, _| unreachable!()),
                Ok(Progress::Idle)
            );
            connection.suspend(false);
        }
    }

    #[test]
    fn the_engine_delivers_keyboard_mouse_and_system_reports() {
        let mut events = Events::new();
        let mut map = [0; keyboard_engine::geometry::KEYS];
        map[0] = 4;
        events.keyboard.borrow_mut().configure_keymap(&map);
        let mut connection = Connection::encrypted(&mut events);
        for input in [Input::Keyboard, Input::Mouse, Input::System] {
            connection.subscribe(input, true);
        }
        drain(&mut connection);
        let mut rows = [0; keyboard_engine::geometry::ROWS];
        for pressed in [true, false] {
            rows[0] = u16::from(pressed);
            connection.events().scan_rows(rows, &mut || {});
        }
        assert!(connection.events().mouse(1, 5, -3, 0, 0));
        assert!(connection.events().system(SystemControl::Sleep));
        for (expected, value) in [
            (Input::Keyboard, 16),
            (Input::Keyboard, 0),
            (Input::Mouse, 1),
            (Input::System, 2),
        ] {
            assert_eq!(
                connection.service(29, |input, bytes| {
                    assert_eq!(input, expected);
                    assert_eq!(bytes[usize::from(input == Input::Keyboard)], value);
                    Ok::<_, ()>(())
                }),
                Ok(Progress::Sent)
            );
        }
    }
}

#[cfg(any(not(target_os = "none"), feature = "ble-config"))]
pub mod configuration;
