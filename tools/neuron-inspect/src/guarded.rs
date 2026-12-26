use super::{
    APP, Link, Plan, RF, Result, USAGE, build_image, check_start, command, crc32,
    enumeration::{Profile, Watch},
    identify, program, rehearsal, sha256_hex, transport,
};
use std::{ffi::OsString, fs, path::Path};

pub(super) const DOCK_END: usize = 0x5a000;
const BATTERY_TRACE: &str = "684564fd67b9ef0c5f0279f885ba1cdc492d8dbb6b6bbbcdea1b7aa7edbdbc35";
const BATTERY_TRACE_CRC: &str = "C0002e000,0002be58,bb441766#";
const HOT_DOCK: &str = "4b590b52c426616a6a9af9377e5ca56faeadee14bcf9b4b9ddf3a307798b9251";
const HOT_DOCK_CRC: &str = "C0002e000,0002bc58,f947bfad#";
const SLOT_DOCK: &str = "a1a624af4bd11d03df057749d555dbff8d4cab3f804533738a811748facca873";
const SLOT_DOCK_CRC: &str = "C0002e000,0002bb78,2abcff4c#";
const LIVE_DOCK: &str = "955df5d883598c1b6b6de91cec31b5bb23a9d56b611e97c1b6a5570f482f2b34";
const LIVE_DOCK_CRC: &str = "C0002e000,0002aba8,a1f14c33#";
#[cfg(test)]
const INTEGRATED_CRC: &str = "C0002e000,00027cc8,9bae698f#";
#[cfg(test)]
const RUNTIME_CRC: &str = "C0002e000,00024340,6db15867#";
#[cfg(test)]
const CONTINUOUS_CRC: &str = "C0002e000,0001eab8,91f04180#";
#[cfg(test)]
const RF_TYPING_CRC: &str = "C0002e000,0001e2c0,eafb133b#";
const PAGED_DOCK: &str = "3244689d1097733d5aa4aa4b9d0b89a042f8fb0232054dd7aacd26646115823b";
const PAGED_DOCK_CRC: &str = "C0002e000,0001ba20,c052fd7a#";
const PAGED: &str = "4273b33394b1075523f7f395ca66123a0d40a8a077a375eea286c3c9a60c3b27";
const PAGED_CRC: &str = "C0002e000,0001b198,83afe49c#";
const KH_SURVEY: &str = "3ff5d016ca3d984a8f547f201efcf4c65e29cc2d451726d9f9a0e4a20ffeb9b2";
const KH_SURVEY_CRC: &str = "C0002e000,00016b40,55225360#";
const SURVEY: &str = "a267e4010ab49f46299e06b64f2299811b20ecb37afffd9f8317a7506902aa11";
const SURVEY_CRC: &str = "C0002e000,00015620,a0f5e60a#";
const TRIAL: &str = "90aece281d7a576d709973e804066bf604333a6b9c7b98e6b4e4e8f2e4d25ac5";
const SETTINGS: &str = "b9bce5ef9bad43994af219579c1c36bb537d182ae637f3558d19bfa0d7420a8a";
const INSTALLED: &str = "C0002e000,00017f38,0986121d#";
const FOURTH_TRIAL: &str = "C0002e000,000183b0,0c985ff7#";
const PERSISTENCE_SOURCE: &str = "C0002e000,0001a9b8,483f2822#";
const STOCK: &str = "03472e7b43d94cf45d22b051f8678261b9ec0525885fd058463bf4b8c532e746";
/// SHA256 of the reviewed persistence application digest text. The digest itself stays private.
const REVIEW_COMMITMENT: &str = "c64c25f3eb16e603630e61c251cc4d2fc4976c20bd77c5188cd779023ae7d5fe";
const PERSISTENCE_END: usize = 0x489b8;
const PERSISTENCE_ERASE_END: usize = 0x49000;
/// The first HID build, which replaced the persistence build on 20 December 2026.
const FIRST_HID: &str = "C0002e000,00017468,20e99ef4#";
/// The second HID build, which replaced it the same day.
const SECOND_HID: &str = "C0002e000,00017538,b7fbe253#";
const THIRD_HID: &str = "C0002e000,00017778,a14167c5#";
#[cfg(test)]
pub(super) const INSTALLED_HID_SHA256: &str =
    "67f4e6afab5c4a339520596675653098c7ae0e08a3cdb33a66bfa3deeb251afb";
