use std::collections::{BTreeMap, HashMap};

use satuk::geometry::Rect;
use satuk::window::WindowId;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::wayland::shell::xdg::ToplevelSurface;

pub struct WindowEntry {
    pub id: WindowId,
    pub toplevel: ToplevelSurface,
    pub mapped: bool,
    pub acked: bool,
    pub last_configure: Option<smithay::utils::Serial>,
    pub configured: Rect,
    pub fullscreen: bool,
    pub maximized: bool,
    pub visible: bool,
    pub min: (i32, i32),
}

impl WindowEntry {
    pub fn new(id: WindowId, toplevel: ToplevelSurface) -> WindowEntry {
        WindowEntry {
            id,
            toplevel,
            mapped: false,
            acked: false,
            last_configure: None,
            configured: Rect::default(),
            fullscreen: false,
            maximized: false,
            visible: false,
            min: (0, 0),
        }
    }

    pub fn surface(&self) -> &WlSurface {
        self.toplevel.wl_surface()
    }
}

#[derive(Default)]
pub struct WindowMap {
    by_surface: HashMap<WlSurface, WindowId>,
    entries: BTreeMap<WindowId, WindowEntry>,
    next_id: u64,
    stack: Vec<WindowId>,
}

impl WindowMap {
    pub fn allocate(&mut self, toplevel: ToplevelSurface) -> WindowId {
        self.next_id += 1;
        let id = WindowId(self.next_id);
        let entry = WindowEntry::new(id, toplevel);
        self.by_surface.insert(entry.surface().clone(), id);
        self.stack.push(id);
        self.entries.insert(id, entry);
        id
    }

    pub fn get(&self, id: WindowId) -> Option<&WindowEntry> {
        self.entries.get(&id)
    }

    pub fn get_mut(&mut self, id: WindowId) -> Option<&mut WindowEntry> {
        self.entries.get_mut(&id)
    }

    pub fn by_surface(&self, surface: &WlSurface) -> Option<&WindowEntry> {
        self.by_surface
            .get(surface)
            .and_then(|id| self.entries.get(id))
    }

    pub fn by_surface_mut(&mut self, surface: &WlSurface) -> Option<&mut WindowEntry> {
        let id = self.by_surface.get(surface).copied();
        id.and_then(move |id| self.entries.get_mut(&id))
    }

    pub fn id_for_surface(&self, surface: &WlSurface) -> Option<WindowId> {
        self.by_surface.get(surface).copied()
    }

    pub fn remove(&mut self, id: WindowId) -> Option<WindowEntry> {
        self.stack.retain(|found| *found != id);
        match self.entries.remove(&id) {
            Some(entry) => {
                self.by_surface.remove(entry.surface());
                Some(entry)
            }
            None => None,
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = &WindowEntry> {
        self.entries.values()
    }

    pub fn stack(&self) -> &[WindowId] {
        &self.stack
    }

    pub fn raise(&mut self, id: WindowId) {
        self.stack.retain(|found| *found != id);
        self.stack.push(id);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
