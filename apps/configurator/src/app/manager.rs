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
    #[cfg(desktop)]
    pub(crate) desktop: super::overlay::Desktop,
    #[cfg(desktop)]
    pub(crate) startup: super::startup::Startup,
    pub(crate) updates: super::updates::Updates,
    pub menu: bool,
    pub connect_menu: bool,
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
            #[cfg(desktop)]
            {
                other.manager.desktop.options = self.manager.desktop.options;
            }
            change(other);
            self.manager.others.retain(|s| {
                s.port.is_open() || matches!(s.link, Link::Connecting | Link::Failed(_))
            });
        }
        self.select_ready();
        #[cfg(desktop)]
        self.sync_overlay();
    }

    fn new_session(&self) -> State {
        State {
            handle: self.handle.clone(),
            ..State::new()
        }
    }

    pub fn toggle_keyboards(&mut self) {
        let open = !self.manager.menu;
        self.close_menus();
        if open {
            self.stop_capture();
            self.ui.macro_recording = false;
            self.refresh_links();
            for session in &mut self.manager.others {
                session.refresh_links();
            }
        }
        self.manager.menu = open;
    }

    pub fn choose_virtual(&mut self) {
        self.close_menus();
        self.ui.choosing_virtual = true;
    }

    pub fn show_installer(&mut self) {
        if self.flash.busy() {
            return;
        }
        if self.ready().is_some() {
            if self.page == Page::Firmware {
                self.go(Page::Layout);
            }
            self.close_menus();
            let mut installer = self.new_session();
            installer.manager = std::mem::take(&mut self.manager);
            self.manager.picker_layout = installer.manager.picker_layout;
            let current = std::mem::replace(self, installer);
            self.manager.others.insert(0, current);
        }
        self.go(Page::Firmware);
    }

    pub(crate) fn select_ready(&mut self) {
        if self.page != Page::Layout
            || self.port.is_open()
            || self.is_reading()
            || self.ui.choosing_virtual
            || self.ui.panel.is_some()
        {
            return;
        }
        if let Some(session) = self.manager.others.iter().find(|s| s.ready().is_some()) {
            self.edit_session(session.id);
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
            self.ui.macro_recording = false;
            self.close_menus();
            self.ui.choosing_virtual = false;
            self.ui.model_brand = None;
            self.ui.model_search = rune::TextEdit::new("");
            let mut manager = std::mem::take(&mut self.manager);
            std::mem::swap(self, &mut manager.others[i]);
            #[cfg(target_os = "android")]
            if let Link::Failed(why) = &manager.others[i].link {
                self.notify(super::Tone::Bad, why.clone());
                manager.others[i].link = Link::Idle;
            }
            if !manager.others[i].port.is_open()
                && !matches!(manager.others[i].link, Link::Connecting | Link::Failed(_))
            {
                manager.others.remove(i);
            }
            self.manager = manager;
        }
        if self.page != Page::Layout {
            self.go(Page::Layout);
        } else {
            self.close_menus();
            self.ui.details = None;
        }
    }

    pub fn remove_session(&mut self, id: usize) {
        self.ui.details = None;
        self.close_menus();
        if self.id == id {
            self.disconnect();
            self.select_ready();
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
            if self.device.as_ref() == Some(found) {
                self.device = None;
                self.link = Link::Idle;
            }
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
            self.select_ready();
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
        self.select_ready();
        #[cfg(desktop)]
        self.sync_overlay();
        if auto_connect && self.handle.is_some() {
            for device in new {
                self.open_found(&device, false);
            }
        }
    }

    pub fn scanned(&mut self, found: Vec<Found>) {
        if !self.port.is_open() {
            self.link = Link::Idle;
        }
        self.manager.found = found;
    }
}
