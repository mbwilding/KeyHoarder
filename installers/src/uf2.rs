use keyboard_links::pairing;
use keyboards::nice_nano::{APPLICATION as BASE, PAIRING, RAM_END, SETTINGS, UF2_FAMILY};
use zeroize::{Zeroize, Zeroizing};

const PAYLOAD: usize = 256;
const BLOCK: usize = 512;

pub(crate) fn encode(image: &[u8], base: u32, family: u32) -> Vec<u8> {
    let count = image.len().div_ceil(PAYLOAD);
    let mut output = vec![0; count * BLOCK];
    for (i, (src, dst)) in image
        .chunks(PAYLOAD)
        .zip(output.as_chunks_mut::<BLOCK>().0.iter_mut())
        .enumerate()
    {
        let header = [
            0x0a32_4655,
            0x9e5d_5157,
            0x2000,
            base + (i * PAYLOAD) as u32,
            PAYLOAD as u32,
            i as u32,
            count as u32,
            family,
        ];
        for (bytes, value) in dst.as_chunks_mut::<4>().0.iter_mut().zip(header) {
            bytes.copy_from_slice(&value.to_le_bytes());
        }
        dst[32..32 + PAYLOAD].fill(0xff);
        dst[32..32 + src.len()].copy_from_slice(src);
        dst[508..].copy_from_slice(&0x0ab1_6f30u32.to_le_bytes());
    }
    output
}

pub fn nice_nano(image: &[u8], artifact: &str) -> Result<Vec<u8>, String> {
    if !(8..=(SETTINGS - BASE) as usize).contains(&image.len()) {
        return Err("Invalid nice!nano application size".into());
    }
    let stack = u32::from_le_bytes(image[..4].try_into().unwrap());
    let reset = u32::from_le_bytes(image[4..8].try_into().unwrap());
    if !stack.is_multiple_of(8)
        || !(0x2000_0008..=RAM_END).contains(&stack)
        || reset & 1 == 0
        || !(BASE + 8..BASE + image.len() as u32).contains(&reset)
    {
        return Err("Invalid nice!nano application vectors".into());
    }
    let mut bytes = encode(image, BASE, UF2_FAMILY);
    bytes[320..328].copy_from_slice(b"KHNANO02");
    // Bind the board and half to the image in unused UF2 padding.
    use sha2::{Digest, Sha256};
    let digest = Sha256::new()
        .chain_update(artifact)
        .chain_update(&bytes)
        .finalize();
    bytes[288..320].copy_from_slice(&digest);
    Ok(bytes)
}

#[test]
fn corne_uf2_stays_in_the_application_partition() {
    let mut image = vec![0; 513];
    image[..4].copy_from_slice(&0x20040000u32.to_le_bytes());
    image[4..8].copy_from_slice(&0x26101u32.to_le_bytes());
    let bytes = nice_nano(&image, "left").unwrap();
    assert_eq!(bytes.len(), 3 * BLOCK);
    for (i, block) in bytes.as_chunks::<BLOCK>().0.iter().enumerate() {
        assert_eq!(block[12..16], (0x26000 + 256 * i as u32).to_le_bytes());
        assert_eq!(block[28..32], 0xada52840u32.to_le_bytes());
    }
    image[4] = 0;
    assert!(nice_nano(&image, "left").is_err());
    image[4] = 1;
    image.resize(0x6a001, 0);
    assert!(nice_nano(&image, "left").is_err());
}

pub const MAX_BYTES: usize = 2 * (SETTINGS - BASE) as usize;

pub fn halves(board: &keyboards::Keyboard) -> Option<[&'static keyboards::Firmware; 2]> {
    let find = |half| {
        board
            .firmware
            .iter()
            .find(|f| f.board == half && f.paired_uf2())
    };
    Some([find("left")?, find("right")?])
}

pub struct Image(Vec<u8>);

pub struct Pairing(Zeroizing<[u8; 32]>);