const INSTALLED_HID: &str = "C0002e000,00014878,0019b822#";
/// The HID build that replaces it. Neither holds private data, so both are pinned here.
const UPGRADE: &str = "739392db64b524c3efb6a3435e7d59b664500fb80ddd9506e033f45beede16ca";
const CAPTURE: &str = "8404b7c3baf3bfab4c5156e273a8a2bc07a2cfe6d8b2214edd63dec55f6a1dd1";
const CAPTURE_CRC: &str = "C0002e000,000176d0,48ce1e26#";
const STARTUP_RESCUE_CRC: &str = "C0002e000,00018350,049a36b5#";
const KEYS_RESCUE_CRC: &str = "C0002e000,00018d98,ad66904f#";
const RIGHT_RESCUE_CRC: &str = "C0002e000,00018ef0,c107bbbc#";
const PAIRED_RESCUE_CRC: &str = "C0002e000,00019168,d5bae8ba#";
const STRIP_RESCUE_CRC: &str = "C0002e000,00019270,977d1eb7#";
const PREVIOUS_RESCUE: &str = "7c94ae7146a694da63a71c6f6f9c1af75bce567e96d930e517de98c258d6ac7d";
const PREVIOUS_RESCUE_CRC: &str = "C0002e000,00019550,4689216f#";
const RESCUE: &str = "606318c9dbb0bc071ca3146e7e1b36c9501cd91bb0267a62e5b3bbb6b24c260e";
const RESCUE_CRC: &str = "C0002e000,00019bd0,319d4fa5#";
const PRIOR_RADIO: &str = "2693e27a65553f986b89df8c8bd631224c0652d34b26ddaa541f58a49e258e18";
const PRIOR_RADIO_CRC: &str = "C0002e000,000247b8,6b605211#";
const BLE_CONFIG: &str = "ab342ef0675140c62a21ca5968a75bb3e94bbd93ed3cae4cfe5c81a46e3a5395";
const BLE_FIRST_CRC: &str = "C0002e000,00026e20,086642f3#";
const BLE_SAVE_CRC: &str = "C0002e000,00026e40,84b32c9f#";
const BLE_PREVIOUS_CRC: &str = "C0002e000,00026f38,9764dae5#";
const BLE_CONFIG_CRC: &str = "C0002e000,00027198,e571eeac#";
const BLE_CONFIG_END: usize = 0x56000;
const RADIO_TRIAL: &str = "0498c0b2ad0281bb36361556b1f8e4a8ae320fe8626d7b7db09e4a9528e8ff78";
const RADIO_TRIAL_CRC: &str = "C0002e000,00024690,cd99466d#";
const UPGRADED: &str = "C0002e000,00014cb0,d54abd9a#";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mode {
    Trial,
    Survey,
    Dock,
    DockReturn,
    DockStock,
    BatteryTrace,
    BatteryReturn,
    #[cfg(test)]
    Integrated,
    #[cfg(test)]
    IntegratedReturn,
    #[cfg(test)]
    Runtime,
    #[cfg(test)]
    RuntimeReturn,
    #[cfg(test)]
    Continuous,
    #[cfg(test)]
    ContinuousReturn,
    #[cfg(test)]
    RfTyping,
    #[cfg(test)]
    RfReturn,
    BleStock,
    BleUpdate,
    BleConfig,
    BleReturn,
    PagedDock,
    PagedDockReturn,
    Paged,
    PagedReturn,
    KhSurvey,
    KhReturn,
    Settings,
    Persistence(&'static str),
    Reinstall(&'static str),
    Upgrade,
    Capture,
    Return,
    Rescue,
    ExitRescue,
    UpdateRescue,
    UndoRescueUpdate,
    RadioTrial,
    RadioReturn,
    Rollback,
}

impl Mode {
    pub(super) fn digest(self) -> &'static str {
        match self {
            Self::Trial => TRIAL,
            Self::Survey => SURVEY,
            Self::BatteryTrace => BATTERY_TRACE,
            Self::Dock => LIVE_DOCK,
            Self::BatteryReturn => HOT_DOCK,
            #[cfg(test)]
            Self::Integrated => "06eaa03c8c3a21e31592841de3216a41fe05cce7003b1b415e7629353bd14491",
            #[cfg(test)]
            Self::Runtime => "30429b9379368c24e9e28c642b0063f125eaafdd09191fbbdd2d5fcab6553b16",
            #[cfg(test)]
            Self::Continuous => "6207eb500fc16a72797b81fea41471f7d4c7791f3d9266184d5a516c7c083b2e",
            #[cfg(test)]
            Self::RfTyping => "8514379d710f7a0ae2a29b197e73376ca5faedb2363e62719435d37cfe6da5a1",
            #[cfg(test)]
            Self::RfReturn
            | Self::ContinuousReturn
            | Self::IntegratedReturn
            | Self::RuntimeReturn => RADIO_TRIAL,
            Self::DockReturn => SLOT_DOCK,
            Self::BleConfig | Self::BleUpdate => BLE_CONFIG,
            Self::BleReturn => RADIO_TRIAL,
            Self::PagedDock => PAGED_DOCK,
            Self::Paged => PAGED,
            Self::PagedDockReturn => LIVE_DOCK,
            Self::PagedReturn => RADIO_TRIAL,
            Self::KhSurvey => KH_SURVEY,
            Self::KhReturn => RADIO_TRIAL,
            Self::Settings => SETTINGS,
            Self::Persistence(digest) | Self::Reinstall(digest) => digest,
            Self::Upgrade | Self::Return | Self::ExitRescue => UPGRADE,
            Self::Rescue | Self::UpdateRescue => RESCUE,
            Self::RadioReturn => PRIOR_RADIO,
            Self::RadioTrial => RADIO_TRIAL,
            Self::UndoRescueUpdate => PREVIOUS_RESCUE,
            Self::Capture => CAPTURE,
            Self::Rollback | Self::BleStock | Self::DockStock => STOCK,
        }
    }
}

pub(super) fn review_digest(text: &str) -> Result<&'static str> {
    review_against(text, REVIEW_COMMITMENT)
}

fn review_against(text: &str, commitment: &str) -> Result<&'static str> {
    let digest = text.trim_end_matches(['\n', '\r']);
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("review pin must hold one lowercase SHA256 digest".into());
    }
    if sha256_hex(digest.as_bytes()) != commitment {
        return Err("review pin does not match the committed persistence review".into());
    }
    Ok(String::from(digest).leak())
}

fn review_pin(path: &Path) -> Result<&'static str> {
    let text = fs::read_to_string(path).map_err(|e| format!("review pin unreadable ({e})"))?;
    review_digest(&text)
}

struct Args<'a> {
    mode: Mode,
    release: &'a Path,
    radio: &'a Path,
    elf: Option<&'a Path>,
    write: Option<(&'a str, &'a str)>,
}

fn plain(file: &Path) -> bool {
    !file.as_os_str().is_empty() && !file.to_string_lossy().starts_with('-')
}

