use super::panel;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum View {
    #[default]
    Layer,
    Speed,
    Keys,
}

impl View {
    pub const ALL: [Self; 3] = [Self::Layer, Self::Speed, Self::Keys];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Layer => tr!("overlay.layer_view"),
            Self::Speed => tr!("overlay.typing_speed"),
            Self::Keys => tr!("overlay.keystrokes"),
        }
    }
}

#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    Off,
    #[serde(alias = "Shortcut")]
    Always,
    Layers,
}

impl Mode {
    pub const ALL: [Self; 3] = [Self::Off, Self::Always, Self::Layers];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => tr!("overlay.off"),
            Self::Always => tr!("overlay.always"),
            Self::Layers => tr!("overlay.other_layers"),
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

#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) enum SpeedMode {
    #[default]
    Off,
    Typing,
    Always,
}

#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) enum Calculation {
    #[default]
    Bursts,
    Continuous,
    Active,
}

#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) enum KeyMode {
    #[default]
    Off,
    Shortcuts,
    All,
}

#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) enum DisplayChoice {
    #[default]
    Cursor,
    Primary,
    Monitor(u64),
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
struct Position {
    x: u16,
    y: u16,
    width_percent: u16,
}

impl From<Appearance> for Position {
    fn from(a: Appearance) -> Self {
        Self {
            x: a.x,
            y: a.y,
            width_percent: a.width_percent,
        }
    }
}

#[derive(Default, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct Layouts(BTreeMap<u64, BTreeMap<View, Position>>);

impl Layouts {
    pub fn has(&self, view: View) -> bool {
        self.0.values().any(|layout| layout.contains_key(&view))
    }

    pub fn resolve(&self, view: View, monitor: Option<u64>, mut a: Appearance) -> Appearance {
        if let Some(pos) = monitor.and_then(|id| self.0.get(&id)?.get(&view)) {
            a.x = pos.x;
            a.y = pos.y;
            a.width_percent = pos.width_percent;
            a.validate();
        }
        a
    }

    pub fn set(&mut self, id: u64, view: View, a: Appearance, fallback: Appearance) {
        let pos = Position::from(a);
        if pos == fallback.into() {
            if let Some(layout) = self.0.get_mut(&id) {
                layout.remove(&view);
                if layout.is_empty() {
                    self.0.remove(&id);
                }
            }
        } else {
            self.0.entry(id).or_default().insert(view, pos);
        }
    }

    pub fn reset(&mut self, view: View) -> bool {
        let mut changed = false;
        self.0.retain(|_, layout| {
            changed |= layout.remove(&view).is_some();
            !layout.is_empty()
        });
        changed
    }

    pub fn saved(&self, options: Options) -> serde_json::Result<String> {
        #[derive(Serialize)]
        struct Saved<'a> {
            #[serde(flatten)]
            options: Options,
            layouts: &'a Layouts,
        }
        serde_json::to_string(&Saved {
            options,
            layouts: self,
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Appearance {
    pub x: u16,
    pub y: u16,
    pub display: DisplayChoice,
    pub width_percent: u16,
    pub opacity: u16,
    pub background: Background,
    pub show_delay_ms: u16,
    pub fade_in_ms: u16,
    pub fade_out_ms: u16,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            x: 5000,
            y: 10000,
            display: DisplayChoice::Cursor,
            width_percent: 40,
            opacity: 85,
            background: Background::None,
            show_delay_ms: 0,
            fade_in_ms: 0,
            fade_out_ms: 0,
        }
    }
}

impl Appearance {
    pub const MAX_DELAY_MS: u16 = 5000;
    pub const MAX_FADE_MS: u16 = 1000;
    pub const WIDTH: (u16, u16) = (10, 100);
    pub const OPACITY: (u16, u16) = (10, 100);

