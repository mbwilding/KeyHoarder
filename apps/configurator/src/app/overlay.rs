use super::{Keyboard, State, Tone, panel};
use crate::model::{
    keycode::{self, Action},
    macros::Step,
};
use crate::ui::{
    overlay::{self as ui, Content, Frame, Pane, Window},
    theme::Theme,
};
use config_protocol::KEY_BYTES;
use rune::{App, AppHandle, OverlayHandle, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};
use std::time::{Duration, Instant};

pub(crate) mod input;
mod options;
mod outputs;
mod screens;
pub(crate) use options::*;
use outputs::{Slot, Surface};
pub(crate) use screens::ScreenLayouts;

#[cfg(target_os = "linux")]
mod mango;
#[cfg(test)]
mod tests;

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
    held: bool,
    toggle: bool,
    input: input::Input,
    baseline: bool,
    bindings: std::cell::OnceCell<Vec<LayerBindings>>,
    previous_layer: Option<u8>,
    entry_keys: Option<[u8; KEY_BYTES]>,
    revision: usize,
}

impl Session {
    pub(super) fn loaded(&mut self) {
        self.input = Default::default();
        self.baseline = false;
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

    pub(super) fn keys_changed(&mut self, kb: &Keyboard, held: [u8; KEY_BYTES], options: Options) {
        if kb.held != held {
            self.entry_keys.get_or_insert(held);
            self.activity();
            if self.baseline
                && options.enabled
                && (options.active(View::Speed) || options.active(View::Keys))
            {
                self.input
                    .update(kb, held, Instant::now(), options.speed, options.keys);
            }
        }
        self.baseline = true;
    }

    pub(super) fn activity(&mut self) {
        self.activity = Some(Instant::now());
    }

    pub(super) fn action(&mut self, toggle: bool, held: bool) {
        self.activity();
        self.toggle ^= toggle || (held && !self.held);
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
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    id: usize,
    layer: u8,
    held: [u8; KEY_BYTES],
    revision: usize,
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

impl Pane {
    fn new() -> Self {
        Self {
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

    fn advance(&mut self, now: Instant, tx: &mut rune::Tx) -> Option<Instant> {
        let fade = self.fade?;
        let start = fade.start?;
        let (alpha, remaining) = fade.sample(now.saturating_duration_since(start));
        self.alpha.set(alpha);
        if remaining.is_zero() {
            self.fade = None;
            return (fade.to == 0.).then_some(start);
        }
        tx.wake_after(Duration::ZERO);
        None
    }
}

impl Window {
    fn new(app: AppHandle<State>) -> Self {
        Self {
            app,
            panes: View::ALL.map(|_| Pane::new()),
        }
    }

    fn advance(&mut self, now: Instant, tx: &mut rune::Tx) {
        for (i, pane) in self.panes.iter_mut().enumerate() {
            if let Some(start) = pane.advance(now, tx) {
                self.app.update(move |s, _| {
                    if s.manager.desktop.slots[i].fading == Some(start) {
                        s.manager.desktop.slots[i].finished = true;
                        s.sync_overlay();
                    }
                });
            }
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

enum TrayRequest {
    Hide,
    Close,
}

#[derive(Default)]
pub(crate) struct Desktop {
    pub options: Options,
    pub selected: View,
    pub editor: ui::editor::EditorState,
    pub background_edit: [Option<rune_kit::Hsv>; 3],
    #[cfg(target_os = "linux")]
    cursor: Option<std::sync::mpsc::Sender<()>>,
    pointer: Option<Result<rune::DesktopPointerSubscription, rune::DesktopPointerError>>,
    screen_generation: u64,
    cursor_output: Option<u64>,
    monitor_ids: Vec<u64>,
    layouts: Layouts,
    layout_screen: Option<u64>,
    pub displays: Vec<rune::Display>,
    surfaces: Vec<Surface>,
    slots: [Slot; 3],
    preview_until: Option<f64>,
    deadline: Option<Instant>,
    tray: Option<Tray>,
    pending_hide: Option<TrayRequest>,
    menu: Option<(bool, KeyMode, &'static str, usize)>,
}

pub(crate) fn attach(app: App<State>, hidden: bool) -> (App<State>, Desktop, bool) {
    let mut app = app.on_close_request(|s, tx| {
        s.close_window(tx);
        rune::CloseResponse::Defer
    });
    let handle = app.handle();
    app = app.on_displays(move |_, displays| {
        let displays = displays.to_vec();
        handle.update(move |s, _| s.overlay_displays(displays));
    });

    let surfaces = [
        "keyhoarder-overlay",
        "keyhoarder-overlay-2",
        "keyhoarder-overlay-3",
    ]
    .into_iter()
    .map(|name| {
        let spec = rune::OverlaySpec::new(name, (900., 360.), crate::ui::overlay::view)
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

        Surface::new(host)
    })
    .collect();
    let (options, layouts) = load_options();
    let tray = hidden
        .then(|| tray(app.handle(), options).ok())
        .flatten()
        .filter(|t| t.host_shown() != Some(false));
    let hidden = tray.is_some();
    if hidden {
        app = app.windowless();
    }
    (
        app,
        Desktop {
            surfaces,
            options,
            layouts,
            tray,
            ..Default::default()
        },
        hidden,
    )
}

impl State {
    pub(crate) fn preview_overlay(&mut self, tx: &mut rune::Tx) {
        let end = tx.clock() + 3.;
        self.manager.desktop.preview_until = Some(end);
        tx.wake_at(end);
        self.sync_overlay();
    }

    pub(crate) fn cancel_overlay_preview(&mut self) {
        if self.manager.desktop.preview_until.take().is_some() {
            self.sync_overlay();
        }
    }

    pub(crate) fn poll_overlay(&mut self, now: f64, tx: &mut rune::Tx) {
        if let Some(end) = self.manager.desktop.preview_until {
            if now >= end || self.ui.desktop_panel != Some(super::DesktopPanel::Overlay) {
                self.manager.desktop.preview_until = None;
            } else {
                tx.wake_at(end);
            }
        }
        self.sync_overlay();
    }

    pub(crate) fn toggle_overlay(&mut self) {
        self.change_overlay(|o| {
            if !o.any() {
                o.mode = Mode::Always;
            }
            o.enabled = !o.enabled;
        });
    }

    pub(crate) fn change_overlay(&mut self, change: impl FnOnce(&mut Options)) {
        let old = self.manager.desktop.options;
        let mut new = old;
        change(&mut new);
        if View::ALL
            .into_iter()
            .any(|v| !old.active(v) && new.active(v))
        {
            new.enabled = true;
        }
        new.validate();
        if new == old {
            return;
        }
        for session in std::iter::once(&mut self.overlay)
            .chain(self.manager.others.iter_mut().map(|s| &mut s.overlay))
        {
            if !new.enabled || (new.keys.mode == KeyMode::Off && new.speed.mode == SpeedMode::Off) {
                session.input = Default::default();
            } else {
                if new.speed.mode == SpeedMode::Off
                    || new.speed.calculation != old.speed.calculation
                {
                    session.input.clear_speed();
                }
                if new.keys.mode != old.keys.mode {
                    session.input.clear_keys();
                }
            }
        }
        let desktop = &mut self.manager.desktop;
        if new.keys.mode != old.keys.mode {
            desktop.slots[View::Keys.index()].finished = true;
        }
        if new.enabled != old.enabled
            || new.mode != old.mode
            || new.keys.mode != old.keys.mode
            || new.speed.mode != old.speed.mode
        {
            desktop.preview_until = None;
        }
        desktop.options = new;
        self.save_overlay();
        self.refresh_overlay(!old.enabled && old.any() && new.enabled);
    }

    pub(crate) fn save_overlay(&mut self) {
        if self.handle.is_some()
            && self
                .manager
                .desktop
                .layouts
                .saved(self.manager.desktop.options)
                .ok()
                .and_then(|json| panel::store(FILE, &json))
                .is_none()
        {
            self.notify(
                Tone::Info,
                tr!("overlay.overlay_settings_will_only_be_remembered_for"),
            );
        }
    }

    fn overlay_source(&self) -> Option<(Stamp, &Keyboard)> {
        let d = &self.manager.desktop;
        let options = &d.options;
        let preview =
            d.preview_until.is_some() && (d.selected == View::Layer || options.active(View::Layer));
        if !preview && !options.enabled {
            return None;
        }
        self.layer_source(preview)
    }

    pub(crate) fn sample_keyboard(&self) -> Option<&Keyboard> {
        self.layer_source(true).map(|(_, kb)| kb)
    }

    fn layer_source(&self, preview: bool) -> Option<(Stamp, &Keyboard)> {
        let options = &self.manager.desktop.options;
        self.sessions()
            .filter_map(|session| {
                let kb = session.ready()?;
                kb.layout?;
                let layer = kb.active_layer?;
                let overlay = &session.overlay;
                if session.flash.busy() || !(preview || overlay.visible(options, layer, kb)) {
                    return None;
                }
                let stamp = Stamp {
                    id: session.id,
                    layer,
                    held: if preview { [0; KEY_BYTES] } else { kb.held },
                    revision: overlay.revision,
                };
                Some((overlay.activity, stamp, kb))
            })
            .max_by_key(|(activity, ..)| *activity)
            .map(|(_, stamp, kb)| (stamp, kb))
    }

    pub(crate) fn sync_overlay(&mut self) {
        self.refresh_overlay(false);
    }

    fn refresh_overlay(&mut self, restoring: bool) {
        let now = Instant::now();
        let options = self.manager.desktop.options;
        let mut toggle = false;
        for session in std::iter::once(&mut self.overlay)
            .chain(self.manager.others.iter_mut().map(|s| &mut s.overlay))
        {
            toggle ^= std::mem::take(&mut session.toggle);
            if options.enabled && options.active(View::Keys) {
                session.input.expire(now, options.keys);
            }
        }
        if toggle {
            self.toggle_overlay();
            return;
        }
        self.sync_surfaces(now, restoring);
        self.schedule_overlay(now);
        self.track_overlay_screen();
        let desktop = &self.manager.desktop;
        let Some(tray) = &desktop.tray else { return };
        let status = self.overlay_status();
        let menu = (
            options.enabled,
            options.keys.mode,
            status,
            crate::i18n::LANGUAGE.locale(),
        );
        if desktop.menu != Some(menu) {
            tray.set_menu(tray_menu(options, status));
            self.manager.desktop.menu = Some(menu);
        }
    }

    fn schedule_overlay(&mut self, now: Instant) {
        const TIMER: rune::WakeKey = rune::WakeKey::new(1);
        let Some(handle) = &self.handle else { return };
        let d = &self.manager.desktop;
        let deadline = d.next_wake(self, now).map(|wait| now + wait);
        if d.deadline == deadline {
            return;
        }
        self.manager.desktop.deadline = deadline;
        handle.update_if(move |s, tx| {
            if s.manager.desktop.deadline == deadline {
                if let Some(due) = deadline {
                    tx.wake_after_key(TIMER, due.saturating_duration_since(Instant::now()));
                } else {
                    tx.cancel_wake(TIMER);
                }
            }
            false
        });
    }

    fn overlay_status(&self) -> &'static str {
        let d = &self.manager.desktop;
        if !d.options.enabled {
            return tr!("overlay.disabled");
        }
        if d.surfaces
            .iter()
            .any(|s| s.visible && s.host.availability() == rune::Availability::Unavailable)
        {
            return tr!("overlay.overlay_unavailable");
        }
        if let Some(name) = d
            .slots
            .iter()
            .filter_map(|slot| slot.source())
            .find_map(|id| {
                self.sessions()
                    .find(|s| s.id == id)?
                    .ready()?
                    .layout
                    .map(|l| l.display_name)
            })
        {
            return name;
        }
        if !self.overlay_available() {
            return tr!("overlay.waiting_for_a_keyboard");
        }
        if d.slots.iter().any(|slot| slot.delay.0.is_some()) {
            return tr!("overlay.waiting_for_the_show_delay");
        }
        if d.options.mode == Mode::Layers
            && !d.options.active(View::Speed)
            && !d.options.active(View::Keys)
        {
            return tr!("overlay.waiting_for_a_layer_change");
        }
        tr!("overlay.hidden")
    }

    pub(crate) fn overlay_available(&self) -> bool {
        self.sessions().any(|s| {
            s.ready()
                .is_some_and(|kb| kb.layout.is_some() && kb.active_layer.is_some())
        })
    }

    pub(crate) fn close_window(&mut self, tx: &mut rune::Tx) {
        if self.manager.startup.close_to_tray {
            self.request_tray(TrayRequest::Close);
        } else {
            tx.quit();
        }
    }

    pub(crate) fn hide_to_tray(&mut self) {
        self.request_tray(TrayRequest::Hide);
    }

    fn request_tray(&mut self, request: TrayRequest) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let desktop = &mut self.manager.desktop;
        if desktop.tray.is_none() {
            desktop.tray = tray(handle.clone(), desktop.options).ok();
        }
        match desktop.tray.as_ref().map(Tray::host_shown) {
            Some(Some(true)) => {
                handle.hide();
                self.cancel_overlay_preview();
            }
            Some(None) => desktop.pending_hide = Some(request),
            _ if matches!(request, TrayRequest::Close) => {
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

fn tray_menu(options: Options, status: &str) -> Vec<TrayItem> {
    let mut items = vec![
        TrayItem::action("overlay-status", status).enabled(false),
        TrayItem::Separator,
        TrayItem::check("overlay-master", tr!("overlay.enabled"), options.enabled),
    ];
    if options.keys.mode != KeyMode::Off {
        items.push(TrayItem::action(
            "overlay-hide-keys",
            tr!("overlay.disable_keys"),
        ));
    }
    let mode = if options.enabled {
        tr!("overlay.on")
    } else {
        tr!("overlay.off")
    };
    vec![
        TrayItem::action("open", tr!("tray.open")),
        TrayItem::submenu(tr!("tray.overlay_mode", mode = mode), items),
        TrayItem::Separator,
        TrayItem::action("quit", tr!("tray.quit")),
    ]
}

fn tray(handle: AppHandle<State>, options: Options) -> Result<Tray, rune::TrayError> {
    let icon =
        TrayIcon::from_png_resized(include_bytes!(concat!(env!("OUT_DIR"), "/icon.png")), 44)?;
    let spec = TraySpec::new(super::startup::APP_ID, crate::brand::NAME, icon)
        .menu(tray_menu(options, tr!("overlay.waiting_for_a_keyboard")));
    Tray::new(spec, move |event| match event {
        TrayEvent::Activate { token: Some(token) } => handle.activate(token),
        TrayEvent::Activate { .. } => handle.open(),
        TrayEvent::Menu(id) if id == "open" => handle.open(),
        TrayEvent::Menu(id) if id == "quit" => handle.quit(),
        TrayEvent::Menu(id) if id == "overlay-master" => handle.update(|s, _| s.toggle_overlay()),
        TrayEvent::Menu(id) if id == "overlay-hide-keys" => {
            handle.update(|s, _| s.change_overlay(|o| o.keys.mode = KeyMode::Off))
        }
        TrayEvent::HostChanged(shown) => handle.update(move |s, _| {
            if let Some(request) = s.manager.desktop.pending_hide.take() {
                s.request_tray(request);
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
