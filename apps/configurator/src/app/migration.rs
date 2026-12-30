use crate::device::sim::Sim;
use config_protocol::{self as protocol, MAX_MESSAGE, Request, Response, SaveState};
use embassy_futures::block_on;
use firmware_installer::{
    dygma::Backup,
    restore::{Pending, Phase, restore},
};
use keyboard_settings::Model;

fn target() -> firmware_installer::Target {
    firmware_installer::targets()
        .find(|t| t.keyboard.model == "defy")
        .unwrap()
}

const ID: [u32; 2] = [0x12345678, 0xabcdef01];

#[derive(Default)]
struct Keyboard {
    sim: Sim,
    writes: usize,
    wrong_id: bool,
    fail_save: bool,
    bad_read_after: Option<usize>,
}

impl Keyboard {
    fn run(&mut self, pending: &Pending) -> Result<(), String> {
        block_on(restore(pending, async |message, timeout| {
            let req = protocol::decode::<Request>(&message).unwrap();
            let bytes = self.sim.exchange(&message)?;
            let mut buf = [0; MAX_MESSAGE];
            let response = match req {
                Request::Describe => {
                    let Some(Response::Description(mut d)) = protocol::decode(&bytes) else {
                        panic!()
                    };
                    d.board = "neuron-wireless";
                    d.chip_id = Some(if self.wrong_id { [10, 20] } else { ID });
                    Response::Description(d)
                }
                Request::Save => {
                    assert_eq!(timeout, 15_000);
                    if !self.fail_save {
                        return Ok(bytes);
                    }
                    Response::Save(SaveState::Failed)
                }
                Request::ReadMode if self.bad_read_after == Some(self.sim.saves) => {
                    Response::Mode(200)
                }
                Request::WriteTable { .. }
                | Request::WriteScalar { .. }
                | Request::WriteLayerName { .. }
                | Request::WriteDefaultLayer { .. }
                | Request::WriteKeyscan { .. }
                | Request::WriteMode { .. } => {
                    self.writes += 1;
                    return Ok(bytes);
                }
                _ => return Ok(bytes),
            };
            Ok(protocol::encode(&response, &mut buf).unwrap().to_vec())
        }))
    }
}

fn session(model: &Model) -> Pending {
    let mut session = Pending::new(target(), ID, model).unwrap();
    session.phase = Phase::Restore;
    Pending::decode(&serde_json::to_string(&session).unwrap()).unwrap()
}

#[test]
fn restore_only_once_to_the_original_controller() {
    let mut model = Model::for_board(target().keyboard);
    model.set_keys(0, &[7, 8, 9]).unwrap();
    let mut pending = session(&model);
    let mut keyboard = Keyboard::default();
    for phase in [Phase::Scanners, Phase::Loader, Phase::Programming] {
        pending.phase = phase;
        assert!(keyboard.run(&pending).is_err());
    }
    pending.phase = Phase::Restore;
    keyboard.wrong_id = true;
    assert!(keyboard.run(&pending).is_err());
    assert_eq!((keyboard.writes, keyboard.sim.saves), (0, 0));
    keyboard.wrong_id = false;
    keyboard.run(&pending).unwrap();
    let writes = keyboard.writes;
    assert!(writes > 0);
    keyboard.run(&pending).unwrap();
    model.set_keys(0, &[12]).unwrap();
    assert!(keyboard.run(&session(&model)).is_err());
    assert_eq!((keyboard.writes, keyboard.sim.saves), (writes, 1));
    let mut damaged = serde_json::to_value(&pending).unwrap();
    damaged["settings"].as_array_mut().unwrap().pop();
    assert!(Pending::decode(&damaged.to_string()).is_none());
    assert!(Pending::decode("{}").is_none());
}

#[test]
fn restore_detects_corruption_before_and_after_save() {
    let pending = session(&Model::for_board(target().keyboard));
    for count in [0, 1] {
        let mut keyboard = Keyboard {
            bad_read_after: Some(count),
            ..Default::default()
        };
        assert!(keyboard.run(&pending).is_err());
        assert_eq!(keyboard.sim.saves, count);
    }
    let mut keyboard = Keyboard {
        fail_save: true,
        ..Default::default()
    };
    assert!(keyboard.run(&pending).is_err());
    assert_eq!(keyboard.sim.saves, 1);
}

#[test]
#[ignore = "set DYGMA_BACKUP to a Bazecor JSON export"]
fn private_bazecor_automatic_restore() {
    let file = std::fs::read(std::env::var_os("DYGMA_BACKUP").unwrap()).unwrap();
    let backup = Backup::parse(target(), &file).unwrap();
    let mut s = super::State::default();
    s.connect_virtual(target().keyboard);
    s.read(Ok(file));
    assert!(s.record().unwrap() == config_client::model::record(&backup.model).unwrap());
    let pending = session(&backup.model);
    let mut keyboard = Keyboard::default();
    keyboard.run(&pending).unwrap();
    keyboard.run(&pending).unwrap();
    assert_eq!(keyboard.sim.saves, 1);
}
