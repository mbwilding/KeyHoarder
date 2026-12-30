use crate::update::FirmwareStatus;
use config_protocol::Side;
pub use firmware_bundle::Versions;
use keyboards::{Component, Keyboard, Report};
use semver::Version;
pub(crate) fn keyboard_version(side: Side) -> Option<Version> {
    if side.link() != Some(config_protocol::Link::Cable) {
        return None;
    }
    let [major, minor, patch] = keyboards::component_parts(side.version?)?;
    Some(Version::new(major, minor, patch))
}
#[derive(Debug)]
pub struct Status {
    pub component: &'static Component,
    pub primary: bool,
    pub side: Option<Side>,
    pub installed: Option<Version>,
    pub available: Option<Version>,
    pub state: FirmwareStatus,
}

pub fn statuses(
    board: &'static Keyboard,
    device: &config_client::Device,
    sides: Option<[Side; 2]>,
    versions: &Versions,
) -> Vec<Status> {
    board
        .firmware
        .iter()
        .flat_map(|f| f.components.iter().map(move |c| (f, c)))
        .map(|(f, c)| {
            let installed = match c.part.report {
                Report::Controller => device.version.parse().ok(),
                Report::Board if f.board == device.board => device.version.parse().ok(),
                Report::Board => None,
                Report::Side(index) => sides
                    .as_ref()
                    .and_then(|s| s.get(index))
                    .and_then(|side| keyboard_version(*side)),
            };
            let primary = match c.part.report {
                Report::Controller => true,
                Report::Board => f.board == device.board,
                Report::Side(_) => false,
            };
            let side = if let Report::Side(i) = c.part.report {
                sides.and_then(|s| s.get(i).copied())
            } else {
                None
            };
            Status::new(c, installed, versions, primary, side)
        })
        .collect()
}

impl Status {
    pub fn new(
        component: &'static Component,
        installed: Option<Version>,
        versions: &Versions,
        primary: bool,
        side: Option<Side>,
    ) -> Self {
        let available = versions.get(component.artifact).cloned();
        let state = match (&installed, &available) {
            (_, None) => FirmwareStatus::Unavailable,
            (None, Some(v)) => FirmwareStatus::Unknown(v.clone()),
            (Some(current), Some(v)) => FirmwareStatus::compare(&current.to_string(), v.clone()),
        };

        Self {
            component,
            primary,
            side,
            installed,
            available,
            state,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::{Flash, Progress, Step};
    use keyboards::{Build, Part};
    const fn module(id: &'static str, label: &'static str) -> Part {
        Part {
            id,
            label,
            report: Report::Board,
            build: Build::Application,
            rename: None,
        }
    }
    static PARTS: [Component; 3] = [
        Component {
            part: &module("core", "Processor"),
            artifact: "reef-core",
        },
        Component {
            part: &module("dial", "Dial"),
            artifact: "reef-input",
        },
        Component {
            part: &module("pad", "Pad"),
            artifact: "reef-input",
        },
    ];

    #[test]
    fn fictional_installer_tracks_three_modules_with_two_independent_images() {
        use firmware_bundle::{Bundle, Target, Validate};
        struct Reef(Vec<Vec<u8>>);
        impl Validate for Reef {
            fn validate(_: Target, files: Vec<Vec<u8>>) -> Result<Self, String> {
                if files != [b"cpu".to_vec(), b"input".to_vec()] {
                    return Err("Invalid module image".into());
                }
                Ok(Self(files))
            }
        }
        static BUILDS: [keyboards::Firmware; 1] = [keyboards::Firmware {
            artifact: "reef-core",
            components: &PARTS,
            ..keyboards::ZSA_VOYAGER_CLASSIC.firmware[0]
        }];
        static REEF: Keyboard = Keyboard {
            vendor: "paperbark",
            model: "reef",
            firmware: &BUILDS,
            ..keyboards::ZSA_VOYAGER_CLASSIC
        };
        let target = Target {
            keyboard: &REEF,
            firmware: &BUILDS[0],
            profile: BUILDS[0].first_install.unwrap(),
        };
        let method = crate::workflow::Method::Package(target);
        assert_eq!(method.components().count(), 3);
        assert_eq!(method.artifacts(), ["reef-core", "reef-input"]);
        let files = vec![b"cpu".to_vec(), b"input".to_vec()];
        let bundle = Bundle::<Reef>::from_files(target, files.clone()).unwrap();
        assert_eq!(bundle.payload(target).unwrap().0, files);
        assert!(Bundle::<Reef>::from_files(target, vec![b"cpu".to_vec()]).is_err());
        assert!(
            Bundle::<Reef>::from_files(target, vec![b"input".to_vec(), b"cpu".to_vec()]).is_err()
        );
        let mut versions = Versions::default();
        versions.0.insert("reef-core", Version::new(2, 0, 0));
        versions.0.insert("reef-input", Version::new(1, 2, 1));
        let installed = [
            Some(Version::new(2, 0, 0)),
            Some(Version::new(1, 1, 0)),
            None,
        ];
        let statuses: Vec<_> = PARTS
            .iter()
            .zip(installed)
            .map(|(part, v)| Status::new(part, v, &versions, false, None))
            .collect();
        assert_eq!(statuses[0].state, FirmwareStatus::Current);
        assert_eq!(
            statuses[1].state,
            FirmwareStatus::Update(Version::new(1, 2, 1))
        );
        assert_eq!(
            statuses[2].state,
            FirmwareStatus::Unknown(Version::new(1, 2, 1))
        );
        let mut progress = Progress::default();
        for (index, step) in [(2, Step::Checking), (1, Step::Updated), (2, Step::Current)] {
            progress.record(&Flash::Component {
                part: PARTS[index].part,
                step,
            });
        }
        assert_eq!(progress.step("core"), None);
        assert_eq!(progress.step("pad"), Some(Step::Current));
        assert_eq!(progress.step("dial"), Some(Step::Updated));
    }
}
