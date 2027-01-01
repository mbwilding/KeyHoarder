mod backup;
pub mod focus;
pub mod halves;
pub mod stock;
pub mod uf2;
pub mod update;
pub use backup::Backup;
pub use focus::Step;
#[cfg(not(target_arch = "wasm32"))]
pub mod native;
#[cfg(target_arch = "wasm32")]
pub mod web;

use dygma_neuron_loader::{Image, Op, Stage, reply, script};

fn refused(stage: dygma_neuron_loader::Stage, why: &str) -> String {
    format!("{} ({why})", dygma_neuron_loader::failure(stage))
}

/// Runs the script against a loader that behaves, for the simulated keyboard and tests.
/// `progress` gets the stage with the bytes written so far and in total.
pub fn simulate(
    image: &Image,
    mut progress: impl FnMut(Stage, usize, usize),
) -> Result<(), String> {
    let mut flash = Vec::new();
    let mut erased = false;
    for op in script(image) {
        match op {
            Op::Ask {
                text,
                expect,
                stage,
                ..
            } => {
                let answer: &[u8] = if expect { b"ACK\r\n" } else { b"ERR\r\n" };
                if reply(answer) != Some(Ok(expect)) {
                    return Err(refused(stage, "unexpected reply"));
                }
                erased |= text.starts_with('E');
                progress(stage, flash.len(), image.bytes().len());
            }
            Op::Data(range) if erased => flash.extend_from_slice(&image.bytes()[range]),
            Op::Data(_) => {
                return Err("The simulated loader was written before it was erased.".into());
            }
            Op::Settle => {}
        }
    }
    if flash == image.bytes() {
        Ok(())
    } else {
        Err("The simulated loader holds a different image.".into())
    }
}

use crate::{Package, Payload, Target};
pub fn check_neuron(target: Target, bytes: &[u8]) -> Result<Image, String> {
    let image = Image::from_bin(bytes)
        .map_err(|_| "Choose a valid KeyHoarder firmware file for your Neuron.")?;
    if Some(target.profile) != target.firmware.first_install
        || !dygma_device::defy::supports_install(target.keyboard, target.firmware)
        || ![
            target.keyboard.vendor,
            target.keyboard.model,
            target.firmware.board,
        ]
        .iter()
        .all(|id| bytes.windows(id.len()).any(|w| w == id.as_bytes()))
    {
        return Err(format!(
            "Choose the Neuron firmware file for your {}.",
            target.keyboard.name
        ));
    }
    Ok(image)
}

pub fn images(package: &Package, target: Target) -> Result<(&Image, &[u8]), String> {
    match package.payload(target)? {
        Payload::Focus {
            controller,
            scanner,
        } => Ok((controller, scanner)),
        _ => Err("Wrong Focus firmware package.".into()),
    }
}

use crate::workflow::{FilePrompt, Import, Instruction, Plan};
pub(crate) fn wireless() -> Plan {
    use Instruction::*;
    Plan {
        steps: &[Read, Scanners, Controller, Restore],
        inspect: false,
        manual: None,
        live_update: Some(crate::update::Live::Focus),
        restore: true,
        imports: &[Import::Bazecor],
        files: &[FilePrompt::Controller, FilePrompt::Shared],
    }
}
pub(crate) fn wired() -> Plan {
    use Instruction::*;
    Plan {
        steps: &[Save, Scanners, Copy],
        inspect: false,
        manual: Some(MANUAL),
        live_update: None,
        restore: false,
        imports: &[],
        files: &[FilePrompt::ControllerUf2, FilePrompt::Shared],
    }
}

pub(crate) fn validate_files(
    target: crate::Target,
    files: Vec<Vec<u8>>,
) -> Result<crate::Payload, String> {
    use crate::{Driver, Payload};
    let [bytes, scanner] = files
        .try_into()
        .map_err(|_| "Choose the controller and matching file for both halves.")?;
    match target.profile.driver {
        Driver::FocusN2 => {
            let controller = check_neuron(target, &bytes)?;
            focus::validate(&scanner)?;
            Ok(Payload::Focus {
                controller,
                scanner,
            })
        }
        Driver::FocusUf2 => {
            uf2::validate(target, &bytes)?;
            focus::validate_scanner(&scanner, true)?;
            Ok(Payload::Wired {
                uf2: bytes,
                scanner,
            })
        }
        _ => Err("Unsupported installer.".into()),
    }
}

pub(crate) mod install;

const MANUAL: crate::workflow::Manual = crate::workflow::Manual {
    title: crate::workflow::Prompt::WiredGuide,
    instructions: crate::workflow::Prompt::WiredUpdate,
    warning: crate::workflow::Prompt::WiredWarning,
    url: "https://github.com/wildingstudios/KeyHoarder/blob/main/docs/devices/dygma/defy.md#wired-neuron-installation-and-updates",
};
