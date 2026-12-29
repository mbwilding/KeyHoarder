use super::{State, Tone, panel};
use clap::Parser;
use rune::{LoginItemOptions, LoginItemStatus as Status};

#[cfg(target_os = "linux")]
mod linux;

pub(crate) const APP_ID: &str = "com.keyhoarder.configurator";

#[derive(Parser)]
#[command(name = crate::brand::NAME, about = tr!("cli.about"))]
pub(crate) struct Args {
    #[arg(
        long,
        help = tr!("cli.start_hidden")
    )]
    pub start_in_tray: bool,
    #[arg(long, help = tr!("cli.allow_multiple"))]
    pub allow_multiple: bool,
    #[arg(long, hide = true)]
    pub login: bool,
    #[arg(allow_hyphen_values = true, hide = true)]
    pub rune: Vec<String>,
}

const TRAY: &str = "login-tray";
const CLOSE_TO_TRAY: &str = "close-to-tray";
const OPEN_EDITOR: &str = "open-single-keyboard";

impl Args {
    pub fn should_run(&self) -> bool {
        if self.allow_multiple
            || rune::is_headless()
            || self.rune.iter().any(|arg| arg == "--list-scenes")
            || rune::single_instance(APP_ID)
        {
            return true;
        }
        if !self.login
            && option_env!("KEYHOARDER_DESKTOP_RELEASE") == Some("1")
            && let Err(error) = update(None, true)
        {
            eprintln!("Could not refresh the login entry. {error}");
        }
        false
    }

    pub fn hidden(&self) -> bool {
        self.start_in_tray || (self.login && tray_preference())
    }
}

fn tray_preference() -> bool {
    panel::load(TRAY).as_deref() == Some("true")
}

pub(crate) struct Startup {
    pub open_editor: bool,
    pub status: Option<Status>,
    pub tray: bool,
    pub close_to_tray: bool,
    pub busy: bool,
}

impl Default for Startup {
    fn default() -> Self {
        Self {
            open_editor: true,
            status: None,
            tray: false,
            close_to_tray: false,
            busy: false,
        }
    }
}

fn options() -> LoginItemOptions {
    let options = LoginItemOptions::new()
        .app_id(APP_ID)
        .display_name(crate::brand::NAME);
    #[cfg(target_os = "macos")]
    return options.macos_agent_plist("com.keyhoarder.configurator.login.plist");
    #[cfg(not(target_os = "macos"))]
    options.arg("--login")
}

fn registration(change: Option<bool>) -> Result<Status, String> {
    let opts = options();
    let status = rune::login_item::status_with(&opts);
    #[cfg(target_os = "linux")]
    if !rune::is_headless()
        && std::env::var_os("RUNE_LOGIN_ITEM").is_none()
        && !status.is_enabled()
        && let Some(result) = linux::registration(change)
    {
        return result;
    }
    match change {
        Some(enabled) => {
            rune::login_item::set_enabled_with(enabled, &opts).map_err(|e| e.to_string())
        }
        None => Ok(status),
    }
}

fn update(change: Option<bool>, manual: bool) -> Result<Status, String> {
    let mut status = registration(change)?;
    if status.is_enabled() && !cfg!(target_os = "macos") && !rune::is_headless() {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        #[cfg(target_os = "linux")]
        let exe = linux::executable(exe);
        let path = exe.to_string_lossy();
        let previous = panel::load("login-executable");
        if manual
            && change.is_none()
            && previous.as_deref().is_some_and(|old| old != path)
            && option_env!("KEYHOARDER_DESKTOP_RELEASE") == Some("1")
        {
            status = registration(Some(true))?;
        } else if change.is_none() {
            return Ok(status);
        }
        if panel::store("login-executable", &path).is_none() {
            return Err(tr!("startup.could_not_remember_the_startup_executable").into());
        }
    }
    Ok(status)
}

impl State {
    pub(crate) fn load_startup(&mut self, manual: bool) {
        if self.handle.is_none() {
            return;
        }
        self.manager.startup.open_editor = panel::load(OPEN_EDITOR).as_deref() != Some("false");
        self.manager.startup.tray = tray_preference();
        self.manager.startup.close_to_tray = panel::load(CLOSE_TO_TRAY).as_deref() == Some("true");
        self.update_startup(None, manual);
    }

    fn update_startup(&mut self, change: Option<bool>, manual: bool) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        if self.manager.startup.busy {
            return;
        }
        self.manager.startup.busy = true;
        std::thread::spawn(move || {
            let result = update(change, manual);
            handle.update(move |s, _| {
                s.manager.startup.busy = false;
                match result {
                    Ok(status) => s.manager.startup.status = Some(status),
                    Err(e) => s.notify(
                        Tone::Bad,
                        tr!("startup.could_not_update_startup_settings_e", e = e),
                    ),
                }
            });
        });
    }

    pub(crate) fn toggle_login(&mut self) {
        let enabled = self.manager.startup.status == Some(Status::Enabled);
        self.update_startup(Some(!enabled), false);
    }

    fn toggle_preference(&mut self, key: &str, field: fn(&mut Startup) -> &mut bool) {
        let value = field(&mut self.manager.startup);
        *value = !*value;
        if self.handle.is_some() && panel::store(key, &value.to_string()).is_none() {
            self.notify(
                Tone::Info,
                tr!("startup.this_preference_will_only_apply_to_the"),
            );
        }
    }

    pub(crate) fn toggle_open_editor(&mut self) {
        self.toggle_preference(OPEN_EDITOR, |s| &mut s.open_editor);
    }

    pub(crate) fn toggle_login_tray(&mut self) {
        self.toggle_preference(TRAY, |s| &mut s.tray);
    }

    pub(crate) fn toggle_close_to_tray(&mut self) {
        self.toggle_preference(CLOSE_TO_TRAY, |s| &mut s.close_to_tray);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launch_flags_preserve_rune_arguments() {
        let args = Args::parse_from(["app", "--start-in-tray", "--snap", "test.png"]);
        assert!(args.hidden());
        assert_eq!(args.rune, ["--snap", "test.png"]);
        assert!(!Args::parse_from(["app"]).hidden());
        assert!(Args::parse_from(["app", "--login"]).login);
        let extra = Args::parse_from(["app", "--allow-multiple", "--start-in-tray"]);
        assert!(extra.allow_multiple && extra.hidden());
        assert!(extra.should_run());
        assert!(!Args::parse_from(["app"]).allow_multiple);
    }
}
