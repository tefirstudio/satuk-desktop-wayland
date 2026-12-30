use satuk::geometry::Rect;
use satuk::output::OutputId;
use smithay::output::{Mode, Output, PhysicalProperties, Scale, Subpixel};
use smithay::reexports::wayland_server::DisplayHandle;
use smithay::utils::Transform;
use smithay::wayland::output::OutputHandler;

use crate::state::Satuk;

pub const OUTPUT_NAME: &str = "satuk-nested-0";
pub const REFRESH_MILLIHZ: i32 = 60000;

pub struct OutputEntry {
    pub id: OutputId,
    pub output: Output,
    pub logical: Rect,
    pub global: smithay::reexports::wayland_server::backend::GlobalId,
}

pub fn create(dh: &DisplayHandle, width: i32, height: i32) -> OutputEntry {
    let output = Output::new(
        OUTPUT_NAME.to_string(),
        PhysicalProperties {
            size: (
                (width as f32 * 0.264) as i32,
                (height as f32 * 0.264) as i32,
            )
                .into(),
            subpixel: Subpixel::Unknown,
            make: "Satuk".into(),
            model: "nested".into(),
            serial_number: "satuk-wayland".into(),
        },
    );
    let mode = Mode {
        size: (width, height).into(),
        refresh: REFRESH_MILLIHZ,
    };
    output.add_mode(mode);
    output.set_preferred(mode);
    output.change_current_state(
        Some(mode),
        Some(Transform::Normal),
        Some(Scale::Integer(1)),
        Some((0, 0).into()),
    );
    let global = output.create_global::<Satuk>(dh);
    OutputEntry {
        id: OutputId(1),
        output,
        logical: Rect::new(0, 0, width, height),
        global,
    }
}

pub fn resize(entry: &mut OutputEntry, width: i32, height: i32) {
    let mode = Mode {
        size: (width, height).into(),
        refresh: REFRESH_MILLIHZ,
    };
    entry.output.add_mode(mode);
    entry.output.set_preferred(mode);
    entry.output.change_current_state(
        Some(mode),
        Some(Transform::Normal),
        Some(Scale::Integer(1)),
        Some((0, 0).into()),
    );
    entry.logical = Rect::new(0, 0, width, height);
}

pub fn satuk_output(entry: &OutputEntry) -> satuk::output::Output {
    let mut output = satuk::output::Output::new(
        entry.id,
        entry.output.name(),
        entry.logical,
        satuk::geometry::Scale::ONE,
    );
    output.primary = true;
    output
}

impl OutputHandler for Satuk {}
