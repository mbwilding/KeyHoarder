use super::{Io, session};
use config_client::{Client, Session, Transport};
use config_protocol::{Event, REPORT, Request, Response, Table};
use std::{io, time::Duration};

struct Bulk<'a> {
    io: &'a Io,
    poll: &'a mut dyn FnMut(),
}

impl Transport for Bulk<'_> {
    fn write(&mut self, frame: &[u8; REPORT]) -> io::Result<()> {
        (self.poll)();
        self.io.send(2, frame);
        (self.poll)();
        Ok(())
    }

    fn read(&mut self, _: Duration) -> io::Result<Option<[u8; REPORT]>> {
        (self.poll)();
        Ok(self.io.recv(0x83).map(|v| v.try_into().unwrap()))
    }
}

#[test]
fn bulk_configuration_and_events_leave_keyboard_hid_available() {
    session(|io, events, poll| {
        let mut client = Client::new(Bulk { io, poll });
        let device = client.describe().unwrap();
        let len = device.table_len(Table::Keys);
        let mut keys = client.read_table(Table::Keys, len).unwrap();
        keys[..2].copy_from_slice(&4u16.to_le_bytes());
        client.write_table(Table::Keys, &keys).unwrap();
        assert_eq!(client.read_table(Table::Keys, len).unwrap(), keys);
        client
            .call(&Request::WatchKeys { on: true }, |reply| {
                (reply == Response::Done).then_some(())
            })
            .unwrap();
        events.scan_rows([1, 0, 0, 0, 0], &mut || {});
        client.default_layer().unwrap();
        assert!(
            client
                .events
                .iter()
                .any(|e| matches!(e, Event::Keys(bits) if bits[0] == 1))
        );
        assert_eq!(io.recv(0x81).unwrap()[2], 16);
        assert_eq!(io.recv(0x82), None);
        super::query(io);
        poll();
        assert!(io.recv(0x82).is_some());
        events.scan_rows([0; 5], &mut || {});
        poll();
        assert_eq!(io.recv(0x81).unwrap()[2], 0);
        assert_eq!(io.recv(0x82), None);
        assert_eq!(io.recv(0x83), None);
    });
}

#[test]
fn a_partial_request_cannot_continue_on_another_interface() {
    session(|io, _, poll| {
        let mut session = Session::default();
        let (_, frames) = session
            .frames(&Request::WriteTable {
                table: Table::Keys,
                offset: 0,
                data: &[0; 100],
            })
            .unwrap();
        assert_eq!(frames.len(), 2);
        for (first, second) in [(1, 2), (2, 1)] {
            io.send(first, &frames[0]);
            poll();
            io.send(second, &frames[1]);
            poll();
            assert_eq!(io.recv(0x82), None);
            assert_eq!(io.recv(0x83), None);
        }
        let mut client = Client::new(Bulk { io, poll });
        assert!(client.describe().is_ok());
    });
}
