use crate::uf2::{self, Image};
pub use crate::uf2::{InstallError, MAX_BYTES};

#[derive(Clone, Copy)]
pub enum ComponentState {
    Missing,
    Ready,
    Saved,
    Copied,
}
use std::sync::Arc;

pub struct Update {
    pub board: &'static keyboards::Keyboard,
    files: [&'static keyboards::Firmware; 2],
    images: [Option<Arc<Image>>; 2],
    pairing: Option<uf2::Pairing>,
    keep: bool,
    fetching: bool,
    saved: [bool; 2],
    copied: [bool; 2],
    pub error: Option<String>,
}

impl Update {
    pub fn image(&self, index: usize) -> Option<Arc<Image>> {
        let image = self.images.get(index)?.as_ref()?;
        if self.keep {
            Some(image.clone())
        } else {
            Some(Arc::new(image.paired(self.pairing.as_ref()?)))
        }
    }

    pub fn started(&self) -> bool {
        self.copied.contains(&true) || self.saved.contains(&true)
    }

    pub fn components(&self) -> impl Iterator<Item = (usize, ComponentState)> + '_ {
        (0..self.files.len()).rev().map(|i| {
            (
                i,
                if self.copied[i] {
                    ComponentState::Copied
                } else if self.saved[i] {
                    ComponentState::Saved
                } else if self.images[i].is_some() {
                    ComponentState::Ready
                } else {
                    ComponentState::Missing
                },
            )
        })
    }

    pub fn filename(&self, index: usize) -> Option<String> {
        Some(crate::filename(self.files.get(index)?.artifact))
    }

    pub fn has_files(&self) -> bool {
        self.images.iter().any(Option::is_some)
    }
    pub fn downloading(&self) -> bool {
        self.fetching
    }
    pub fn can_download(&self) -> bool {
        crate::Package::hosted() && !self.started() && self.images.iter().any(Option::is_none)
    }
    pub fn keeping(&self) -> bool {
        self.keep
    }
    pub fn pairing(&self) -> bool {
        self.pairing.is_some()
    }
    pub fn ready(&self) -> bool {
        self.keep || self.pairing()
    }

    pub fn accept(&mut self, index: usize, bytes: Option<Vec<u8>>) -> bool {
        let Some(f) = self.files.get(index) else {
            return false;
        };
        if self.copied[index] || self.saved[index] {
            return false;
        }
        self.images[index] = bytes
            .and_then(|data| Image::check(data, f.artifact))
            .map(Arc::new);
        self.images[index].is_some()
    }

    pub fn completed(&mut self, index: usize, save: bool) {
        if save {
            self.saved[index] = true;
        } else {
            self.copied[index] = true;
        }
    }

    pub fn begin_download(&mut self) -> Option<[&'static str; 2]> {
        if self.started() || self.fetching {
            return None;
        }
        self.fetching = true;
        self.images = [None, None];
        self.error = None;
        Some(self.files.map(|f| f.artifact))
    }

    pub fn downloaded(&mut self, result: Result<[Arc<Image>; 2], String>) {
        self.fetching = false;
        match result {
            Ok(images) => self.images = images.map(Some),
            Err(error) => self.error = Some(error),
        }
    }

    pub fn new(board: &'static keyboards::Keyboard) -> Option<Self> {
        let files = uf2::halves(board)?;
        Some(Update {
            board,
            files,
            images: [None, None],
            pairing: None,
            keep: false,
            fetching: false,
            saved: [false; 2],
            copied: [false; 2],
            error: None,
        })
    }
    pub fn set_mode(&mut self, keep: bool) {
        if self.started() {
            return;
        }
        self.error = None;
        self.keep = keep;
        if keep {
            self.pairing = None;
        } else if self.pairing.is_none() {
            match uf2::Pairing::generate() {
                Ok(pairing) => self.pairing = Some(pairing),
                Err(error) => self.error = Some(error.to_string()),
            }
        }
    }

    pub async fn download(artifacts: [&str; 2]) -> Result<[Arc<Image>; 2], String> {
        crate::Hosted::halves(artifacts)
            .await
            .and_then(|[left, right]| {
                let validate = |bytes, artifact| {
                    Image::check(bytes, artifact)
                        .map(Arc::new)
                        .ok_or_else(|| format!("{artifact}.uf2 failed verification."))
                };
                Ok([
                    validate(left, artifacts[0])?,
                    validate(right, artifacts[1])?,
                ])
            })
    }
}
