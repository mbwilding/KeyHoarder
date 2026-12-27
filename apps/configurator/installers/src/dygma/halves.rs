//! Updates both halves through a KeyHoarder Neuron.
pub use dygma_half_loader::rescue::Side;
pub use dygma_half_loader::update::client::Step;

#[cfg(not(target_arch = "wasm32"))]
use super::native::{Link, Port, open};
use super::stock::Failure;
#[cfg(target_arch = "wasm32")]
use super::web::Link;
use crate::Target;
use dygma_half_loader::update::client::{self, Channel};

struct Wire<'a> {
    link: &'a mut Link,
    held: Vec<u8>,
}

impl Channel for Wire<'_> {
    async fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        for part in bytes.chunks(512) {
            self.link.write(part).await?;
        }
        Ok(())
    }

    async fn receive(&mut self, out: &mut [u8], seconds: u8) -> Result<(), String> {
        while self.held.len() < out.len() {
            let more = self.link.chunk(seconds).await?;
            self.held.extend(more);
        }
        let rest = self.held.split_off(out.len());
        out.copy_from_slice(&self.held);
        self.held = rest;
        Ok(())
    }
}

/// Whether a file holds firmware for the halves.
pub fn is_image(bytes: &[u8]) -> bool {
    super::focus::validate(bytes).is_ok()
}

pub async fn update(
    target: Target,
    automatic: bool,
    image: &[u8],
    progress: impl FnMut(Side, Step),
) -> Result<(), Failure> {
    #[cfg(target_arch = "wasm32")]
    let mut link = super::web::loader(target.usb(), automatic).await?;
    #[cfg(not(target_arch = "wasm32"))]
    let mut link = open(target.usb(), Port::Loader { automatic })
        .await
        .map_err(Failure::Stopped)?;
    let mut wire = Wire {
        link: &mut link,
        held: Vec::new(),
    };
    let result = client::run(&mut wire, image, progress).await;
    link.close().await;
    result.map_err(|failure| match failure.incomplete {
        None => Failure::Stopped(failure.reason),
        Some(side) => Failure::Recovery(format!(
            "The {} half did not finish updating. Keep both halves cabled, \
            reconnect the keyboard and retry the halves update after the Neuron check. {}",
            if side == Side::Left { "left" } else { "right" },
            failure.reason
        )),
    })
}
