use super::{Keyboard, State, Tone, panel};
use crate::model::{
    keycode::{self, Action},
    macros::Step,
};
use crate::ui::{
    overlay::{Frame, Window},
    theme::Theme,
};
use config_protocol::KEY_BYTES;
use rune::{App, AppHandle, OverlayHandle, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
mod mango;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    Off,
    Always,
    Layers,
    Shortcut,
}

impl Mode {
    pub const ALL: [Self; 4] = [Self::Off, Self::Always, Self::Layers, Self::Shortcut];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => tr!("overlay.off"),
            Self::Always => tr!("overlay.always"),
            Self::Layers => tr!("overlay.other_layers"),
            Self::Shortcut => tr!("overlay.on_key"),
        }
    }

    pub fn id(self) -> String {
        format!("overlay/{self:?}")
    }
}

#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) enum Background {
    Theme,
    #[serde(untagged)]
    Custom([u8; 3]),
    #[default]
    #[serde(untagged)]
    None,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Options {
    pub mode: Mode,
    pub width_percent: u16,
    pub opacity: u16,
    pub background: Background,
    pub show_delay_ms: u16,
    pub fade_in_ms: u16,
    pub fade_out_ms: u16,
    pub include_persistent: bool,
    pub show_focused: bool,
    pub primary_display: bool,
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
            width_percent: 20,
            opacity: 85,
            background: Background::None,
            show_delay_ms: 0,
            fade_in_ms: 0,
            fade_out_ms: 0,
            include_persistent: false,
            show_focused: false,
            primary_display: false,
            top: false,
            align: Alignment::Centre,
        }
    }
}

impl Options {
    pub const MAX_DELAY_MS: u16 = 5000;
    pub const MAX_FADE_MS: u16 = 1000;
    pub const WIDTH: (u16, u16) = (10, 100);
    pub const OPACITY: (u16, u16) = (10, 100);

    fn from_saved(json: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct Saved {
            width: Option<u16>,
            #[serde(flatten)]
            options: Options,
        }
        let Saved { width, mut options } = serde_json::from_str(json).ok()?;
        if let Some(legacy) = width {
            // The old scale used 4500 units for a full screen.
            options.width_percent = ((u32::from(legacy) + 22) / 45) as u16;
        }
        options.validate();
        Some(options)
    }

    fn validate(&mut self) {
        self.fade_in_ms = self.fade_in_ms.min(Self::MAX_FADE_MS);
        self.fade_out_ms = self.fade_out_ms.min(Self::MAX_FADE_MS);
        self.show_delay_ms = self.show_delay_ms.min(Self::MAX_DELAY_MS);
        self.width_percent = self.width_percent.clamp(Self::WIDTH.0, Self::WIDTH.1);
        self.opacity = self.opacity.clamp(Self::OPACITY.0, Self::OPACITY.1);
    }
}

const FILE: &str = "overlay.json";

fn load_options() -> Options {
    let legacy = || {
        keyboards::ALL
            .iter()
            .filter_map(|kb| {
                let name = format!("overlay-{}-{}.json", kb.vendor, kb.directory);
                let modified = panel::path(&name)?.metadata().ok()?.modified().ok()?;
                Some((modified, name))
            })
            .max()
            .and_then(|(_, name)| panel::load(&name))
    };
    panel::load(FILE)
        .or_else(legacy)
        .as_deref()
        .and_then(Options::from_saved)
        .unwrap_or_default()
}

#[derive(Default)]
struct LayerBindings {
    persistent: bool,
    holds: Vec<usize>,
}