    fn validate(&mut self) {
        self.x = self.x.min(10000);
        self.y = self.y.min(10000);
        self.fade_in_ms = self.fade_in_ms.min(Self::MAX_FADE_MS);
        self.fade_out_ms = self.fade_out_ms.min(Self::MAX_FADE_MS);
        self.show_delay_ms = self.show_delay_ms.min(Self::MAX_DELAY_MS);
        self.width_percent = self.width_percent.clamp(Self::WIDTH.0, Self::WIDTH.1);
        self.opacity = self.opacity.clamp(Self::OPACITY.0, Self::OPACITY.1);
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Speed {
    pub mode: SpeedMode,
    pub calculation: Calculation,
    pub window: u16,
    pub history: u16,
    pub threshold: u16,
    pub idle: u16,
    pub appearance: Appearance,
}

impl Speed {
    pub const WINDOW: (u16, u16) = (3, 10);
    pub const HISTORY: (u16, u16) = (30, 120);
    pub const THRESHOLD: (u16, u16) = (1, 10);
    pub const IDLE: (u16, u16) = (1, 30);
}

impl Default for Speed {
    fn default() -> Self {
        Self {
            mode: SpeedMode::Off,
            calculation: Calculation::Bursts,
            window: 5,
            history: 60,
            threshold: 3,
            idle: 3,
            appearance: Appearance {
                x: 10000,
                y: 0,
                width_percent: 18,
                background: Background::Theme,
                ..Default::default()
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Keys {
    pub mode: KeyMode,
    pub limit: u16,
    pub timeout_ms: u16,
    pub appearance: Appearance,
}

impl Keys {
    pub const LIMIT: (u16, u16) = (1, 10);
    pub const TIMEOUT_MS: (u16, u16) = (500, 10000);
}

impl Default for Keys {
    fn default() -> Self {
        Self {
            mode: KeyMode::Off,
            limit: 1,
            timeout_ms: 2000,
            appearance: Appearance {
                x: 0,
                width_percent: 20,
                ..Default::default()
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Options {
    pub enabled: bool,
    pub mode: Mode,
    pub include_persistent: bool,
    pub layer: Appearance,
    pub speed: Speed,
    pub keys: Keys,
}

impl Options {
    pub fn appearance(&self, view: View) -> &Appearance {
        match view {
            View::Layer => &self.layer,
            View::Speed => &self.speed.appearance,
            View::Keys => &self.keys.appearance,
        }
    }

    pub fn appearance_mut(&mut self, view: View) -> &mut Appearance {
        match view {
            View::Layer => &mut self.layer,
            View::Speed => &mut self.speed.appearance,
            View::Keys => &mut self.keys.appearance,
        }
    }

    pub fn active(&self, view: View) -> bool {
        match view {
            View::Layer => self.mode != Mode::Off,
            View::Speed => self.speed.mode != SpeedMode::Off,
            View::Keys => self.keys.mode != KeyMode::Off,
        }
    }

    pub fn any(&self) -> bool {
        View::ALL.into_iter().any(|v| self.active(v))
    }

    pub fn reset(&mut self, view: View) {
        match view {
            View::Layer => {
                self.layer = Appearance::default();
                self.mode = Mode::Off;
                self.include_persistent = false;
            }
            View::Speed => self.speed = Speed::default(),
            View::Keys => self.keys = Keys::default(),
        }
        self.enabled &= self.any();
    }

    #[cfg(test)]
    pub(super) fn from_saved(json: &str) -> Option<Self> {
        Self::read(json).map(|(options, _)| options)
    }

    pub(super) fn read(json: &str) -> Option<(Self, Layouts)> {
        let mut data: serde_json::Value = serde_json::from_str(json).ok()?;
        let layouts = data
            .get_mut("layouts")
            .and_then(|v| serde_json::from_value(v.take()).ok())
            .unwrap_or_default();
        let mut options: Self = serde_json::from_value(data.clone()).ok()?;
        if data["keys"]["history"] == false {
            options.keys.limit = 1;
        }
        if data.get("layer").is_none() {
            let layer = &mut options.layer;
            *layer = serde_json::from_value(data.clone()).ok()?;
            if let Some(width) = data["width"].as_u64() {
                layer.width_percent = ((width.min(4500) + 22) / 45) as u16;
            }
            layer.x = match data["align"].as_str() {
                Some("Left") => 0,
                Some("Right") => 10000,
                _ => 5000,
            };
            if data["top"] == true {
                layer.y = 0;
            }
            if data["primary_display"] == true {
                layer.display = DisplayChoice::Primary;
            }
            options.enabled = options.any() && data["mode"] != "Shortcut";
        }
        options.validate();
        Some((options, layouts))
    }

    pub(super) fn validate(&mut self) {
        for v in View::ALL {
            self.appearance_mut(v).validate();
        }
        self.speed.window = self.speed.window.clamp(Speed::WINDOW.0, Speed::WINDOW.1);
        self.speed.history = self.speed.history.clamp(Speed::HISTORY.0, Speed::HISTORY.1);
        self.speed.threshold = self
            .speed
            .threshold
            .clamp(Speed::THRESHOLD.0, Speed::THRESHOLD.1);
        self.speed.idle = self.speed.idle.clamp(Speed::IDLE.0, Speed::IDLE.1);
        self.keys.limit = self.keys.limit.clamp(Keys::LIMIT.0, Keys::LIMIT.1);
        self.keys.timeout_ms = self
            .keys
            .timeout_ms
            .clamp(Keys::TIMEOUT_MS.0, Keys::TIMEOUT_MS.1);
        self.enabled &= self.any();
    }
}

pub(super) const FILE: &str = "overlay.json";

pub(super) fn load_options() -> (Options, Layouts) {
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
        .and_then(Options::read)
        .unwrap_or_default()
}
