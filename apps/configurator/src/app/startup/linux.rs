use super::Status;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

const UNIT: &str = "com.keyhoarder.configurator.service";
const HEADER: &str = "# Managed by KeyHoarder\n";

pub(super) fn executable(fallback: PathBuf) -> PathBuf {
    env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or(fallback)
}

fn active(target: &str) -> bool {
    Command::new("systemctl")
        .args(["--user", "is-active", "--quiet", target])
        .output()
        .is_ok_and(|o| o.status.success())
}

pub(super) fn registration(change: Option<bool>) -> Option<Result<Status, String>> {
    let root = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))?;
    let dir = root.join("systemd/user");
    let unit = dir.join(UNIT);
    let link = dir.join("graphical-session.target.wants").join(UNIT);
    if !unit.exists() && (change != Some(true) || !use_systemd()) {
        return None;
    }
    let result = manage(&unit, &link, change);
    if result.is_ok() && change.is_some() {
        let _ = Command::new("systemctl")
            .args(["--user", "daemon-reload"])
            .output();
    }
    Some(result.map_err(|e| e.to_string()))
}

fn use_systemd() -> bool {
    !Path::new("/.flatpak-info").exists()
        && active("graphical-session.target")
        && !active("xdg-desktop-autostart.target")
        && Command::new("systemctl")
            .args(["--user", "show-environment"])
            .output()
            .is_ok_and(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .any(|s| s.starts_with("WAYLAND_DISPLAY=") || s.starts_with("DISPLAY="))
            })
}

fn service(path: &Path) -> io::Result<String> {
    let exe = path
        .to_str()
        .filter(|s| path.is_absolute() && !s.contains(char::is_control))
        .ok_or_else(|| io::Error::other(tr!("startup.path")))?;
    let exe = exe
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%")
        .replace('$', "$$");
    Ok(format!(
        "{HEADER}[Unit]\nDescription=KeyHoarder\nPartOf=graphical-session.target\nAfter=graphical-session-pre.target\n\n[Service]\nExecStart=\"{exe}\" --login\n"
    ))
}

fn manage(unit: &Path, link: &Path, change: Option<bool>) -> io::Result<Status> {
    if unit.try_exists()? && !fs::read_to_string(unit)?.starts_with(HEADER) {
        return Err(io::Error::other(tr!("startup.service")));
    }
    let enabled = link.is_symlink() && fs::read_link(link)? == unit;
    if !enabled && (link.is_symlink() || link.try_exists()?) {
        return Err(io::Error::other(tr!("startup.entry")));
    }
    match change {
        None => {
            return Ok(if enabled {
                Status::Enabled
            } else {
                Status::Disabled
            });
        }
        Some(true) => {
            let contents = service(&executable(env::current_exe()?))?;
            fs::create_dir_all(link.parent().unwrap())?;
            let temp = unit.with_extension(format!("{}.tmp", std::process::id()));
            fs::write(&temp, contents)?;
            fs::rename(temp, unit)?;
            if !enabled {
                std::os::unix::fs::symlink(unit, link)?;
            }
        }
        Some(false) => {
            if enabled {
                fs::remove_file(link)?;
            }
            fs::remove_file(unit)?;
        }
    }
    Ok(if change == Some(true) {
        Status::Enabled
    } else {
        Status::Disabled
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn user_service_round_trip() {
        let dir = env::temp_dir().join(format!("keyhoarder-login-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let unit = dir.join(UNIT);
        let link = dir.join("graphical-session.target.wants").join(UNIT);
        for (change, status) in [
            (Some(true), Status::Enabled),
            (None, Status::Enabled),
            (Some(false), Status::Disabled),
            (None, Status::Disabled),
        ] {
            assert_eq!(manage(&unit, &link, change).unwrap(), status);
        }
        fs::remove_dir(link.parent().unwrap()).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn versioned_paths_are_quoted() {
        assert!(
            service(Path::new("/apps/50% $A/KeyHoarder-0.1.57.AppImage"))
                .unwrap()
                .contains("ExecStart=\"/apps/50%% $$A/KeyHoarder-0.1.57.AppImage\" --login")
        );
    }
}
