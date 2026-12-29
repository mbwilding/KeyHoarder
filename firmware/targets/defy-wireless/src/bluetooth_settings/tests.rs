extern crate std;
use super::*;
use crate::bluetooth::configuration::Channel;
use config_client::{Client, Transport};
use config_protocol::{BLE_REPORT, MAX_CHUNK, REPORT, SaveState as Reply, Table};
use embassy_futures::block_on;
use embedded_storage_async::nor_flash::{ErrorType, NorFlashErrorKind as Error, ReadNorFlash};
use std::{collections::VecDeque, io, time::Duration};

struct Flash {
    bytes: [u8; 2 * SLOT_SIZE as usize],
    fail: bool,
}
impl ErrorType for Flash {
    type Error = Error;
}
impl ReadNorFlash for Flash {
    const READ_SIZE: usize = 1;
    fn capacity(&self) -> usize {
        SETTINGS_START as usize + self.bytes.len()
    }
    async fn read(&mut self, at: u32, data: &mut [u8]) -> Result<(), Error> {
        let start = (at - SETTINGS_START) as usize;
        data.copy_from_slice(&self.bytes[start..start + data.len()]);
        Ok(())
    }
}
impl NorFlash for Flash {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = 4096;
    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Error> {
        self.bytes[(from - SETTINGS_START) as usize..(to - SETTINGS_START) as usize].fill(255);
        Ok(())
    }
    async fn write(&mut self, at: u32, data: &[u8]) -> Result<(), Error> {
        let start = (at - SETTINGS_START) as usize;
        assert!(data.len() <= 256);
        self.bytes[start..start + data.len()].copy_from_slice(data);
        if self.fail {
            return Err(Error::Other);
        }
        Ok(())
    }
}

struct Peer<'a> {
    channel: Channel<'a>,
    settings: Configuration,
    storage: Storage<&'a mut Flash>,
    inbox: VecDeque<[u8; REPORT]>,
}
impl Transport for Peer<'_> {
    fn bluetooth(&self) -> bool {
        true
    }
    fn write(&mut self, frame: &[u8; REPORT]) -> io::Result<()> {
        let reply = block_on(self.channel.receive(
            &frame[..BLE_REPORT],
            &mut self.settings,
            &mut self.storage,
        ))
        .unwrap();
        if let Some(reply) = reply {
            for bytes in reply.reports() {
                let mut packet = [0; REPORT];
                packet[..BLE_REPORT].copy_from_slice(&bytes);
                self.inbox.push_back(packet);
            }
        }
        Ok(())
    }
    fn read(&mut self, _: Duration) -> io::Result<Option<[u8; REPORT]>> {
        Ok(self.inbox.pop_front())
    }
}

#[test]
fn bluetooth_save_survives_reconnection_and_failed_replacement() {
    let mut flash = Flash {
        bytes: [255; 2 * SLOT_SIZE as usize],
        fail: false,
    };
    let mut record = [0; MAX_RECORD];
    let len = Configuration::new()
        .model()
        .encode_record(&mut record)
        .unwrap();
    block_on(settings_store::save(
        &mut flash,
        LAYOUT,
        None,
        &record[..len],
    ))
    .unwrap();
    let before = flash.bytes;
    {
        let mut settings = Configuration::new();
        let storage = block_on(Storage::load_for(&mut flash, &mut settings, true)).unwrap();
        let events = crate::Events::new();
        let mut client = Client::new(Peer {
            channel: Channel::authenticated(&events),
            settings,
            storage,
            inbox: VecDeque::new(),
        });
        assert_eq!(client.save_status().unwrap(), Reply::Disabled);
        let model = config_client::model::read_model(&mut client).unwrap();
        assert_eq!(config_client::model::record(&model).unwrap(), record[..len]);
        client.write_layer_name(0, "Temporary").unwrap();
        assert_eq!(client.save().unwrap(), Reply::Disabled);
    }
    assert_eq!(flash.bytes, before);

    for round in 0..3 {
        flash.fail = round == 1;
        let mut settings = Configuration::new();
        let storage = block_on(Storage::load_for(&mut flash, &mut settings, false)).unwrap();
        let events = crate::Events::new();
        let mut client = Client::new(Peer {
            channel: Channel::authenticated(&events),
            settings,
            storage,
            inbox: VecDeque::new(),
        });
        assert_eq!(client.describe().unwrap().model, "defy");
        assert_eq!(client.save_status().unwrap(), Reply::Loaded);
        let loaded = config_client::model::read_model(&mut client).unwrap();
        if round == 0 {
            assert_eq!(
                config_client::model::record(&loaded).unwrap(),
                record[..len]
            );
        }
        if round > 0 {
            assert_eq!(client.layer_name(0).unwrap(), "Bluetooth");
            assert_eq!(
                client.read_table(Table::Keys, MAX_CHUNK).unwrap(),
                [4; MAX_CHUNK]
            );
        }
        if round == 2 {
            break;
        }
        client
            .write_layer_name(0, if round == 0 { "Bluetooth" } else { "Lost" })
            .unwrap();
        client.write_table(Table::Keys, &[4; MAX_CHUNK]).unwrap();
        let expected = if round == 0 {
            Reply::Saved
        } else {
            Reply::Failed
        };
        assert_eq!(client.save().unwrap(), expected);
        assert_eq!(client.save_status().unwrap(), expected);
    }
}

#[test]
fn s140_soc_events_exclude_clock_and_power_warnings() {
    assert_eq!(flash_result(0), None);
    assert_eq!(flash_result(1), None);
    assert_eq!(flash_result(2), Some(true));
    assert_eq!(flash_result(3), Some(false));
    assert_eq!(flash_result(4), None);
}
