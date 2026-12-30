use std::error::Error;

use smithay::backend::renderer::{
    Bind, Color32F, ExportMem, Frame, Offscreen, Renderer,
    element::{
        Kind,
        surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
    },
    utils::draw_render_elements,
};
use smithay::backend::renderer::pixman::PixmanRenderer;
use smithay::utils::{Physical, Rectangle, Size as WlSize, Transform};
use smithay::wayland::compositor::{SurfaceAttributes, TraversalAction, with_surface_tree_downward};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::pixman;
use smithay::utils::Buffer as BufferCoords;
use smithay::backend::allocator::Fourcc;
use smithay::utils::Point;

use crate::layers;
use crate::log;
use crate::state::Satuk;
use crate::x11::X11Window;

pub struct FrameTarget {
    renderer: PixmanRenderer,
    image: pixman::Image<'static, 'static>,
    width: i32,
    height: i32,
}

impl FrameTarget {
    pub fn new(width: i32, height: i32) -> Result<FrameTarget, Box<dyn Error>> {
        let mut renderer = PixmanRenderer::new()?;
        let image = renderer.create_buffer(
            Fourcc::Argb8888,
            WlSize::new(width, height),
        )?;
        Ok(FrameTarget {
            renderer,
            image,
            width,
            height,
        })
    }

    pub fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }
}

pub fn draw(
    window: &mut X11Window,
    target: &mut FrameTarget,
    state: &mut Satuk,
) -> Result<(), Box<dyn Error>> {
    let size = WlSize::<i32, Physical>::from((target.width, target.height));
    let damage = Rectangle::from_size(size);
    let renderer = &mut target.renderer;
    let mut bound = renderer.bind(&mut target.image)?;
    let mut elements: Vec<WaylandSurfaceRenderElement<PixmanRenderer>> = Vec::new();

    let mut layer_entries: Vec<(u32, &crate::layers::LayerEntry)> = state
        .layer_entries()
        .filter(|entry| entry.mapped)
        .map(|entry| (layers::order_key(entry.layer()), entry))
        .collect();
    layer_entries.sort_by_key(|(key, _)| *key);

    for (_, layer) in layer_entries.iter().filter(|(key, _)| *key <= 1) {
        elements.extend(render_elements_from_surface_tree(
            renderer,
            layer.wl_surface(),
            (layer.geometry.x, layer.geometry.y),
            1.0,
            1.0,
            Kind::Unspecified,
        ));
    }

    for id in state.window_stack() {
        if let Some(window) = state.windows.get(*id) {
            if !window.mapped || !window.visible {
                continue;
            }
            let rect = window.configured;
            elements.extend(render_elements_from_surface_tree(
                renderer,
                window.surface(),
                (rect.x, rect.y),
                1.0,
                1.0,
                Kind::Unspecified,
            ));
        }
    }

    for (_, layer) in layer_entries.iter().filter(|(key, _)| *key > 1) {
        elements.extend(render_elements_from_surface_tree(
            renderer,
            layer.wl_surface(),
            (layer.geometry.x, layer.geometry.y),
            1.0,
            1.0,
            Kind::Unspecified,
        ));
    }

    let mut frame = renderer.render(&mut bound, size, Transform::Normal)?;
    frame.clear(Color32F::new(0.08, 0.08, 0.09, 1.0), &[damage])?;
    draw_render_elements(&mut frame, 1.0, &elements, &[damage])?;
    let _ = frame.finish()?;
    drop(bound);

    let copy = {
        let bound = renderer.bind(&mut target.image)?;
        renderer.copy_framebuffer(
            &bound,
            Rectangle::new(
                Point::<i32, BufferCoords>::from((0, 0)),
                WlSize::<i32, BufferCoords>::from((target.width, target.height)),
            ),
            Fourcc::Argb8888,
        )?
    };
    let data = renderer.map_texture(&copy)?;
    window.present(data)?;

    for entry in state.layer_entries() {
        if entry.mapped {
            send_frames_surface_tree(entry.wl_surface(), state.clock.elapsed_ms());
        }
    }
    for id in state.window_stack() {
        if let Some(window) = state.windows.get(*id) {
            if window.mapped && window.visible {
                send_frames_surface_tree(window.surface(), state.clock.elapsed_ms());
            }
        }
    }

    if !state.first_frame_done {
        state.first_frame_done = true;
        log::emit("first_frame", &state.clock, &[] as &[(&str, &str)]);
    }
    Ok(())
}

pub fn send_frames_surface_tree(surface: &WlSurface, time: u64) {
    with_surface_tree_downward(
        surface,
        (),
        |_, _, &()| TraversalAction::DoChildren(()),
        |_surf, states, &()| {
            for callback in states
                .cached_state
                .get::<SurfaceAttributes>()
                .current()
                .frame_callbacks
                .drain(..)
            {
                callback.done(time as u32);
            }
        },
        |_, _, &()| true,
    );
}