impl Pairing {
    pub fn generate() -> Result<Self, getrandom::Error> {
        let mut key = Zeroizing::new([0; 32]);
        getrandom::fill(&mut *key)?;
        Ok(Self(key))
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl Image {
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn paired(&self, pairing: &Pairing) -> Self {
        let mut bytes = self.0.clone();
        let last = bytes.len();
        let mut block = encode(&[0xff; PAYLOAD], PAIRING, UF2_FAMILY);
        pairing::encode(
            &pairing.0,
            (&mut block[32..32 + pairing::SIZE]).try_into().unwrap(),
        );
        block[20..24].copy_from_slice(&((last / BLOCK) as u32).to_le_bytes());
        bytes.append(&mut block);
        let count = (bytes.len() / BLOCK) as u32;
        for chunk in bytes.as_chunks_mut::<BLOCK>().0 {
            chunk[24..28].copy_from_slice(&count.to_le_bytes());
        }
        Self(bytes)
    }

    pub fn check(bytes: Vec<u8>, artifact: &str) -> Option<Self> {
        if bytes.len() > MAX_BYTES || !bytes.len().is_multiple_of(BLOCK) {
            return None;
        }
        let raw: Vec<_> = bytes
            .as_chunks::<BLOCK>()
            .0
            .iter()
            .flat_map(|b| b[32..32 + PAYLOAD].iter().copied())
            .collect();
        (nice_nano(&raw, artifact).ok()? == bytes).then_some(Self(bytes))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn install(&self, root: &std::path::Path) -> Result<(), InstallError> {
        use std::{
            fs,
            io::{Read, Write},
        };
        let path = root.join("INFO_UF2.TXT");
        let mut info = String::new();
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
            return Err(InstallError::Drive);
        }
        fs::File::open(path)
            .and_then(|file| file.take(4097).read_to_string(&mut info))
            .map_err(|_| InstallError::Drive)?;
        check_drive(&info)?;
        let mut file =
            fs::File::create_new(root.join("KEYBOARD.UF2")).map_err(|_| InstallError::Write)?;
        file.write_all(&self.0)
            .and_then(|()| file.sync_all())
            .map_err(|_| InstallError::Write)
    }

    #[cfg(target_arch = "wasm32")]
    pub async fn install(&self) -> Result<(), InstallError> {
        use InstallError::*;
        use wasm_bindgen::JsCast;
        use wasm_bindgen_futures::JsFuture;
        use web_sys::{
            DirectoryPickerOptions, File, FileSystemFileHandle, FileSystemGetFileOptions,
            FileSystemPermissionMode, FileSystemWritableFileStream,
        };
        let options = DirectoryPickerOptions::new();
        options.set_mode(FileSystemPermissionMode::Readwrite);
        let picker = web_sys::window()
            .ok_or(Picker)?
            .show_directory_picker_with_options(&options)
            .map_err(|_| Picker)?;
        let root = JsFuture::from(picker).await.map_err(|error| {
            if js_sys::Reflect::get(&error, &"name".into())
                .ok()
                .and_then(|v| v.as_string())
                .as_deref()
                == Some("AbortError")
            {
                Cancelled
            } else {
                Picker
            }
        })?;
        let info: FileSystemFileHandle = JsFuture::from(root.get_file_handle("INFO_UF2.TXT"))
            .await
            .map_err(|_| Drive)?
            .unchecked_into();
        let file: File = JsFuture::from(info.get_file())
            .await
            .map_err(|_| Drive)?
            .unchecked_into();
        if file.size() > 4096. {
            return Err(Drive);
        }
        let contents = JsFuture::from(file.text()).await.map_err(|_| Drive)?;
        check_drive(&contents.as_string().ok_or(Drive)?)?;
        let create = FileSystemGetFileOptions::new();
        create.set_create(true);
        let dest: FileSystemFileHandle =
            JsFuture::from(root.get_file_handle_with_options("KEYBOARD.UF2", &create))
                .await
                .map_err(|_| Write)?
                .unchecked_into();
        let file: File = JsFuture::from(dest.get_file())
            .await
            .map_err(|_| Write)?
            .unchecked_into();
        if file.size() != 0. {
            return Err(Write);
        }
        let stream: FileSystemWritableFileStream = JsFuture::from(dest.create_writable())
            .await
            .map_err(|_| Write)?
            .unchecked_into();
        JsFuture::from(stream.write_with_u8_array(&self.0).map_err(|_| Write)?)
            .await
            .map_err(|_| Write)?;
        JsFuture::from(stream.close()).await.map_err(|_| Write)?;
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum InstallError {
    Drive,
    Write,
    Picker,
    Cancelled,
}

fn check_drive(info: &str) -> Result<(), InstallError> {
    if info.len() <= 4096
        && info.starts_with("UF2 Bootloader ")
        && ["Board-ID: nRF52840-nicenano", "SoftDevice: S140 6.1.1"]
            .iter()
            .all(|required| info.lines().any(|line| line.trim() == *required))
    {
        Ok(())
    } else {
        Err(InstallError::Drive)
    }
}

#[test]
fn rejects_a_different_half_modified_image_or_incompatible_drive() {
    let mut image = vec![0; 400];
    image[..4].copy_from_slice(&0x20040000u32.to_le_bytes());
    image[4..8].copy_from_slice(&0x26101u32.to_le_bytes());
    let mut bytes = nice_nano(&image, "left").unwrap();
    assert!(Image::check(bytes.clone(), "right").is_none());
    assert!(Image::check(bytes.clone(), "left").is_some());
    for index in [0, 12, 28, 300, 560, 1023] {
        bytes[index] ^= 1;
        assert!(Image::check(bytes.clone(), "left").is_none());
        bytes[index] ^= 1;
    }
    let info = "UF2 Bootloader 0.9.2\r\nBoard-ID: nRF52840-nicenano\r\nSoftDevice: S140 6.1.1\r\n";
    assert_eq!(check_drive(info), Ok(()));
    assert!(check_drive(&info.replace("nicenano", "other")).is_err());
    assert!(check_drive(&info.replace("6.1.1", "7.2.0")).is_err());
    let dir = std::env::temp_dir().join(format!("keyhoarder-uf2-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let selected = Image::check(bytes.clone(), "left").unwrap();
    assert_eq!(selected.install(&dir), Err(InstallError::Drive));
    std::fs::write(dir.join("INFO_UF2.TXT"), info).unwrap();
    selected.install(&dir).unwrap();
    assert_eq!(selected.install(&dir), Err(InstallError::Write));
    assert_eq!(std::fs::read(dir.join("KEYBOARD.UF2")).unwrap(), bytes);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn local_pairing_only_writes_the_dedicated_page() {
    let mut raw = [0; 512];
    raw[..4].copy_from_slice(&0x20040000u32.to_le_bytes());
    raw[4..8].copy_from_slice(&0x26101u32.to_le_bytes());
    let pair = Pairing::generate().unwrap();
    let other = Pairing::generate().unwrap();
    assert!(*pair.0 != *other.0);
    for side in ["right", "left"] {
        let public = nice_nano(&raw, side).unwrap();
        let source = Image::check(public.clone(), side).unwrap();
        let personalised = source.paired(&pair);
        assert_eq!(source.bytes(), public);
        assert!(Image::check(personalised.bytes().to_vec(), side).is_none());
        for (i, block) in personalised
            .bytes()
            .as_chunks::<BLOCK>()
            .0
            .iter()
            .enumerate()
        {
            let word = |at: usize| u32::from_le_bytes(block[at..at + 4].try_into().unwrap());
            assert_eq!(word(24), 3);
            assert_eq!(word(20), i as u32);
            if i == 2 {
                assert_eq!(word(12), PAIRING);
                assert!(
                    pairing::read(block[32..32 + pairing::SIZE].try_into().unwrap())
                        == Some(&*pair.0)
                );
            } else {
                assert_eq!(word(12), 0x26000 + 256 * i as u32);
                assert_eq!(&block[32..288], &raw[256 * i..256 * i + 256]);
            }
        }
    }
}