impl LayerBindings {
    fn from_layout(kb: &Keyboard) -> Vec<Self> {
        let mut layers: Vec<Self> = (0..kb.layers()).map(|_| Self::default()).collect();
        let mut record = |code, position| match keycode::decode(code) {
            Action::LayerLock(layer) | Action::LayerToggle(layer) => {
                if let Some(target) = layers.get_mut(usize::from(layer)) {
                    target.persistent = true;
                }
            }
            Action::LayerShift(layer) | Action::TapHoldLayer { layer, .. } => {
                if let Some(target) = layers.get_mut(usize::from(layer))
                    && let Some(pos) = position
                {
                    target.holds.push(pos);
                }
            }
            _ => {}
        };
        let keys = kb
            .keys
            .iter()
            .enumerate()
            .map(|(index, &code)| (code, Some(index)));
        let chords = kb
            .chords
            .iter()
            .filter(|c| c.enabled && c.complete())
            .map(|c| (c.action, None));
        for (code, index) in keys.chain(chords) {
            if code < keycode::LAYER_TOGGLE || code == keycode::TRANSPARENT {
                continue;
            }
            for action in kb.slots(code).into_iter().filter(|&a| a != keycode::NO_KEY) {
                if let Action::Macro(id) = keycode::decode(action) {
                    if let Some(steps) = kb.macros.get(usize::from(id)) {
                        for step in steps {
                            if let Step::Down(code) | Step::Tap(code) = step {
                                record(*code, None);
                            }
                        }
                    }
                } else {
                    record(action, index);
                }
            }
        }
        layers
    }

    fn temporary(&self, kb: &Keyboard, session: &Session) -> bool {
        !self.persistent
            || self.holds.iter().any(|&index| {
                let pos = index % kb.positions();
                let from = session.previous_layer.unwrap_or(kb.default_layer);
                let origin = index / kb.positions();
                let matches = origin == usize::from(from)
                    || (origin == 0 && kb.key(from, pos) == keycode::TRANSPARENT);
                matches
                    && kb.is_held(pos)
                    && session.entry_keys.is_none_or(|keys| {
                        config_protocol::key_bit(kb.device.rows, kb.device.columns, pos)
                            .is_some_and(|(byte, mask)| keys[byte] & mask != 0)
                    })
            })
    }
}

#[derive(Default)]
pub(crate) struct Session {
    activity: Option<Instant>,
    triggered: Option<Instant>,
    held: bool,
    pinned: bool,
    bindings: std::cell::OnceCell<Vec<LayerBindings>>,
    previous_layer: Option<u8>,
    entry_keys: Option<[u8; KEY_BYTES]>,
    revision: usize,
}

impl Session {
    pub(super) fn loaded(&mut self) {
        self.held = false;
        self.previous_layer = None;
        self.entry_keys = None;
        self.activity.get_or_insert_with(Instant::now);
        self.edited();
    }

    pub(super) fn edited(&mut self) {
        self.bindings.take();
        self.revision = self.revision.wrapping_add(1);
    }

    pub(super) fn layer_changed(&mut self, previous: Option<u8>) {
        self.previous_layer = previous;
        self.entry_keys = None;
        self.activity();
    }

    pub(super) fn keys_changed(&mut self, held: [u8; KEY_BYTES]) {
        self.entry_keys.get_or_insert(held);
        self.activity();
    }

    pub(super) fn activity(&mut self) {
        self.activity = Some(Instant::now());
    }

    pub(super) fn action(&mut self, toggle: bool, held: bool) {
        self.activity();
        if toggle || held {
            self.triggered = self.activity;
        }
        self.pinned ^= toggle;
        self.held = held;
    }