fn parse<'a>(
    args: &'a [OsString],
    pin: impl FnOnce(&Path) -> Result<&'static str>,
) -> Result<Args<'a>> {
    let [flag, release, radio, tail @ ..] = args else {
        return Err(USAGE.into());
    };
    let (mode, elf, tail) = match (flag.to_str(), tail) {
        (Some("--guarded-battery-trace"), [elf, rest @ ..]) => {
            (Mode::BatteryTrace, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-battery-return"), [elf, rest @ ..]) => {
            (Mode::BatteryReturn, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-dock-config"), [elf, rest @ ..]) => {
            (Mode::Dock, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-dock-return"), [elf, rest @ ..]) => {
            (Mode::DockReturn, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-dock-stock"), rest) => (Mode::DockStock, None, rest),
        (Some("--guarded-ble-update"), [elf, rest @ ..]) => {
            (Mode::BleUpdate, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-ble-config"), [elf, rest @ ..]) => {
            (Mode::BleConfig, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-ble-return"), [elf, rest @ ..]) => {
            (Mode::BleReturn, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-paged-dock"), [elf, rest @ ..]) => {
            (Mode::PagedDock, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-paged-dock-return"), [elf, rest @ ..]) => {
            (Mode::PagedDockReturn, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-paged"), [elf, rest @ ..]) => (Mode::Paged, Some(Path::new(elf)), rest),
        (Some("--guarded-paged-return"), [elf, rest @ ..]) => {
            (Mode::PagedReturn, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-kh-survey"), [elf, rest @ ..]) => {
            (Mode::KhSurvey, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-kh-return"), [elf, rest @ ..]) => {
            (Mode::KhReturn, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-pairing-survey"), [elf, rest @ ..]) => {
            (Mode::Survey, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-trial"), [elf, rest @ ..]) => (Mode::Trial, Some(Path::new(elf)), rest),
        (Some("--guarded-settings"), [elf, rest @ ..]) => {
            (Mode::Settings, Some(Path::new(elf)), rest)
        }
        (
            Some(flag @ ("--guarded-persistence" | "--guarded-reinstall")),
            [elf, review, rest @ ..],
        ) => {
            let elf = Path::new(elf);
            let review = Path::new(review);
            if !plain(elf) || !plain(review) {
                return Err(USAGE.into());
            }
            let digest = pin(review)?;
            let mode = if flag == "--guarded-reinstall" {
                Mode::Reinstall(digest)
            } else {
                Mode::Persistence(digest)
            };
            (mode, Some(elf), rest)
        }
        (Some("--guarded-upgrade"), [elf, rest @ ..]) => {
            (Mode::Upgrade, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-capture-install"), [elf, rest @ ..]) => {
            (Mode::Capture, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-capture-return"), [elf, rest @ ..]) => {
            (Mode::Return, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-recovery-install"), [elf, rest @ ..]) => {
            (Mode::Rescue, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-recovery-return"), [elf, rest @ ..]) => {
            (Mode::ExitRescue, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-radio-trial"), [elf, rest @ ..]) => {
            (Mode::RadioTrial, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-radio-return"), [elf, rest @ ..]) => {
            (Mode::RadioReturn, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-recovery-update"), [elf, rest @ ..]) => {
            (Mode::UpdateRescue, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-recovery-undo"), [elf, rest @ ..]) => {
            (Mode::UndoRescueUpdate, Some(Path::new(elf)), rest)
        }
        (Some("--guarded-ble-stock"), rest) => (Mode::BleStock, None, rest),
        (Some("--guarded-rollback"), rest) => (Mode::Rollback, None, rest),
        _ => return Err(USAGE.into()),
    };
    for file in [Path::new(release), Path::new(radio)]
        .into_iter()
        .chain(elf)
    {
        if !plain(file) {
            return Err(USAGE.into());
        }
    }
    let write = match tail {
        [] => None,
        [flag, path, hash]
            if flag == "--write"
                && hash == mode.digest()
                && !path.is_empty()
                && !path.to_string_lossy().starts_with('-') =>
        {
            Some((path.to_str().ok_or(USAGE)?, hash.to_str().ok_or(USAGE)?))
        }
        _ => {
            return Err(
                "expected --write, bootloader port and exact reviewed application SHA256".into(),
            );
        }
    };
    Ok(Args {
        mode,
        release: release.as_ref(),
        radio: radio.as_ref(),
        elf,
        write,
    })
}

pub(super) struct Guard<'a> {
    mode: Mode,
    stock: Plan<'a>,
    rf: String,
}

impl<'a> Guard<'a> {
    pub(super) fn new(mode: Mode, stock: &'a [u8]) -> Result<Self> {
        Self::build(mode, stock, true)
    }

    /// Synthetic stock bytes for host tests of the command sequence only.
    #[cfg(test)]
    pub(super) fn synthetic(mode: Mode, stock: &'a [u8]) -> Result<Self> {
        Self::build(mode, stock, false)
    }

    fn build(mode: Mode, stock: &'a [u8], verify_stock: bool) -> Result<Self> {
        let (prefix, app) = stock
            .split_at_checked(APP - RF)
            .ok_or("missing RF prefix")?;
        let stock = Plan::new(APP, app)?;
        if verify_stock && stock.digest() != STOCK {
            return Err("stock rollback image mismatch".into());
        }
        Ok(Self {
            mode,
            stock,
            rf: format!("C{RF:08x},{:08x},{:08x}#", prefix.len(), crc32(prefix)),
        })
    }

    pub(super) fn preflight(&self, port: &mut (impl Link + ?Sized)) -> Result<()> {
        if !identify::compare(port)?.matches_historical_layout() {
            return Err("historical N2 code and MBR pointer did not both match".into());
        }
        command(port, &self.rf, 2).map_err(|e| format!("RF prefix not confirmed ({e})"))?;
        if let Some((request, name)) = self.source() {
            command(port, &request, 2).map_err(|e| format!("{name} not confirmed ({e})"))?;
        }
        Ok(())
    }

    /// The installed application each upgrade direction requires before erasing.
    pub(super) fn source(&self) -> Option<(String, &'static str)> {
        match self.mode {
            Mode::Trial | Mode::Survey => Some((self.stock.crc_request(), "stock application")),
            Mode::Settings => Some((INSTALLED.into(), "installed Rust RC application")),
            Mode::Persistence(_) => Some((FOURTH_TRIAL.into(), "fourth trial application")),
            Mode::Reinstall(_) => Some((
                PERSISTENCE_SOURCE.into(),
                "installed persistence application",
            )),
            Mode::Upgrade => Some((INSTALLED_HID.into(), "installed HID application")),
            Mode::Capture | Mode::Rescue => Some((UPGRADED.into(), "sixth HID application")),
            #[cfg(test)]
            Mode::RfTyping | Mode::Continuous | Mode::Integrated | Mode::Runtime => Some((
                RADIO_TRIAL_CRC.into(),
                "slot cancellation trial application",
            )),
            Mode::BatteryReturn => {
                Some((BATTERY_TRACE_CRC.into(), "battery diagnostic application"))
            }
            Mode::DockReturn => Some((LIVE_DOCK_CRC.into(), "live dock application")),
            Mode::BatteryTrace => Some((HOT_DOCK_CRC.into(), "hot dock application")),
            Mode::Dock => Some((SLOT_DOCK_CRC.into(), "slot dock application")),
            Mode::PagedDock => Some((LIVE_DOCK_CRC.into(), "Dock controller application")),
            #[cfg(test)]
            Mode::IntegratedReturn => {
                Some((INTEGRATED_CRC.into(), "Integrated controller application"))
            }
            #[cfg(test)]
            Mode::RuntimeReturn => Some((RUNTIME_CRC.into(), "RF and Bluetooth application")),
            #[cfg(test)]
            Mode::ContinuousReturn => Some((CONTINUOUS_CRC.into(), "continuous RF application")),
            #[cfg(test)]
            Mode::RfReturn => Some((RF_TYPING_CRC.into(), "RF typing application")),
            Mode::BleUpdate => Some((
                BLE_PREVIOUS_CRC.into(),
                "previous Bluetooth configuration trial",
            )),
            Mode::BleReturn => Some((BLE_CONFIG_CRC.into(), "Bluetooth configuration application")),
            Mode::PagedDockReturn => {
                Some((PAGED_DOCK_CRC.into(), "dock scanner recovery application"))
            }
            Mode::PagedReturn => Some((PAGED_CRC.into(), "paged recovery application")),
            Mode::KhReturn => Some((KH_SURVEY_CRC.into(), "KeyHoarder survey application")),
            Mode::BleConfig | Mode::Paged | Mode::KhSurvey | Mode::RadioReturn => Some((
                RADIO_TRIAL_CRC.into(),
                "slot cancellation trial application",
            )),
            Mode::RadioTrial => Some((PRIOR_RADIO_CRC.into(), "Bluetooth menu trial application")),
            Mode::ExitRescue | Mode::UndoRescueUpdate => {
                Some((RESCUE_CRC.into(), "stock brightness recovery application"))
            }
            Mode::UpdateRescue => Some((
                PREVIOUS_RESCUE_CRC.into(),
                "revised strip recovery application",
            )),
            Mode::Return => Some((CAPTURE_CRC.into(), "stock capture application")),
            Mode::Rollback | Mode::BleStock | Mode::DockStock => None,
        }
    }

    fn validate(&self, plan: &Plan<'_>, digest: &str) -> Result<()> {
        if self.mode == Mode::DockStock && plan.erase_end != DOCK_END {
            return Err("Wrong dock rollback extent".into());
        }
        if self.mode == Mode::BleStock && plan.erase_end != BLE_CONFIG_END {
            return Err("Wrong Bluetooth rollback extent".into());
        }
        if plan.start != APP || digest != self.mode.digest() {
            return Err("expected the reviewed application only".into());
        }
        if matches!(self.mode, Mode::Persistence(_) | Mode::Reinstall(_))
            && (plan.start + plan.data.len() != PERSISTENCE_END
                || plan.erase_end != PERSISTENCE_ERASE_END)
        {
            return Err("persistence image bounds differ from the reviewed layout".into());
        }
        if matches!(self.mode, Mode::Reinstall(_)) && plan.crc_request() != PERSISTENCE_SOURCE {
            return Err("reinstall image differs from the installed persistence CRC".into());
        }
        let target = match self.mode {
            Mode::Upgrade | Mode::Return | Mode::ExitRescue => Some(UPGRADED),
            Mode::Rescue | Mode::UpdateRescue => Some(RESCUE_CRC),
            Mode::RadioReturn => Some(PRIOR_RADIO_CRC),
            Mode::DockReturn => Some(SLOT_DOCK_CRC),
            Mode::PagedDockReturn => Some(LIVE_DOCK_CRC),
            #[cfg(test)]
            Mode::Integrated => Some(INTEGRATED_CRC),
            #[cfg(test)]
            Mode::Runtime => Some(RUNTIME_CRC),
            #[cfg(test)]
            Mode::Continuous => Some(CONTINUOUS_CRC),
            #[cfg(test)]
            Mode::RfTyping => Some(RF_TYPING_CRC),
            #[cfg(test)]
            Mode::RfReturn
            | Mode::ContinuousReturn
            | Mode::IntegratedReturn
            | Mode::RuntimeReturn => Some(RADIO_TRIAL_CRC),
            Mode::BatteryTrace => Some(BATTERY_TRACE_CRC),
            Mode::BatteryReturn => Some(HOT_DOCK_CRC),
            Mode::Dock => Some(LIVE_DOCK_CRC),
            Mode::BleConfig | Mode::BleUpdate => Some(BLE_CONFIG_CRC),
            Mode::BleReturn => Some(RADIO_TRIAL_CRC),
            Mode::PagedDock => Some(PAGED_DOCK_CRC),
            Mode::Paged => Some(PAGED_CRC),
            Mode::KhSurvey => Some(KH_SURVEY_CRC),
            Mode::PagedReturn | Mode::KhReturn | Mode::RadioTrial => Some(RADIO_TRIAL_CRC),
            Mode::UndoRescueUpdate => Some(PREVIOUS_RESCUE_CRC),
            Mode::Capture => Some(CAPTURE_CRC),
            Mode::Survey => Some(SURVEY_CRC),
            _ => None,
        };
        let wrong_extent = match self.mode {
            Mode::BleUpdate | Mode::BleConfig | Mode::BleReturn => plan.erase_end != BLE_CONFIG_END,
            Mode::Survey => plan.erase_end != 0x44000,
            Mode::BatteryTrace
            | Mode::BatteryReturn
            | Mode::Dock
            | Mode::DockReturn
            | Mode::PagedDock
            | Mode::PagedDockReturn => plan.erase_end != DOCK_END,
            #[cfg(test)]
            Mode::Integrated | Mode::IntegratedReturn => plan.erase_end != 0x56000,
            #[cfg(test)]
            Mode::Continuous => plan.erase_end != 0x4d000,
            #[cfg(test)]
            Mode::RfTyping => plan.erase_end != 0x4d000,
            #[cfg(test)]
            Mode::RfReturn | Mode::ContinuousReturn | Mode::Runtime | Mode::RuntimeReturn => {
                plan.erase_end != 0x53000
            }
            Mode::Paged => plan.erase_end != 0x4a000,
            Mode::KhSurvey => plan.erase_end != 0x45000,
            Mode::PagedReturn | Mode::KhReturn | Mode::RadioTrial => plan.erase_end != 0x53000,
            Mode::RadioReturn => plan.erase_end != 0x53000,
            _ => plan.erase_end > PERSISTENCE_ERASE_END,
        };
        if let Some(crc) = target
            && (wrong_extent || plan.crc_request() != crc)
        {
            return Err("image differs from the pinned controller build".into());
        }
        plan.authorise(digest, 0x77000)
    }

    pub(super) fn execute(
        &self,
        port: &mut (impl Link + ?Sized),
        plan: &Plan<'_>,
        digest: &str,
        same_device: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        self.validate(plan, digest)?;
        self.preflight(port)
            .and_then(|()| same_device())
            .map_err(|e| format!("Guard failed before erase. {e}"))?;
        program(port, plan)
    }
}

fn check_args(args: &[OsString]) -> Result<(&Path, &Path, Option<&str>)> {
    let [flag, release, radio, tail @ ..] = args else {
        return Err(USAGE.into());
    };
    if flag != "--check-stock-crc"
        || [release, radio]
            .iter()
            .any(|f| f.is_empty() || f.to_string_lossy().starts_with('-'))
    {
        return Err(USAGE.into());
    }
    let path = match tail {
        [] => None,
        [flag, path]
            if flag == "--port" && !path.is_empty() && !path.to_string_lossy().starts_with('-') =>
        {
            Some(path.to_str().ok_or(USAGE)?)
        }
        _ => return Err(USAGE.into()),
    };
    Ok((release.as_ref(), radio.as_ref(), path))
}

pub fn check_stock(args: &[OsString]) -> Result<()> {
    let (release, radio, path) = check_args(args)?;
    let stock = build_image(
        &fs::read_to_string(release)?,
        &fs::read_to_string(radio)?,
        None,
    )?;
    let guard = Guard::new(Mode::Trial, &stock)?;
    println!(
        "Six CRC comparisons only. Historical N2, three MBR values, RF {} and stock {}.",
        guard.rf,
        guard.stock.crc_request()
    );
    let Some(path) = path else {
        println!("Offline preview. No device access.");
        return Ok(());
    };
    let watch = Watch::guarded(path)?;
    let mut port = transport::open(path)?;
    if Watch::guarded(path)? != watch {
        return Err("loader changed while opening".into());
    }
    guard.preflight(port.as_mut())?;
    if Watch::guarded(path)? != watch {
        return Err("loader changed during comparisons".into());
    }
    println!(
        "Matched historical N2, unique 0x77000 pointer, RF prefix and stock 2.6.0 application. No erase, upload or start sent."
    );
    Ok(())
}

/// Installed applications a CRC verified start may hand off to.
pub(super) fn known_applications(stock: &Plan<'_>) -> [(String, &'static str, Profile); 30] {
    [
        (UPGRADED.into(), "HID", Profile::Hid),
        (INSTALLED_HID.into(), "installed HID", Profile::Hid),
        (THIRD_HID.into(), "third HID", Profile::Hid),
        (SECOND_HID.into(), "second HID", Profile::Hid),
        (FIRST_HID.into(), "first HID", Profile::Hid),
        (PERSISTENCE_SOURCE.into(), "persistence", Profile::Embassy),
        (FOURTH_TRIAL.into(), "fourth trial", Profile::Embassy),
        (CAPTURE_CRC.into(), "stock capture", Profile::Hid),
        (STARTUP_RESCUE_CRC.into(), "startup recovery", Profile::Hid),
        (KEYS_RESCUE_CRC.into(), "keys recovery", Profile::Hid),
        (RIGHT_RESCUE_CRC.into(), "right recovery", Profile::Hid),
        (
            PAIRED_RESCUE_CRC.into(),
            "either half recovery",
            Profile::Hid,
        ),
        (STRIP_RESCUE_CRC.into(), "underglow recovery", Profile::Hid),
        (
            PREVIOUS_RESCUE_CRC.into(),
            "revised strip recovery",
            Profile::Hid,
        ),
        (RESCUE_CRC.into(), "stock brightness recovery", Profile::Hid),
        (
            "C0002e000,0001b9d0,5f469079#".into(),
            "first radio trial",
            Profile::Hid,
        ),
        (
            "C0002e000,0001bbe0,6c9ce380#".into(),
            "revised radio trial",
            Profile::Hid,
        ),
        (
            "C0002e000,000219d8,ce715a62#".into(),
            "first pairing trial",
            Profile::Hid,
        ),
        (
            "C0002e000,000218f8,7a2c681e#".into(),
            "passkey entry trial",
            Profile::Hid,
        ),
        (
            "C0002e000,00021be0,969eb983#".into(),
            "pairing stack fix",
            Profile::Hid,
        ),
        (
            "C0002e000,00021d18,6c42a6a8#".into(),
            "scanner reconnect trial",
            Profile::Hid,
        ),
        (
            "C0002e000,00023d40,8f331cc9#".into(),
            "instant layers trial",
            Profile::Hid,
        ),
        (
            "C0002e000,00023840,f5c2d72f#".into(),
            "first coordinated update trial",
            Profile::Hid,
        ),
        (PRIOR_RADIO_CRC.into(), "Bluetooth menu trial", Profile::Hid),
        (
            RADIO_TRIAL_CRC.into(),
            "slot cancellation trial",
            Profile::Hid,
        ),
        (
            BLE_FIRST_CRC.into(),
            "First Bluetooth configuration",
            Profile::Hid,
        ),
        (
            BLE_SAVE_CRC.into(),
            "Bluetooth save correction",
            Profile::Hid,
        ),
        (BLE_PREVIOUS_CRC.into(), "Bluetooth key fix", Profile::Hid),
        (
            BLE_CONFIG_CRC.into(),
            "Bluetooth configuration",
            Profile::Hid,
        ),
        (stock.crc_request(), "stock 2.6.0", Profile::Stock),
    ]
}

/// Compares only, then sends start when one known application matches. Never erases or writes.
pub(super) fn verified_start(
    guard: &Guard<'_>,
    port: &mut (impl Link + ?Sized),
    same_device: impl FnOnce() -> Result<()>,
) -> Result<Profile> {
    let matched = (|| {
        guard.preflight(port)?;
        for (request, name, profile) in known_applications(&guard.stock) {
            if super::exchange(port, &request, 2)? == super::Reply::Ack {
                return Ok((name, profile));
            }
        }
        Err("installed application matches no reviewed image".into())
    })()
    .and_then(|found: (&str, Profile)| same_device().map(|()| found))
    .map_err(|e| format!("Start withheld. {e}"))?;
    println!("Installed {} application confirmed.", matched.0);
    command(port, "S#", 1).map_err(|e| {
        if e.is::<super::LostStart>() {
            e
        } else {
            format!("Comparisons passed. Start unconfirmed ({e}).").into()
        }
    })?;
    Ok(matched.1)
}

fn start_args(args: &[OsString]) -> Result<(&Path, &Path, Option<&str>)> {
    let [flag, release, radio, tail @ ..] = args else {
        return Err(USAGE.into());
    };
    if flag != "--guarded-start" || !plain(Path::new(release)) || !plain(Path::new(radio)) {
        return Err(USAGE.into());
    }
    let port = match tail {
        [] => None,
        [flag, path] if flag == "--port" && plain(Path::new(path)) => {
            Some(path.to_str().ok_or(USAGE)?)
        }
        _ => return Err(USAGE.into()),
    };
    Ok((release.as_ref(), radio.as_ref(), port))
}

pub fn start(args: &[OsString]) -> Result<()> {
    let (release, radio, path) = start_args(args)?;
    let stock = build_image(
        &fs::read_to_string(release)?,
        &fs::read_to_string(radio)?,
        None,
    )?;
    let guard = Guard::new(Mode::Rollback, &stock)?;
    println!("Comparisons only, then start. No erase, upload or write.");
    println!(
        "Require historical N2 at 0x77000, matching MBR pointer and RF prefix {}.",
        guard.rf
    );
    for (request, name, _) in known_applications(&guard.stock) {
        println!("Accept the installed {name} application via {request}");
    }
    let Some(path) = path else {
        println!("Offline preview. No device access.");
        return Ok(());
    };
    let watch = Watch::guarded(path)?;
    let same_device = || {
        if Watch::guarded(path)? != watch {
            return Err("bootloader connection changed".into());
        }
        Ok(())
    };
    let mut port = transport::open(path)?;
    same_device()?;
    let result = verified_start(&guard, port.as_mut(), same_device);
    drop(port);
    let profile = match &result {
        Ok(profile) => *profile,
        Err(_) => Profile::Embassy,
    };
    check_start(result.map(|_| ()), || watch.report(profile))?;
    println!("Start acknowledged. Boot remains unverified.");
    Ok(())
}

pub fn run(args: &[OsString]) -> Result<()> {
    run_on(args, None)
}

pub(super) fn start_if_current(
    guard: &Guard<'_>,
    port: &mut (impl Link + ?Sized),
    same_device: impl FnOnce() -> Result<()>,
) -> Result<bool> {
    let checks = std::time::Instant::now();
    guard.preflight(port)?;
    identify::compare_s140(port)?;
    let application = std::time::Instant::now();
    let reply = super::exchange(port, RADIO_TRIAL_CRC, 2)?;
    println!(
        "Neuron checks took {:.2?}, including {:.2?} for the application CRC.",
        checks.elapsed(),
        application.elapsed()
    );
    if reply != super::Reply::Ack {
        return Ok(false);
    }
    same_device()?;
    command(port, "S#", 1)?;
    Ok(true)
}

pub(super) fn run_on(args: &[OsString], expected: Option<&Watch>) -> Result<()> {
    let args = parse(args, review_pin)?;
    let release = fs::read_to_string(args.release)?;
    let radio = fs::read_to_string(args.radio)?;
    let stock = build_image(&release, &radio, None)?;
    let guard = Guard::new(args.mode, &stock)?;
    let candidate;
    let plan = if let Some(path) = args.elf {
        candidate = build_image(&release, &radio, Some(&fs::read(path)?))?;
        Plan::new(APP, &candidate[APP - RF..])?
    } else {
        Plan::new(APP, guard.stock.data)?
    };
    let mut plan = plan;
    if matches!(
        args.mode,
        Mode::BatteryReturn
            | Mode::Dock
            | Mode::DockReturn
            | Mode::DockStock
            | Mode::PagedDock
            | Mode::PagedDockReturn
    ) {
        plan.erase_end = plan.erase_end.max(DOCK_END);
    }
    if matches!(args.mode, Mode::BleReturn | Mode::BleStock) {
        plan.erase_end = plan.erase_end.max(BLE_CONFIG_END);
    }
    guard.validate(&plan, args.mode.digest())?;
    println!(
        "Application only. Erase {APP:#07x}..{:#07x}, {} payload bytes, SHA256 {}, CRC32 {:08x}.",
        plan.erase_end,
        plan.data.len(),
        plan.digest(),
        plan.crc
    );
    println!("Require historical N2 at 0x77000, matching MBR pointer and RF prefix CRC32.");
    match args.mode {
        #[cfg(test)]
        Mode::RfTyping
        | Mode::Continuous
        | Mode::RfReturn
        | Mode::ContinuousReturn
        | Mode::Integrated
        | Mode::IntegratedReturn
        | Mode::Runtime
        | Mode::RuntimeReturn => {
            return Err("offline rehearsal only".into());
        }
        Mode::BatteryTrace => println!("Require hot dock firmware. Install battery diagnostics."),
        Mode::BatteryReturn => println!("Require battery diagnostics. Restore hot dock firmware."),
        Mode::Dock => println!("Require slot dock firmware. Install live dock firmware."),
        Mode::DockReturn => {
            println!("Require live dock firmware. Restore slot dock firmware.")
        }
        Mode::DockStock => println!("Restore stock across the combined Neuron trial pages."),
        Mode::BleUpdate => {
            println!("Require the Bluetooth key fix. Install compact configuration reads.")
        }
        Mode::BleConfig => println!(
            "Require the slot cancellation build. Install Bluetooth configuration for cabled halves."
        ),
        Mode::BleReturn => println!(
            "Require the Bluetooth configuration build. Return to the slot cancellation build."
        ),
        Mode::PagedDock => println!(
            "Require the combined Neuron build. Temporary scanner recovery with volatile settings."
        ),
        Mode::PagedDockReturn => println!(
            "Require the temporary scanner recovery application. Restore the combined Neuron build."
        ),
        Mode::Paged => println!(
            "Require the slot cancellation build. Temporary scanner recovery with volatile settings."
        ),
        Mode::PagedReturn => println!(
            "Require the temporary scanner recovery application. Restore the slot cancellation build."
        ),
        Mode::KhSurvey => println!(
            "Require the slot cancellation build. Temporary pairing survey with no scanner or settings writes."
        ),
        Mode::KhReturn => println!(
            "Require the temporary KeyHoarder pairing survey. Restore the slot cancellation build."
        ),
        Mode::Survey => println!(
            "Require stock 2.6.0. Use physical recovery for entry and return. Stock software entry can erase settings. The pairing survey waits for a separate host request."
        ),
        Mode::Trial => println!("Also require stock 2.6.0 application CRC32."),
        Mode::Settings => {
            println!("Also require installed Rust RC application CRC32 via {INSTALLED}.")
        }
        Mode::Persistence(_) => println!(
            "Also require the installed fourth trial application CRC32 via {FOURTH_TRIAL} and the private review pin."
        ),
        Mode::Reinstall(_) => println!(
            "Also require the same persistence application already installed via {PERSISTENCE_SOURCE} and the private review pin."
        ),
        Mode::Upgrade => println!(
            "Also require the HID application installed via {INSTALLED_HID}. Erase stays below {PERSISTENCE_ERASE_END:#07x}."
        ),
        Mode::Capture => println!(
            "Require the sixth HID application via {UPGRADED}. The controller will wait for a capture host before starting HID. No half flash writes."
        ),
        Mode::Return => println!(
            "Require the capture application via {CAPTURE_CRC}. Restore the sixth HID application."
        ),
        Mode::Rescue => println!(
            "Require the sixth HID build via {UPGRADED}. Recovery requires a separate host request and key confirmation."
        ),
        Mode::RadioTrial => {
            println!(
                "Require Bluetooth menu trial via {PRIOR_RADIO_CRC}. Install the slot cancellation trial."
            )
        }
        Mode::RadioReturn => {
            println!(
                "Require slot cancellation trial via {RADIO_TRIAL_CRC}. Restore Bluetooth menu trial."
            )
        }
        Mode::UpdateRescue => {
            println!(
                "Require revised strip recovery via {PREVIOUS_RESCUE_CRC}. Allow the stock brightness scanner."
            )
        }
        Mode::UndoRescueUpdate => {
            println!(
                "Require stock brightness recovery via {RESCUE_CRC}. Restore previous scanner recovery."
            )
        }
        Mode::ExitRescue => {
            println!(
                "Require scanner recovery via {RESCUE_CRC}. Restore the sixth HID application."
            )
        }
        Mode::BleStock => println!("Restore stock across the Bluetooth configuration trial pages."),
        Mode::Rollback => (),
    }
    match args.mode {
        Mode::BatteryTrace
        | Mode::BatteryReturn
        | Mode::Dock
        | Mode::DockReturn
        | Mode::PagedDock
        | Mode::PagedDockReturn => rehearsal::check_ble_return(&stock, &plan, DOCK_END)?,
        Mode::BleUpdate | Mode::BleConfig | Mode::BleReturn => {
            rehearsal::check_ble_return(&stock, &plan, BLE_CONFIG_END)?
        }
        Mode::DockStock | Mode::BleStock | Mode::Rollback => (),
        _ => rehearsal::rollback(&stock, &plan)?,
    }
    rehearsal::rehearse(&plan)?;
    let Some((path, digest)) = args.write else {
        println!("Offline preview. No USB checks or writes performed.");
        return Ok(());
    };
    let watch = Watch::guarded(path)?;
    let same_device = || {
        if Watch::guarded(path)? != watch {
            return Err("bootloader connection changed".into());
        }
        Ok(())
    };
    let mut port = transport::open(path)?;
    same_device()?;
    if let Some(expected) = expected {
        if expected != &watch || args.mode != Mode::RadioTrial {
            return Err("Unexpected Defy update target".into());
        }
        let check = Guard::new(Mode::Rollback, &stock)?;
        if start_if_current(&check, port.as_mut(), same_device)? {
            println!("The Neuron already matches. Start acknowledged.");
            return Ok(());
        }
    }
    if matches!(
        args.mode,
        Mode::BatteryTrace
            | Mode::BatteryReturn
            | Mode::Dock
            | Mode::DockReturn
            | Mode::DockStock
            | Mode::PagedDock
            | Mode::PagedDockReturn
    ) {
        identify::compare_s140(port.as_mut())?;
        same_device()?;
    }
    let result = guard.execute(port.as_mut(), &plan, digest, same_device);
    drop(port);
    let profile = match args.mode {
        #[cfg(test)]
        Mode::RfTyping
        | Mode::Continuous
        | Mode::RfReturn
        | Mode::ContinuousReturn
        | Mode::Integrated
        | Mode::IntegratedReturn
        | Mode::Runtime
        | Mode::RuntimeReturn => {
            unreachable!()
        }
        Mode::Rollback | Mode::BleStock | Mode::DockStock => Profile::Stock,
        Mode::BatteryTrace
        | Mode::BatteryReturn
        | Mode::Dock
        | Mode::DockReturn
        | Mode::Upgrade
        | Mode::Survey
        | Mode::BleUpdate
        | Mode::BleConfig
        | Mode::BleReturn
        | Mode::PagedDock
        | Mode::PagedDockReturn
        | Mode::Paged
        | Mode::PagedReturn
        | Mode::KhSurvey
        | Mode::KhReturn
        | Mode::Capture
        | Mode::Return
        | Mode::Rescue
        | Mode::ExitRescue
        | Mode::UpdateRescue
        | Mode::RadioTrial
        | Mode::RadioReturn
        | Mode::UndoRescueUpdate => Profile::Hid,
        _ => Profile::Embassy,
    };
    check_start(result, || watch.report(profile))?;
    println!("Application CRC32 and start acknowledged. Boot remains unverified.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand in for the private reviewed digest. The real value never enters Git.
    const REVIEWED: &str = "6a0f2f3c5b9d4e1a8c7b6d5e4f3a2b1c0d9e8f7a6b5c4d3e2f1a0b9c8d7e6f5a";

    fn words(line: &str) -> Vec<OsString> {
        line.split_whitespace().map(OsString::from).collect()
    }

    fn no_pin(_: &Path) -> Result<&'static str> {
        panic!("pin consulted outside persistence mode")
    }

    #[test]
    fn comparison_only_rejects_write_and_mixed_modes() {
        for suffix in [
            "--port",
            "--write tty hash",
            "--port tty --write tty hash",
            "--port --guarded-trial",
            "--combined",
            "--enter-bootloader stock",
            "--restore file",
            "--port tty --port tty",
        ] {
            assert!(
                check_args(&words(&format!("--check-stock-crc release radio {suffix}"))).is_err()
            );
        }
        assert!(
            check_args(&words("--check-stock-crc release radio"))
                .unwrap()
                .2
                .is_none()
        );
        assert_eq!(
            check_args(&words("--check-stock-crc release radio --port tty"))
                .unwrap()
                .2,
            Some("tty")
        );
    }

    #[test]
    fn no_options_in_place_of_input_files() {
        for line in [
            "--guarded-trial release radio --combined",
            "--guarded-trial release radio --write",
            "--guarded-rollback release --identify-crc",
            "--guarded-persistence release radio candidate",
            "--guarded-persistence release radio candidate --write",
            "--guarded-persistence release radio --combined pin",
            "--guarded-persistence release radio candidate -",
            "--guarded-persistence release radio candidate pin --combined",
        ] {
            assert!(parse(&words(line), |_| Ok(REVIEWED)).is_err(), "{line}");
        }
    }

    #[test]
    fn write_requires_the_matching_direction_and_digest() {
        for (prefix, digest, other) in [
            (
                "--guarded-dock-config release radio candidate",
                LIVE_DOCK,
                SLOT_DOCK,
            ),
            (
                "--guarded-dock-return release radio candidate",
                SLOT_DOCK,
                LIVE_DOCK,
            ),
            (
                "--guarded-battery-trace release radio candidate",
                BATTERY_TRACE,
                HOT_DOCK,
            ),
            (
                "--guarded-battery-return release radio candidate",
                HOT_DOCK,
                BATTERY_TRACE,
            ),
            ("--guarded-dock-stock release radio", STOCK, LIVE_DOCK),
            (
                "--guarded-radio-trial release radio candidate",
                RADIO_TRIAL,
                PRIOR_RADIO,
            ),
            (
                "--guarded-radio-return release radio candidate",
                PRIOR_RADIO,
                RADIO_TRIAL,
            ),
            (
                "--guarded-recovery-update release radio candidate",
                RESCUE,
                PREVIOUS_RESCUE,
            ),
            (
                "--guarded-recovery-undo release radio candidate",
                PREVIOUS_RESCUE,
                RESCUE,
            ),
            (
                "--guarded-paged-dock release radio candidate",
                PAGED_DOCK,
                LIVE_DOCK,
            ),
            (
                "--guarded-paged-dock-return release radio candidate",
                LIVE_DOCK,
                PAGED_DOCK,
            ),
            (
                "--guarded-paged release radio candidate",
                PAGED,
                RADIO_TRIAL,
            ),
            (
                "--guarded-paged-return release radio candidate",
                RADIO_TRIAL,
                PAGED,
            ),
            (
                "--guarded-kh-survey release radio candidate",
                KH_SURVEY,
                RADIO_TRIAL,
            ),
            (
                "--guarded-kh-return release radio candidate",
                RADIO_TRIAL,
                KH_SURVEY,
            ),
            ("--guarded-trial release radio candidate", TRIAL, STOCK),
            (
                "--guarded-pairing-survey release radio candidate",
                SURVEY,
                STOCK,
            ),
            (
                "--guarded-settings release radio candidate",
                SETTINGS,
                TRIAL,
            ),
            ("--guarded-rollback release radio", STOCK, TRIAL),
            (
                "--guarded-recovery-install release radio candidate",
                RESCUE,
                CAPTURE,
            ),
            (
                "--guarded-recovery-return release radio candidate",
                UPGRADE,
                RESCUE,
            ),
            (
                "--guarded-capture-install release radio candidate",
                CAPTURE,
                UPGRADE,
            ),
            (
                "--guarded-capture-return release radio candidate",
                UPGRADE,
                CAPTURE,
            ),
            (
                "--guarded-persistence release radio candidate review.pin",
                REVIEWED,
                SETTINGS,
            ),
            (
                "--guarded-reinstall release radio candidate review.pin",
                REVIEWED,
                STOCK,
            ),
        ] {
            let pin = |path: &Path| {
                assert_eq!(path, Path::new("review.pin"));
                Ok(REVIEWED)
            };
            let args = |suffix: &str| words(&format!("{prefix} {suffix}"));
            let bare = args("");
            let parsed = parse(&bare, pin).unwrap();
            assert!(parsed.write.is_none());
            assert_eq!(parsed.mode.digest(), digest);
            assert_eq!(parsed.elf.is_some(), digest != STOCK);
            assert!(
                parse(&args(&format!("--write /dev/ttyACM1 {digest}")), pin)
                    .unwrap()
                    .write
                    .is_some()
            );
            for suffix in [
                "--write",
                "--write /dev/ttyACM1",
                &format!("--write --port {digest}"),
                "--combined",
                "--identify-crc",
                "--write tty hash pointer",
                "--write /dev/ttyACM0 ed0956c860e1a564ff51bc30d43bf4f76d0cac96be768a1d41a58d1558a9e99c",
                "--write /dev/ttyACM0 42e8a2241d1202610dfccbc1b85d185cb017fb065fb74efc89a8fe9a0a74d8f5",
                &format!("--write /dev/ttyACM0 {other}"),
                &format!("--write /dev/ttyACM0 {digest} --combined"),
            ] {
                assert!(parse(&args(suffix), pin).is_err(), "{prefix} {suffix}");
            }
        }
        for line in [
            "--guarded-trial release radio candidate",
            "--guarded-settings release radio candidate",
            "--guarded-rollback release radio",
        ] {
            parse(&words(line), no_pin).unwrap();
        }
    }

    #[test]
    fn start_previews_offline_and_rejects_write_options() {
        assert_eq!(
            start_args(&words("--guarded-start release radio"))
                .unwrap()
                .2,
            None
        );
        assert_eq!(
            start_args(&words("--guarded-start release radio --port tty"))
                .unwrap()
                .2,
            Some("tty")
        );
        for suffix in [
            "--port",
            "--write tty hash",
            "--port tty --write tty hash",
            "--port tty extra",
            "--port --combined",
            "--elf file",
        ] {
            assert!(
                start_args(&words(&format!("--guarded-start release radio {suffix}"))).is_err()
            );
        }
        assert!(start_args(&words("--guarded-start --port tty")).is_err());
    }

    #[test]
    fn persistence_mode_fails_closed_on_the_review_pin() {
        let line = words("--guarded-persistence release radio candidate review.pin");
        let error = parse(&line, |_| Err("unreadable".into()))
            .err()
            .expect("pin failure must stop parsing");
        assert!(error.to_string().contains("unreadable"));
        let commitment = sha256_hex(REVIEWED.as_bytes());
        assert_eq!(review_against(REVIEWED, &commitment).unwrap(), REVIEWED);
        assert_eq!(
            review_against(&format!("{REVIEWED}\n"), &commitment).unwrap(),
            REVIEWED
        );
        assert_eq!(
            review_against(&format!("{REVIEWED}\r\n"), &commitment).unwrap(),
            REVIEWED
        );
        for text in [
            "",
            "\n",
            SETTINGS,
            TRIAL,
            STOCK,
            REVIEW_COMMITMENT,
            commitment.as_str(),
            &REVIEWED.to_uppercase(),
            &REVIEWED[..63],
            &format!("{REVIEWED}0"),
            &format!(" {REVIEWED}"),
            &format!("{REVIEWED} neuron-wireless.elf"),
            &format!("{REVIEWED}\n{REVIEWED}\n"),
            &format!("{}g", &REVIEWED[..63]),
        ] {
            assert!(review_against(text, &commitment).is_err(), "{text:?}");
        }
        for text in [REVIEWED, SETTINGS, TRIAL, STOCK, REVIEW_COMMITMENT, ""] {
            assert!(review_digest(text).is_err(), "{text:?}");
        }
        assert_eq!(REVIEW_COMMITMENT.len(), 64);
        assert!(REVIEW_COMMITMENT.bytes().all(|b| b.is_ascii_hexdigit()));
    }
}
