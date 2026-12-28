use super::{Keyboard, State, Tone, panel};
use crate::ui::{
    overlay::{Frame, Window},
    theme::Theme,
};
use config_protocol::KEY_BYTES;
use rune::{App, AppHandle, OverlayHandle, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) enum Mode {
    Off,
    Always,
    Layers,
    #[default]
    Shortcut,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Options {
    pub mode: Mode,
    pub width: u16,
    pub opacity: u16,
    pub top: bool,
    pub align: Alignment,
}

#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) enum Alignment {
    Left,
    #[default]
    Centre,
    Right,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            width: 900,
            opacity: 80,
            top: false,
            align: Alignment::Centre,
        }
    }
}

impl Options {
    pub const WIDTH: (u16, u16) = (500, 1400);
    pub const OPACITY: (u16, u16) = (10, 100);

    fn validate(&mut self) {
        self.width = self.width.clamp(Self::WIDTH.0, Self::WIDTH.1);
        self.opacity = self.opacity.clamp(Self::OPACITY.0, Self::OPACITY.1);
    }
}

#[derive(Default)]
pub(crate) struct Session {
    pub options: Options,
    file: Option<String>,
    activity: Option<Instant>,
    held: bool,
    pinned: bool,
    revision: usize,
}

impl Session {
    pub(super) fn loaded(&mut self, kb: &Keyboard, simulated: bool) {
        let Some(layout) = kb.layout else { return };
        if !simulated && self.file.is_none() {
            let name = format!("overlay-{}-{}.json", layout.vendor, layout.directory);
            self.options = panel::load(&name)
                .and_then(|json| serde_json::from_str(&json).ok())
                .unwrap_or_default();
            self.options.validate();
            self.file = Some(name);
        }
        self.held = false;
        self.edited();
    }