    fn visible(&self, options: &Options, layer: u8, kb: &Keyboard) -> bool {
        match options.mode {
            Mode::Off => false,
            Mode::Always => true,
            Mode::Layers => {
                layer != kb.default_layer
                    && (options.include_persistent
                        || self
                            .bindings
                            .get_or_init(|| LayerBindings::from_layout(kb))
                            .get(usize::from(layer))
                            .is_some_and(|bindings| bindings.temporary(kb, self)))
            }
            Mode::Shortcut => self.pinned || self.held,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    preview: bool,
    locale: usize,
    id: usize,
    layer: u8,
    held: [u8; KEY_BYTES],
    revision: usize,
    options: Options,
    theme: Theme,
}

#[derive(Clone, Copy)]
pub(crate) struct Fade {
    start: Option<Instant>,
    from: f32,
    to: f32,
    duration: Duration,
}

impl Fade {
    fn sample(self, elapsed: Duration) -> (f32, Duration) {
        let remaining = self.duration.saturating_sub(elapsed);
        if remaining.is_zero() {
            return (self.to, Duration::ZERO);
        }
        let fraction = remaining.as_secs_f32() / self.duration.as_secs_f32();
        (self.to + (self.from - self.to) * fraction, remaining)
    }
}

impl Window {
    fn new(app: AppHandle<State>) -> Self {
        Self {
            app,
            frame: None,
            fade: None,
            alpha: rune::Live::new(1.),
        }
    }

    fn animate(&mut self, start: Option<Instant>, to: f32, ms: u16, tx: &mut rune::Tx) {
        if ms == 0 {
            self.fade = None;
            self.alpha.set(to);
            return;
        }
        self.fade = Some(Fade {
            start,
            from: self.alpha.get(),
            to,
            duration: Duration::from_millis(ms.into()),
        });
        if start.is_some() {
            tx.wake_after(Duration::ZERO);
        }
    }

    fn prepare_reveal(&mut self, ms: u16, tx: &mut rune::Tx) {
        // Prime the renderer above Rune's culling threshold but below half an 8 bit alpha step.
        if ms > 0 {
            self.alpha.set(1. / 512.);
        }
        self.animate(None, 1., ms, tx);
    }

    fn begin_reveal(&mut self, now: Instant, tx: &mut rune::Tx) {
        if let Some(fade) = &mut self.fade
            && fade.start.is_none()
        {
            fade.start = Some(now);
            tx.wake_after(Duration::ZERO);
        }
    }

    fn reset_fade(&mut self) {
        self.fade = None;
        self.alpha.set(1.);
    }

    fn advance(&mut self, now: Instant, tx: &mut rune::Tx) {
        let Some(fade) = self.fade else { return };
        let Some(start) = fade.start else { return };
        let (alpha, remaining) = fade.sample(now.saturating_duration_since(start));
        self.alpha.set(alpha);
        if remaining.is_zero() {
            self.fade = None;
            if fade.to == 0. {
                self.app.update(move |s, _| {
                    if s.manager
                        .desktop
                        .fading
                        .is_some_and(|(requested, _)| requested == start)
                    {
                        s.hide_overlay();
                        s.sync_overlay();
                    }
                });
            }
        } else {
            tx.wake_after(Duration::ZERO);
        }
    }
}

#[derive(Default)]
struct ShowDelay(Option<(usize, Instant)>);

impl ShowDelay {
    fn waiting(&mut self, source: Option<usize>, delay_ms: u16, now: Instant) -> Option<Duration> {
        let Some(id) = source.filter(|_| delay_ms > 0) else {
            self.0 = None;
            return None;
        };
        let delay = Duration::from_millis(delay_ms.into());
        let start = match self.0 {
            Some((old, start)) if old == id => start,
            _ => {
                self.0 = Some((id, now));
                now
            }
        };
        delay
            .checked_sub(now.duration_since(start))
            .filter(|d| !d.is_zero())
    }
}

#[derive(Default)]
pub(crate) struct Desktop {
    pub options: Options,
    #[cfg(target_os = "linux")]
    cursor: Option<std::sync::mpsc::Sender<()>>,
    displays: Vec<rune::Display>,
    pub background_edit: Option<rune_kit::Hsv>,
    host: Option<OverlayHandle<Window>>,
    shown: Option<Stamp>,
    fading: Option<(Instant, u16)>,
    delay: ShowDelay,
    focused: bool,
    preview_until: Option<f64>,
    tray: Option<Tray>,
    pending_hide: bool,
    menu: Option<(Mode, &'static str, usize)>,
}

impl Desktop {
    fn place(&self) {
        if let Some(host) = &self.host {
            host.set_follow_pointer(!self.options.primary_display);
            host.set_display(crate::ui::overlay::display_target(
                self.options.primary_display,
                None,
                &self.displays,
            ));
        }
    }
}

pub(crate) fn attach(app: App<State>, hidden: bool) -> (App<State>, Desktop, bool) {
    let mut app = app.on_focus(|s, focused, _| {
        s.manager.desktop.focused = focused;
        s.manager.desktop.preview_until = None;
        s.sync_overlay();
    });
    app = app.on_close_request(|s, tx| {
        if s.manager.startup.close_to_tray {
            s.hide_to_tray();
        } else {
            tx.quit();
        }
        rune::CloseResponse::Defer
    });
    app = app.on_visibility(|s, visible, _| {
        if !visible {
            s.manager.desktop.focused = false;
            s.sync_overlay();
        }
    });
    let handle = app.handle();
    app = app.on_displays(move |_, displays| {
        let displays = displays.to_vec();
        handle.update(move |s, _| s.overlay_displays(displays));
    });
    let spec = rune::OverlaySpec::new("keyhoarder-overlay", (900., 360.), crate::ui::overlay::view)
        .poll(|window, _, tx| {
            window.advance(Instant::now(), tx);
            false
        })
        .options(rune::OverlayOptions {
            placement: Some(rune::OverlayPlacement::FullScreen),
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
                        tr!("overlay.could_not_show_overlay_check_whether_your"),
                    );
                });
            }
        });
    let host = app.overlay(spec, Window::new(app.handle()));
    let options = load_options();
    let tray = hidden
        .then(|| tray(app.handle(), options.mode).ok())
        .flatten()
        .filter(|t| t.host_shown() != Some(false));
    let hidden = tray.is_some();
    if hidden {
        app = app.windowless();
    }
    (
        app,
        Desktop {
            host: Some(host),
            options,
            tray,
            ..Default::default()
        },
        hidden,
    )
}

