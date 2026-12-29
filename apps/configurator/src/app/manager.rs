use super::{Link, Page, State};
use crate::device::{Found, Port};
use std::sync::atomic::{AtomicUsize, Ordering};

pub fn next_id() -> usize {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Default)]
pub struct Manager {
    pub others: Vec<State>,
    pub found: Vec<Found>,
    pub picker_layout: super::panel::PickerLayout,
    pub appearance: crate::ui::theme::Theme,
    pub language: Option<usize>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) desktop: super::overlay::Desktop,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) startup: super::startup::Startup,
    pub(crate) updates: super::updates::Updates,
    pub menu: bool,
}

impl State {
    pub fn sessions(&self) -> impl Iterator<Item = &State> {
        std::iter::once(self)
            .chain(&self.manager.others)
            .filter(|s| s.ready().is_some())
    }

    pub fn connection_label(&self) -> &'static str {
        if self.simulated() {
            tr!("manager.virtual")
        } else {
            self.device
                .as_ref()
                .map_or(tr!("manager.unknown"), Found::connection_label)
        }
    }

    pub fn session_name(&self) -> String {
        let name = self
            .ready()
            .and_then(|k| k.layout)
            .map_or(tr!("manager.keyboard"), |l| l.display_name);
        if matches!(self.port, Port::Sim(_)) {
            tr!("manager.name_virtual", name = name)
        } else {
            name.into()
        }
    }

    pub fn route(&mut self, id: usize, change: impl FnOnce(&mut State)) {
        if self.id == id {
            change(self);
        } else if let Some(other) = self.manager.others.iter_mut().find(|s| s.id == id) {
            #[cfg(not(target_arch = "wasm32"))]
            {
                other.manager.desktop.options = self.manager.desktop.options;
            }
            change(other);
            self.manager.others.retain(|s| {
                s.port.is_open() || matches!(s.link, Link::Connecting | Link::Failed(_))
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.sync_overlay();
    }

    fn new_session(&self) -> State {
        State {
            handle: self.handle.clone(),
            ..State::new()
        }
    }

    pub fn go_home(&mut self) {
        if self.flash.busy() {
            return;
        }
        self.navigate(Page::Devices);
        if self.ready().is_some() {
            let mut home = self.new_session();
            home.manager = std::mem::take(&mut self.manager);
            let current = std::mem::replace(self, home);
            self.manager.others.insert(0, current);
        }
        for session in &mut self.manager.others {
            session.refresh_links();
        }
    }

    pub fn edit_session(&mut self, id: usize) {
        if self.flash.busy() {
            return;
        }
        if self.id != id {
            let Some(i) = self.manager.others.iter().position(|s| s.id == id) else {
                return;
            };
            self.stop_capture();
            let mut manager = std::mem::take(&mut self.manager);
            std::mem::swap(self, &mut manager.others[i]);
            if !manager.others[i].port.is_open()
                && !matches!(manager.others[i].link, Link::Connecting)
            {
                manager.others.remove(i);
            }
            self.manager = manager;
        }
        self.go(if matches!(self.link, Link::Failed(_)) {
            Page::Devices
        } else {
            Page::Layout
        });
    }

    pub fn remove_session(&mut self, id: usize) {
        if self.id == id {
            self.disconnect();
        } else if let Some(i) = self.manager.others.iter().position(|s| s.id == id) {
            self.manager.others.remove(i).close();
        }
    }

    pub fn add_virtual(&mut self, board: &'static keyboards::Keyboard) {
        let mut session = self.new_session();
        session.connect_virtual(board);
        let id = session.id;
        self.manager.others.push(session);
        self.edit_session(id);
    }

    pub fn open_found(&mut self, found: &Found, edit: bool) {
        let id = if let Some(session) = std::iter::once(&*self)
            .chain(&self.manager.others)
            .find(|s| s.device.as_ref() == Some(found) && !matches!(s.link, Link::Failed(_)))
            .map(|s| s.id)
        {
            session
        } else {
            self.manager
                .others
                .retain(|s| s.device.as_ref() != Some(found));
            let mut session = self.new_session();
            session.connect_to(found);
            let id = session.id;
            self.manager.others.push(session);
            id
        };
        if edit {
            self.edit_session(id);
        }
    }

    pub fn discovery_changed(&mut self, found: Vec<Found>, auto_connect: bool) {
        if self.page == Page::Firmware && self.ready().is_none() {
            return;
        }
        if self.flash.busy() {
            return;
        }
        let new: Vec<_> = found
            .iter()
            .filter(|d| !self.manager.found.contains(d))
            .cloned()
            .collect();
        let removed = |s: &State| s.device.as_ref().is_some_and(|d| !found.contains(d));
        if removed(self) {
            self.close();
            self.link = Link::Idle;
        }
        self.manager.others.retain_mut(|s| {
            if removed(s) {
                s.close();
                return false;
            }
            true
        });
        self.manager.found = found;
        #[cfg(not(target_arch = "wasm32"))]
        self.sync_overlay();
        if self.handle.is_none() {
            return;
        }
        let edit = auto_connect && self.should_open_editor();
        for device in new {
            self.open_found(&device, edit);
        }
    }

    pub(crate) fn should_open_editor(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if !self.manager.startup.open_editor || self.ui.desktop_panel.is_some() {
            return false;
        }
        self.manager.found.len() == 1
            && self.manager.others.is_empty()
            && !self.port.is_open()
            && self.page == Page::Devices
            && !self.ui.choosing_virtual
    }

    pub fn scanned(&mut self, found: Vec<Found>) {
        if !self.port.is_open() {
            self.link = Link::Idle;
        }
        self.manager.found = found;
    }

    pub fn connect_single(&mut self) {
        if !self.port.is_open()
            && let [only] = self.manager.found.as_slice()
        {
            self.open_found(&only.clone(), self.should_open_editor());
        }
    }
}
