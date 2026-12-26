extern crate std;

use super::*;
use crate::Image;
use std::{format, string::String, vec::Vec};

#[allow(async_fn_in_trait)]
pub trait Channel {
    async fn send(&mut self, bytes: &[u8]) -> Result<(), String>;
    async fn receive(&mut self, out: &mut [u8], seconds: u8) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Checking,
    Writing { done: usize, total: usize },
    Verifying,
    Current,
    Updated,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    /// The half left without a complete program, if any.
    pub incomplete: Option<Side>,
    pub reason: String,
}

fn name(side: Side) -> &'static str {
    match side {
        Side::Left => "left",
        Side::Right => "right",
    }
}

pub fn header(side: Side, image: &[u8]) -> Header {
    let mut hash = Sha256::new();
    hash.update(image);
    hash.update(&[255; PAGE][..image.len().next_multiple_of(PAGE) - image.len()]);
    Header {
        side,
        length: image.len(),
        digest: hash.finalize().into(),
    }
}

async fn reply(link: &mut impl Channel, seconds: u8) -> Result<[u8; 8], String> {
    let mut bytes = [0; 8];
    link.receive(&mut bytes, seconds).await?;
    Ok(bytes)
}

async fn half(
    link: &mut impl Channel,
    side: Side,
    image: &[u8],
    erased: &mut bool,
    progress: &mut impl FnMut(Side, Step),
) -> Result<(), String> {
    progress(side, Step::Checking);
    link.send(&header(side, image).encode()).await?;
    let refused = |answer| {
        Err(if answer == tag(side, FAILED) {
            format!("The {} half did not accept the update.", name(side))
        } else {
            "Unexpected reply from the Neuron.".into()
        })
    };
    let answer = reply(link, 90).await?;
    if answer == tag(side, WRITE) {
        for (index, page) in image.chunks(PAGE).enumerate() {
            progress(
                side,
                Step::Writing {
                    done: index * PAGE,
                    total: image.len(),
                },
            );
            let answer = reply(link, 10).await?;
            if answer != page_tag(side, index as u8) {
                return refused(answer);
            }
            *erased = true;
            link.send(page).await?;
        }
        progress(side, Step::Verifying);
    } else if answer != tag(side, SAME) {
        return refused(answer);
    }
    let changed = answer == tag(side, WRITE);
    let answer = reply(link, 90).await?;
    if answer != tag(side, DONE) {
        return refused(answer);
    }
    *erased = false;
    progress(
        side,
        if changed {
            Step::Updated
        } else {
            Step::Current
        },
    );
    Ok(())
}

/// Updates the right half, then the left. A failed half is tried once more.
pub async fn run(
    link: &mut impl Channel,
    image: &[u8],
    mut progress: impl FnMut(Side, Step),
) -> Result<(), Failure> {
    let stop = |reason| Failure {
        incomplete: None,
        reason,
    };
    if image.len() > backup::SIZE || Image::parse(image).is_err() {
        return Err(stop("Invalid firmware for the halves.".into()));
    }
    link.send(&HELLO).await.map_err(stop)?;
    if !matches!(reply(link, 5).await, Ok(READY)) {
        return Err(stop(
            "The Neuron can’t update the halves yet. Install the latest Neuron firmware first. \
            Nothing changed."
                .into(),
        ));
    }
    for side in [Side::Right, Side::Left] {
        let mut erased = false;
        let mut result = half(link, side, image, &mut erased, &mut progress).await;
        if result.is_err() {
            result = half(link, side, image, &mut erased, &mut progress).await;
        }
        result.map_err(|reason| Failure {
            incomplete: erased.then_some(side),
            reason,
        })?;
    }
    link.send(&FINISH).await.map_err(stop)
}

/// A blocking serial port for command line tools.
pub struct Blocking<'a, P: ?Sized>(pub &'a mut P);

impl<P: std::io::Read + std::io::Write + ?Sized> Channel for Blocking<'_, P> {
    async fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.0.write_all(bytes).map_err(|e| format!("{e}"))
    }
    async fn receive(&mut self, out: &mut [u8], _: u8) -> Result<(), String> {
        self.0.read_exact(out).map_err(|e| format!("{e}"))
    }
}

pub fn padded(image: &[u8]) -> Vec<u8> {
    let mut bytes = image.to_vec();
    bytes.resize(image.len().next_multiple_of(PAGE), 255);
    bytes
}