impl State {
    pub(crate) fn preview_overlay(&mut self, tx: &mut rune::Tx) {
        self.manager.desktop.preview_until = Some(tx.clock() + 3.);
        self.sync_overlay();
    }

    pub(crate) fn poll_overlay(&mut self, now: f64, tx: &mut rune::Tx) {
        if let Some(end) = self.manager.desktop.preview_until {
            if now >= end || !self.ui.app_settings {
                self.manager.desktop.preview_until = None;
            } else {
                tx.wake_at(end);
            }
        }
        self.sync_overlay();
        let desktop = &self.manager.desktop;
        if let Some((_, start)) = desktop.delay.0 {
            tx.wake_after(
                Duration::from_millis(desktop.options.show_delay_ms.into())
                    .saturating_sub(start.elapsed()),
            );
        }
    }

    pub(crate) fn change_overlay(&mut self, change: impl FnOnce(&mut Options)) {
        let old = self.manager.desktop.options;
        let mut new = old;
        change(&mut new);
        new.validate();
        if new == old {
            return;
        }
        if new.mode != old.mode {
            for session in std::iter::once(&mut self.overlay)
                .chain(self.manager.others.iter_mut().map(|s| &mut s.overlay))
            {
                session.held = false;
                session.pinned = false;
            }
            self.manager.desktop.preview_until = None;
        }
        if new.mode != old.mode || new.show_delay_ms != old.show_delay_ms {
            self.manager.desktop.delay = ShowDelay::default();
        }
        self.manager.desktop.options = new;
        if new.primary_display != old.primary_display {
            self.manager.desktop.place();
        }
        if self.handle.is_some()
            && serde_json::to_string(&new)
                .ok()
                .and_then(|json| panel::store(FILE, &json))
                .is_none()
        {
            self.notify(
                Tone::Info,
                tr!("overlay.overlay_settings_will_only_be_remembered_for"),
            );
        }
        self.sync_overlay();
    }

