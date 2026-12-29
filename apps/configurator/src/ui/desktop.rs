use super::{
    components::{
        Icon,
        controls::{self, Scroll},
        surface,
    },
    theme::Palette,
};
use crate::app::{DesktopPanel, State};
use rune::{El, col, row};

impl DesktopPanel {
    pub(crate) const ALL: [Self; 2] = [Self::Overlay, Self::App];

    pub(super) fn key(self) -> &'static str {
        match self {
            Self::App => "app-settings",
            Self::Overlay => "overlay-settings",
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::App => tr!("app.app_settings"),
            Self::Overlay => tr!("overlay.overlay"),
        }
    }

    pub(super) fn width(self) -> f32 {
        match self {
            Self::App => 850.,
            Self::Overlay => 1600.,
        }
    }

    pub(super) fn icon(self) -> Icon {
        match self {
            Self::App => Icon::AppSettings,
            Self::Overlay => Icon::Layers,
        }
    }

    pub(super) fn button(self, p: &Palette, compact: bool) -> El {
        let action = if compact {
            controls::tool
        } else {
            controls::outline
        };
        action(p, self.key(), self.title(), true, move |s: &mut State| {
            s.open_panel(self)
        })
    }

    pub(super) fn body(self, s: &State, p: &Palette, height: f32) -> El {
        match self {
            Self::App => col()
                .key("app-settings/body")
                .shrink()
                .min_h(0.)
                .w_full()
                .child(app_settings(s, p))
                .vertical(p),
            Self::Overlay => super::overlay::settings(s, p, height),
        }
    }
}

fn app_settings(s: &State, p: &Palette) -> El {
    let theme = row()
        .items_center()
        .gap(12.)
        .child(surface::setting_name(
            p,
            tr!("actions.theme"),
            tr!("devices.follow_the_system_appearance_or_choose_a"),
            p.text,
        ))
        .child(controls::appearance(s, p, 148.));
    let editor = controls::check(
        p,
        "open-single-keyboard",
        tr!("devices.open_editor_for_one_keyboard"),
        tr!("devices.open_the_layout_automatically_when_only_one"),
        s.manager.startup.open_editor,
        true,
        State::toggle_open_editor,
    );
    let general = row()
        .w_full()
        .items_center()
        .flex_wrap()
        .gap(16.)
        .child(theme)
        .child(editor)
        .children(update_preference(s, p))
        .children(controls::desktop_release(s, p, "settings-download"));
    let startup = col()
        .gap(10.)
        .child(
            row()
                .w_full()
                .items_center()
                .flex_wrap()
                .gap(10.)
                .children(startup_preferences(s, p))
                .child(controls::check(
                    p,
                    "close-to-tray",
                    tr!("devices.close_to_tray"),
                    tr!("devices.close_to_tray_help"),
                    s.manager.startup.close_to_tray,
                    true,
                    State::toggle_close_to_tray,
                )),
        )
        .child(surface::note(
            p,
            tr!("devices.use_start_in_tray_to_start_hidden"),
        ));
    col()
        .w_full()
        .gap(16.)
        .child(surface::card(p, tr!("devices.general"), general))
        .child(surface::card(p, tr!("devices.startup_and_tray"), startup))
}

fn startup_preferences(s: &State, p: &Palette) -> Option<El> {
    use rune::LoginItemStatus as Status;
    let startup = &s.manager.startup;
    let status = startup.status?;
    let enabled = status.is_enabled();
    let (available, hint) = match status {
        Status::Unsupported | Status::NotFound => {
            (false, tr!("devices.start_at_login_is_unavailable_on_this"))
        }
        Status::RequiresApproval => (false, tr!("devices.allow_startup")),
        _ => (true, tr!("devices.start_at_login_help")),
    };
    let choices = if crate::ui::room() < 340. {
        col().w_full()
    } else {
        row().items_center().flex_wrap()
    };
    Some(
        choices
            .gap(10.)
            .child(controls::check(
                p,
                "start-at-login",
                tr!("devices.start_at_login"),
                hint,
                enabled,
                available && !startup.busy,
                State::toggle_login,
            ))
            .child(controls::check(
                p,
                "login-tray",
                tr!("devices.start_in_tray"),
                tr!("devices.enable_start_at_login_to_launch_with"),
                enabled && startup.tray,
                enabled && !startup.busy,
                State::toggle_login_tray,
            )),
    )
}

fn update_preference(s: &State, p: &Palette) -> Option<El> {
    firmware_installer::Package::hosted().then(|| {
        controls::check(
            p,
            "desktop-updates",
            tr!("devices.check_for_app_updates"),
            &tr!("devices.updates_help", version = keyboards::VERSION),
            s.manager.updates.enabled,
            true,
            State::toggle_updates,
        )
    })
}
