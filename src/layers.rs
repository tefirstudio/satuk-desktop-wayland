use satuk::geometry::{Edges, Rect};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Size};
use smithay::wayland::compositor::with_states;
use smithay::wayland::shell::wlr_layer::{
    Anchor, ExclusiveZone, KeyboardInteractivity, Layer as ShellLayer, LayerSurface,
    LayerSurfaceCachedState,
};

pub struct LayerEntry {
    pub surface: LayerSurface,
    pub layer: ShellLayer,
    pub mapped: bool,
    pub configured: bool,
    pub geometry: Rect,
    pub exclusive: Edges,
    pub keyboard: bool,
}

impl LayerEntry {
    pub fn new(surface: LayerSurface, layer: ShellLayer) -> LayerEntry {
        LayerEntry {
            surface,
            layer,
            mapped: false,
            configured: false,
            geometry: Rect::default(),
            exclusive: Edges::default(),
            keyboard: false,
        }
    }

    pub fn wl_surface(&self) -> &WlSurface {
        self.surface.wl_surface()
    }

    pub fn committed(&self) -> Option<LayerSurfaceCachedState> {
        Some(with_states(self.wl_surface(), |states| {
            *states
                .cached_state
                .get::<LayerSurfaceCachedState>()
                .current()
        }))
    }

    pub fn wants_keyboard(&self, state: &LayerSurfaceCachedState) -> bool {
        state.keyboard_interactivity == KeyboardInteractivity::Exclusive
    }

    pub fn layer(&self) -> ShellLayer {
        self.layer
    }
}

pub fn desired_geometry(state: &LayerSurfaceCachedState, output: Rect) -> Rect {
    let anchor = state.anchor;
    let margin = &state.margin;
    let requested = state.size;
    let horizontal_filled = anchor.contains(Anchor::LEFT) && anchor.contains(Anchor::RIGHT);
    let vertical_filled = anchor.contains(Anchor::TOP) && anchor.contains(Anchor::BOTTOM);
    let width = if horizontal_filled {
        (output.w - margin.left - margin.right).max(0)
    } else {
        requested.w.max(0)
    };
    let height = if vertical_filled {
        (output.h - margin.top - margin.bottom).max(0)
    } else {
        requested.h.max(0)
    };
    let x = if anchor.contains(Anchor::RIGHT) && !horizontal_filled {
        output.right() - width - margin.right
    } else if anchor.contains(Anchor::LEFT) {
        output.x + margin.left
    } else {
        output.x + (output.w - width).max(0) / 2
    };
    let y = if anchor.contains(Anchor::BOTTOM) && !vertical_filled {
        output.bottom() - height - margin.bottom
    } else if anchor.contains(Anchor::TOP) {
        output.y + margin.top
    } else {
        output.y + (output.h - height).max(0) / 2
    };
    Rect::new(x, y, width, height)
}

pub fn reserved_edges(state: &LayerSurfaceCachedState) -> Edges {
    let amount = match state.exclusive_zone {
        ExclusiveZone::Exclusive(value) => (value.min(i32::MAX as u32)) as i32,
        _ => return Edges::default(),
    };
    let anchor = state.anchor;
    let mut edges = Edges::default();
    if amount == 0 {
        return edges;
    }
    if anchor.contains(Anchor::TOP) && !anchor.contains(Anchor::BOTTOM) {
        edges.top += amount;
    }
    if anchor.contains(Anchor::BOTTOM) && !anchor.contains(Anchor::TOP) {
        edges.bottom += amount;
    }
    if anchor.contains(Anchor::LEFT) && !anchor.contains(Anchor::RIGHT) {
        edges.left += amount;
    }
    if anchor.contains(Anchor::RIGHT) && !anchor.contains(Anchor::LEFT) {
        edges.right += amount;
    }
    edges
}

pub fn total_reserved(entries: &[LayerEntry]) -> Edges {
    let mut total = Edges::default();
    for entry in entries {
        if !entry.mapped {
            continue;
        }
        total.top = total.top.max(entry.exclusive.top);
        total.bottom = total.bottom.max(entry.exclusive.bottom);
        total.left = total.left.max(entry.exclusive.left);
        total.right = total.right.max(entry.exclusive.right);
    }
    total
}

pub fn order_key(layer: ShellLayer) -> u32 {
    match layer {
        ShellLayer::Background => 0,
        ShellLayer::Bottom => 1,
        ShellLayer::Top => 2,
        ShellLayer::Overlay => 3,
    }
}

pub fn surface_size(size: Size<i32, Logical>) -> (i32, i32) {
    (size.w, size.h)
}