    pub(crate) fn overlay_displays(&mut self, displays: Vec<rune::Display>) {
        let desktop = &mut self.manager.desktop;
        if desktop.displays != displays {
            desktop.displays = displays;
            desktop.place();
            #[cfg(target_os = "linux")]
            {
                desktop.cursor = None;
                self.follow_cursor();
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn follow_cursor(&mut self) {
        let desktop = &mut self.manager.desktop;
        if desktop.options.primary_display || desktop.shown.is_none() || desktop.displays.len() < 2
        {
            desktop.cursor = None;
        } else if desktop.cursor.is_none()
            && let Some(handle) = &self.handle
        {
            desktop.cursor = mango::watch(handle.clone());
        }
    }

    fn overlay_source(&self) -> Option<(Stamp, &Keyboard)> {
        let preview = self.manager.desktop.preview_until.is_some();
        let options = self.manager.desktop.options;
        if self.manager.desktop.focused
            && !options.show_focused
            && self.handle.as_ref().is_none_or(|h| h.is_visible())
            && !preview
        {
            return None;
        }
        self.sessions()
            .filter_map(|session| {
                let kb = session.ready()?;
                kb.layout?;
                let layer = kb.active_layer?;
                let overlay = &session.overlay;
                let visible = preview || overlay.visible(&options, layer, kb);
                if session.flash.busy() || !visible {
                    return None;
                }
                let stamp = Stamp {
                    preview,
                    locale: crate::i18n::LANGUAGE.locale(),
                    id: session.id,
                    layer,
                    held: kb.held,
                    revision: overlay.revision,
                    options,
                    theme: self.manager.appearance,
                };
                let priority = if !preview && options.mode == Mode::Shortcut {
                    overlay.triggered
                } else {
                    overlay.activity
                };
                Some((priority, stamp, kb))
            })
            .max_by_key(|(activity, ..)| *activity)
            .map(|(_, stamp, kb)| (stamp, kb))
    }

    pub(crate) fn sync_overlay(&mut self) {
        self.sync_overlay_window();
        #[cfg(target_os = "linux")]
        self.follow_cursor();
        let desktop = &self.manager.desktop;
        let Some(tray) = &desktop.tray else { return };
        let mode = desktop.options.mode;
        let status = self.overlay_status();
        let menu = (mode, status, crate::i18n::LANGUAGE.locale());
        if desktop.menu != Some(menu) {
            tray.set_menu(tray_menu(mode, status));
            self.manager.desktop.menu = Some(menu);
        }
    }

    fn overlay_status(&self) -> &'static str {
        let desktop = &self.manager.desktop;
        if desktop.options.mode == Mode::Off {
            return tr!("overlay.disabled");
        }
        if desktop
            .host
            .as_ref()
            .is_some_and(|host| host.availability() == rune::Availability::Unavailable)
        {
            return tr!("overlay.overlay_unavailable");
        }
        if let Some(shown) = desktop.shown
            && let Some(layout) = self
                .sessions()
                .find(|s| s.id == shown.id)
                .and_then(|s| s.ready()?.layout)
        {
            return layout.display_name;
        }
        if desktop.focused && !desktop.options.show_focused {
            return tr!("overlay.hidden_while_focused");
        }
        if desktop.delay.0.is_some() {
            return tr!("overlay.waiting_for_the_show_delay");
        }
        if !self.overlay_available() {
            return tr!("overlay.waiting_for_a_keyboard");
        }
        match desktop.options.mode {
            Mode::Shortcut => tr!("overlay.waiting_for_the_overlay_key"),
            Mode::Layers => tr!("overlay.waiting_for_a_layer_change"),
            _ => tr!("overlay.hidden"),
        }
    }

    pub(crate) fn overlay_available(&self) -> bool {
        self.sessions().any(|s| {
            s.ready()
                .is_some_and(|kb| kb.layout.is_some() && kb.active_layer.is_some())
        })
    }

    fn hide_overlay(&mut self) {
        let desktop = &mut self.manager.desktop;
        if let Some(host) = &desktop.host {
            host.hide();
            desktop.fading = None;
            host.update(|window, tx| {
                window.reset_fade();
                tx.settle();
            });
        }
        desktop.shown = None;
    }

    fn sync_overlay_window(&mut self) {
        if self.manager.desktop.host.is_none() {
            return;
        }
        if self.manager.desktop.shown.is_none() && self.manager.desktop.options.show_delay_ms != 0 {
            let id = self
                .overlay_source()
                .and_then(|(stamp, _)| (!stamp.preview).then_some(stamp.id));
            let desktop = &mut self.manager.desktop;
            let first = desktop.delay.0.map(|(id, _)| id) != id;
            if let Some(wait) =
                desktop
                    .delay
                    .waiting(id, desktop.options.show_delay_ms, Instant::now())
            {
                if first && let Some(app) = &self.handle {
                    app.update(move |_, tx| tx.wake_after(wait));
                }
                return;
            }
            desktop.delay = ShowDelay::default();
        }
        let desktop = &self.manager.desktop;
        let Some(host) = &desktop.host else { return };
        let previous = desktop.shown;
        let Some((stamp, kb)) = self.overlay_source() else {
            let Some(old) = previous else { return };
            let options = desktop.options;
            if options.mode == Mode::Off
                || old.options.mode != options.mode
                || (desktop.focused && !options.show_focused && !old.preview)
                || options.fade_out_ms == 0
                || !self
                    .sessions()
                    .any(|s| s.id == old.id && !s.flash.busy() && s.ready().is_some())
            {
                self.hide_overlay();
            } else if desktop
                .fading
                .is_none_or(|(_, ms)| ms != options.fade_out_ms)
            {
                let start = Instant::now();
                host.update_if(move |window, tx| {
                    window.animate(Some(start), 0., options.fade_out_ms, tx);
                    false
                });
                self.manager.desktop.fading = Some((start, options.fade_out_ms));
            }
            return;
        };
        let opening = desktop.fading.is_some() || previous.is_none();
        if opening || previous.is_some_and(|old| old.options.fade_in_ms != stamp.options.fade_in_ms)
        {
            host.update_if(move |window, tx| {
                if previous.is_none() {
                    window.prepare_reveal(stamp.options.fade_in_ms, tx);
                } else if opening || window.fade.is_some() {
                    window.animate(Some(Instant::now()), 1., stamp.options.fade_in_ms, tx);
                }
                false
            });
        }
        if previous == Some(stamp) {
            self.manager.desktop.fading = None;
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

            host.update(move |window, tx| {
                if previous.is_some_and(|old| old.id != stamp.id || old.layer != stamp.layer) {
                    tx.settle();
                }
                window.frame = Some(frame);
            });
        }
        if previous.is_none() {
            desktop.place();
            host.show();
            if stamp.options.fade_in_ms > 0 {
                host.after_committed(|window, _, tx| {
                    tx.live_only();
                    window.begin_reveal(Instant::now(), tx);
                });
            }
        }
        self.manager.desktop.fading = None;
        self.manager.desktop.shown = Some(stamp);
    }

    pub(crate) fn hide_to_tray(&mut self) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let desktop = &mut self.manager.desktop;
        if desktop.tray.is_none() {
            desktop.tray = tray(handle.clone(), desktop.options.mode).ok();
        }
        match desktop.tray.as_ref().map(Tray::host_shown) {
            Some(Some(true)) => {
                handle.hide();
                desktop.focused = false;
                desktop.preview_until = None;
                self.sync_overlay();
            }
            Some(None) => desktop.pending_hide = true,
            _ if self.manager.startup.close_to_tray => {
                self.manager.startup.close_to_tray = false;
                self.notify(
                    Tone::Info,
                    tr!("overlay.no_system_tray_available_close_again_to"),
                );
            }
            _ => self.notify(Tone::Info, tr!("overlay.no_tray_minimise")),
        }
    }
}

fn tray_menu(mode: Mode, status: &str) -> Vec<TrayItem> {
    let mut items = vec![
        TrayItem::action("overlay-status", status).enabled(false),
        TrayItem::Separator,
    ];
    items.extend(Mode::ALL.map(|m| TrayItem::check(m.id(), m.label(), m == mode)));
    vec![
        TrayItem::action("open", tr!("tray.open")),
        TrayItem::submenu(tr!("tray.overlay_mode", mode = mode.label()), items),
        TrayItem::Separator,
        TrayItem::action("quit", tr!("tray.quit")),
    ]
}

fn tray(handle: AppHandle<State>, mode: Mode) -> Result<Tray, rune::TrayError> {
    let icon =
        TrayIcon::from_png_resized(include_bytes!(concat!(env!("OUT_DIR"), "/icon.png")), 44)?;
    let spec = TraySpec::new(super::startup::APP_ID, crate::brand::NAME, icon)
        .menu(tray_menu(mode, tr!("overlay.waiting_for_a_keyboard")));
    Tray::new(spec, move |event| match event {
        TrayEvent::Activate { token: Some(token) } => handle.activate(token),
        TrayEvent::Activate { .. } => handle.open(),
        TrayEvent::Menu(id) if id == "open" => handle.open(),
        TrayEvent::Menu(id) if id == "quit" => handle.quit(),
        TrayEvent::Menu(id) => {
            if let Some(mode) = Mode::ALL.into_iter().find(|m| m.id() == id) {
                handle.update(move |s, _| s.change_overlay(|o| o.mode = mode));
            }
        }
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