    pub(super) fn edited(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub(super) fn activity(&mut self) {
        if self.options.mode != Mode::Off {
            self.activity = Some(Instant::now());
        }
    }

    pub(super) fn action(&mut self, toggle: bool, held: bool) {
        if self.options.mode == Mode::Shortcut {
            self.activity();
            self.pinned ^= toggle;
            self.held = held;
        }
    }

    fn visible(&self, layer: u8, default_layer: u8) -> bool {
        match self.options.mode {
            Mode::Off => false,
            Mode::Always => true,
            Mode::Layers => layer != default_layer,
            Mode::Shortcut => self.pinned || self.held,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    id: usize,
    layer: u8,
    held: [u8; KEY_BYTES],
    revision: usize,
    options: Options,
    theme: Theme,
}

#[derive(Default)]
pub(crate) struct Desktop {
    host: Option<OverlayHandle<Window>>,
    shown: Option<Stamp>,
    focused: bool,
    preview_until: Option<f64>,
    tray: Option<Tray>,
    pending_hide: bool,
}

pub(crate) fn attach(app: App<State>) -> (App<State>, Desktop) {
    let mut app = app.on_focus(|s, focused, _| {
        s.manager.desktop.focused = focused;
        s.manager.desktop.preview_until = None;
        s.sync_overlay();
    });
    let spec = rune::OverlaySpec::new("Overlay", (900., 360.), crate::ui::overlay::view)
        .options(rune::OverlayOptions {
            display: rune::DisplayTarget::UnderPointer,
            input: rune::OverlayInput::None,
            keys: rune::KeyPolicy::None,
            ..Default::default()
        })
        .on_availability(|window, status, _| {
            if status == rune::Availability::Unavailable {
                window.app.update(|s, _| {
                    s.notify(
                        Tone::Bad,
                        "Could not show Overlay. Check whether your desktop supports overlays.",
                    );
                });
            }
        });
    let host = app.overlay(
        spec,
        Window {
            app: app.handle(),
            frame: None,
        },
    );
    (
        app,
        Desktop {
            host: Some(host),
            ..Default::default()
        },
    )
}

impl State {
    pub(crate) fn preview_overlay(&mut self, tx: &mut rune::Tx) {
        self.manager.desktop.preview_until = Some(tx.clock() + 3.);
        self.sync_overlay();
    }

    pub(crate) fn poll_overlay(&mut self, now: f64, tx: &mut rune::Tx) {
        if let Some(end) = self.manager.desktop.preview_until {
            if now >= end
                || self.page != super::Page::Preferences
                || self.ui.prefs != super::PrefsTab::Overlay
            {
                self.manager.desktop.preview_until = None;
            } else {
                tx.wake_at(end);
            }
        }
        self.sync_overlay();
    }

    pub(crate) fn change_overlay(&mut self, change: impl FnOnce(&mut Options)) {
        if self.ready().and_then(|kb| kb.layout).is_none() {
            return;
        }
        let old = self.overlay.options;
        let mut new = old;
        change(&mut new);
        new.validate();
        if new == old {
            return;
        }
        if new.mode != old.mode {
            self.overlay.held = false;
            self.overlay.pinned = false;
            self.manager.desktop.preview_until = None;
        }
        self.overlay.options = new;
        self.overlay.activity();
        if let Some(file) = &self.overlay.file
            && serde_json::to_string(&new)
                .ok()
                .and_then(|json| panel::store(file, &json))
                .is_none()
        {
            self.notify(
                Tone::Info,
                "Overlay settings will only be remembered for this session.",
            );
        }
        self.sync_overlay();
    }

    fn overlay_source(&self) -> Option<(Stamp, &Keyboard)> {
        let preview = self.manager.desktop.preview_until.is_some();
        if self.manager.desktop.focused && !preview {
            return None;
        }
        self.sessions()
            .filter_map(|session| {
                let kb = session.ready()?;
                kb.layout?;
                let layer = kb.active_layer?;
                let overlay = &session.overlay;
                let visible = if preview {
                    session.id == self.id
                } else {
                    overlay.visible(layer, kb.default_layer)
                };
                if session.flash.busy() || !visible {
                    return None;
                }
                let stamp = Stamp {
                    id: session.id,
                    layer,
                    held: kb.held,
                    revision: overlay.revision,
                    options: overlay.options,
                    theme: self.manager.appearance,
                };
                Some((overlay.activity, stamp, kb))
            })
            .max_by_key(|(activity, ..)| *activity)
            .map(|(_, stamp, kb)| (stamp, kb))
    }

    pub(crate) fn sync_overlay(&mut self) {
        let desktop = &self.manager.desktop;
        let Some(host) = &desktop.host else { return };
        let previous = desktop.shown;
        let Some((stamp, kb)) = self.overlay_source() else {
            if previous.is_some() {
                host.hide();
                self.manager.desktop.shown = None;
            }
            return;
        };
        if previous == Some(stamp) {
            return;
        }
        if previous.is_some_and(|old| {
            Stamp {
                held: stamp.held,
                ..old
            } == stamp
        }) {
            host.update(move |window, _| {
                if let Some(frame) = &mut window.frame {
                    frame.held(stamp.held);
                }
            });
        } else {
            let frame = Frame::new(kb, stamp.layer, stamp.options, stamp.theme);
            if previous.is_none_or(|old| old.id != stamp.id || old.options != stamp.options) {
                frame.place(host);
            }
            host.update(move |window, _| window.frame = Some(frame));
        }
        if previous.is_none() {
            host.show();
        }
        self.manager.desktop.shown = Some(stamp);
    }

    pub(crate) fn hide_to_tray(&mut self) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        if self.manager.desktop.tray.is_none() {
            match tray(handle.clone()) {
                Ok(tray) => self.manager.desktop.tray = Some(tray),
                Err(_) => {
                    self.notify(
                        Tone::Info,
                        "No system tray available. Minimise KeyHoarder instead.",
                    );
                    return;
                }
            }
        }
        if let Some(tray) = &self.manager.desktop.tray {
            match tray.host_shown() {
                Some(true) => handle.hide(),
                Some(false) => self.notify(
                    Tone::Info,
                    "No system tray available. Minimise KeyHoarder instead.",
                ),
                None => self.manager.desktop.pending_hide = true,
            }
        }
    }
}

fn tray(handle: AppHandle<State>) -> Result<Tray, rune::TrayError> {
    let icon =
        TrayIcon::from_png_resized(include_bytes!(concat!(env!("OUT_DIR"), "/icon.png")), 44)?;
    let spec = TraySpec::new("com.keyhoarder.configurator", "KeyHoarder", icon).menu(vec![
        TrayItem::action("open", "Open KeyHoarder"),
        TrayItem::action("quit", "Quit KeyHoarder"),
    ]);
    Tray::new(spec, move |event| match event {
        TrayEvent::Activate { token: Some(token) } => handle.activate(token),
        TrayEvent::Activate { .. } => handle.open(),
        TrayEvent::Menu(id) if id == "open" => handle.open(),
        TrayEvent::Menu(id) if id == "quit" => handle.quit(),
        TrayEvent::HostChanged(shown) => handle.update(move |s, _| {
            if std::mem::take(&mut s.manager.desktop.pending_hide) {
                s.hide_to_tray();
            } else if !shown
                && let Some(app) = &s.handle
                && !app.is_visible()
            {
                app.open();
            }
        }),
        _ => {}
    })
}
