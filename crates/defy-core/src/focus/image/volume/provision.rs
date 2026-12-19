use super::{
    CHUNK, Failure, Focus, MountError, NorFlash, SIZE, WORD, geometry, matches_readback, verify,
};
use embedded_storage_async::nor_flash::ReadNorFlash;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provision {
    Unchanged,
    Written { words: usize },
}

#[inline(never)]
fn validate(target: &[u8; SIZE]) -> Result<(), Failure> {
    super::super::restore(target)
        .map(|_| ())
        .map_err(Failure::Image)
}

/// First save only. The caller owns the entire volume exclusively during this operation.
pub async fn provision<N: NorFlash>(
    media: &mut N,
    target: &[u8; SIZE],
) -> Result<Provision, Failure> {
    if !geometry(media) {
        return Err(Failure::Rejected);
    }
    validate(target)?;
    let mut buffer = [0; CHUNK];
    let mut blank = true;
    let mut same = true;
    for (i, chunk) in target.as_chunks::<CHUNK>().0.iter().enumerate() {
        media
            .read((i * CHUNK) as u32, &mut buffer)
            .await
            .map_err(|_| Failure::Callback)?;
        blank &= buffer == [255; CHUNK];
        same &= matches_readback(&buffer, chunk);
    }
    if same {
        return Ok(Provision::Unchanged);
    }
    if !blank {
        return Err(Failure::Rejected);
    }

    let mut words = 0;
    for (i, word) in target.as_chunks::<WORD>().0.iter().enumerate().skip(1) {
        if *word != [255; WORD] {
            media
                .write((i * WORD) as u32, word)
                .await
                .map_err(|_| Failure::Callback)?;
            words += 1;
        }
    }
    for (i, chunk) in target.as_chunks::<CHUNK>().0.iter().enumerate() {
        media
            .read((i * CHUNK) as u32, &mut buffer)
            .await
            .map_err(|_| Failure::Callback)?;
        if i == 0 {
            if buffer[..WORD] != [255; WORD] {
                return Err(Failure::WriteMismatch);
            }
            buffer[..WORD].copy_from_slice(&target[..WORD]);
        }
        if !matches_readback(&buffer, chunk) {
            return Err(Failure::WriteMismatch);
        }
    }
    media
        .write(0, &target[..WORD])
        .await
        .map_err(|_| Failure::Callback)?;
    verify(media, target, || Ok(())).await?;
    Ok(Provision::Written { words: words + 1 })
}

pub fn fingerprint(image: &[u8; SIZE]) -> [u8; 32] {
    Sha256::digest(image).into()
}

/// The expected fingerprint must come from outside the two storage pages.
pub async fn read_profile<N: ReadNorFlash>(
    media: &mut N,
    buffer: &mut [u8; SIZE],
    expected: &[u8; 32],
) -> Result<Focus, MountError<N::Error>> {
    if media.capacity() != SIZE || !matches!(N::READ_SIZE, 1 | 2 | 4) {
        return Err(MountError::Geometry);
    }
    media.read(0, buffer).await.map_err(MountError::Read)?;
    if fingerprint(buffer) != *expected {
        return Err(MountError::Fingerprint);
    }
    super::super::restore(buffer).map_err(MountError::Image)
}
