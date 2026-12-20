//! Installs an image through the loader's serial port by running the shared script.

#[cfg(not(target_arch = "wasm32"))]
pub mod native;
#[cfg(target_arch = "wasm32")]
pub mod web;

use neuron_loader::{Image, Op, Stage, failure, reply, script};

/// What a transport reports about an exchange that did not go as scripted.
fn refused(stage: Stage, why: &str) -> String {
    format!("{} ({why})", failure(stage))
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
