use super::{State, install};
#[cfg(any(target_arch = "wasm32", test))]
use crate::platform::Os;
use firmware_installer::{Hosted, Package, desktop_filename};
use semver::Version;

const RELEASES: &str = "https://github.com/mbwilding/KeyHoarder/releases";
#[cfg(not(target_arch = "wasm32"))]
const PREFERENCE: &str = "desktop-updates";

#[derive(Default)]
pub(crate) struct Updates {
    pub enabled: bool,
    pub latest: Option<Version>,
    next_check: f64,
}

impl Updates {
    pub fn load() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let enabled = super::panel::load(PREFERENCE).map_or_else(
            || option_env!("KEYHOARDER_DESKTOP_RELEASE") == Some("1"),
            |value| value == "true",
        );
        #[cfg(target_arch = "wasm32")]
        let enabled = true;
        Self {
            enabled: enabled && Package::hosted(),
            ..Self::default()
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn available(&self) -> Option<&Version> {
        let v = self.latest.as_ref()?;
        (self.enabled && [v.major, v.minor, v.patch] > keyboards::VERSION_PARTS).then_some(v)
    }

    pub fn download(&self) -> (String, String) {
        let Some(version) = &self.latest else {
            return (tr!("updates.desktop_downloads").into(), RELEASES.into());
        };
        #[cfg(target_arch = "wasm32")]
        let system = browser_system();
        #[cfg(not(target_arch = "wasm32"))]
        let system = Some((std::env::consts::OS, std::env::consts::ARCH));
        download_for(version, system)
    }
}

fn download_for(version: &Version, system: Option<(&str, &str)>) -> (String, String) {
    if let Some((os, arch)) = system
        && let Some(file) = desktop_filename(os, arch, &version.to_string())
        && let Some((_, extension)) = file.rsplit_once('.')
    {
        let system = match os {
            "macos" => "macOS",
            "windows" => "Windows",
            _ => "Linux",
        };
        return (
            tr!(
                "updates.download_desktop",
                system = system,
                version = version,
                extension = extension
            ),
            format!("{RELEASES}/download/v{version}/{file}"),
        );
    }
    (
        tr!("updates.desktop_downloads").into(),
        format!("{RELEASES}/tag/v{version}"),
    )
}

#[cfg(any(target_arch = "wasm32", test))]
fn identify(agent: &str) -> Option<(&'static str, &'static str)> {
    let ua = agent.to_ascii_lowercase();
    if ["android", "iphone", "ipad", "mobile", "cros"]
        .iter()
        .any(|s| ua.contains(s))
    {
        return None;
    }
    match Os::from_user_agent(&ua) {
        Os::Mac => Some(("macos", "aarch64")),
        Os::Windows if ua.contains("win64") || ua.contains("x64") => Some(("windows", "x86_64")),
        Os::Linux if ua.contains("linux") && ua.contains("x86_64") => Some(("linux", "x86_64")),
        _ => None,
    }
}

#[cfg(target_arch = "wasm32")]
fn browser_system() -> Option<(&'static str, &'static str)> {
    static SYSTEM: std::sync::OnceLock<Option<(&str, &str)>> = std::sync::OnceLock::new();
    *SYSTEM.get_or_init(|| identify(&web_sys::window()?.navigator().user_agent().ok()?))
}

impl State {
    pub(crate) fn poll_updates(&mut self, now: f64, tx: &mut rune::Tx) {
        let updates = &mut self.manager.updates;
        if !updates.enabled {
            return;
        }
        if now >= updates.next_check
            && let Some(handle) = self.handle.clone()
        {
            updates.next_check = now + 86_400.;
            install::run(move || async move {
                if let Some(version) = Hosted::desktop_version().await {
                    handle.update(move |s, _| {
                        if s.manager.updates.enabled {
                            s.manager.updates.latest = Some(version);
                        }
                    });
                }
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        tx.wake_at(updates.next_check);
        #[cfg(target_arch = "wasm32")]
        let _ = tx;
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn toggle_updates(&mut self) {
        let enabled = !self.manager.updates.enabled;
        self.manager.updates = Updates {
            enabled,
            ..Default::default()
        };
        if self.handle.is_some() && super::panel::store(PREFERENCE, &enabled.to_string()).is_none()
        {
            self.notify(
                super::Tone::Info,
                tr!("updates.this_update_preference_could_only_be_saved"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_downloads_match_the_published_file_names() {
        let version = Version::new(0, 1, 57);
        for (agent, system, suffix) in [
            (
                "Windows NT 10.0; Win64; x64",
                "Windows",
                "windows-x86_64.exe",
            ),
            ("X11; Linux x86_64", "Linux", "linux-x86_64.AppImage"),
            (
                "Macintosh; Intel Mac OS X 10_15_7",
                "macOS",
                "macos-universal.dmg",
            ),
        ] {
            let (help, url) = download_for(&version, identify(agent));
            let extension = suffix.rsplit_once('.').unwrap().1;
            assert!(help.contains(crate::brand::NAME));
            assert!(help.contains(system));
            assert!(help.contains("0.1.57"));
            assert!(help.contains(&format!(".{extension}")));
            assert_eq!(
                url,
                format!("{RELEASES}/download/v0.1.57/KeyHoarder-0.1.57-{suffix}")
            );
        }
        let (fallback, releases) = Updates::default().download();
        assert!(fallback.contains("GitHub"));
        assert_eq!(releases, RELEASES);
        for agent in [
            "Android; Linux x86_64",
            "iPhone like Mac OS X",
            "Linux aarch64",
            "CrOS x86_64",
            "unknown",
        ] {
            let (help, url) = download_for(&version, identify(agent));
            assert_eq!(help, fallback);
            assert_eq!(url, format!("{RELEASES}/tag/v0.1.57"));
        }
    }
}
