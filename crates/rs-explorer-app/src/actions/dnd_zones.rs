use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use gpui::{AnyElement, IntoElement, Styled, canvas};
use rs_explorer_shell::{DropTargetLayout, OleDropZone};

/// Per-frame passive recorder collecting exact GPUI-painted client bounds (clipped to the active
/// scroll/content mask!) for every visible droppable directory target.
#[derive(Clone, Default)]
pub struct DropZoneCollector {
    pending: Arc<Mutex<Vec<OleDropZone>>>,
}

impl DropZoneCollector {
    pub fn clear(&self) {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    /// Passive zero-paint, zero-hit-capture overlay that records the parent element's visible
    /// clipped logical bounds (`bounds.intersect(&window.content_mask().bounds)`) during `prepaint`
    /// so off-screen scrolled sidebar or clipped breadcrumb targets can never intercept drops.
    #[must_use]
    pub fn overlay(&self, target_dir: PathBuf) -> AnyElement {
        let pending = Arc::clone(&self.pending);
        canvas(
            move |bounds, window, _cx| {
                let clipped = bounds.intersect(&window.content_mask().bounds);
                let left = f32::from(clipped.origin.x);
                let top = f32::from(clipped.origin.y);
                let right = left + f32::from(clipped.size.width);
                let bottom = top + f32::from(clipped.size.height);
                if right > left + 1.0 && bottom > top + 1.0 {
                    let mut guard = pending.lock().unwrap_or_else(|e| e.into_inner());
                    if guard.len() < 512 {
                        guard.push(OleDropZone {
                            left,
                            top,
                            right,
                            bottom,
                            target_dir: target_dir.clone(),
                        });
                    }
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }

    /// Trailing passive canvas that runs in GPUI `paint` (strictly AFTER all children's `prepaint`),
    /// publishing the complete frame's clipped drop-zone layout + DPI scale factor to `OleDropTargetGuard`.
    #[must_use]
    pub fn flush_canvas(&self, shared_layout: Option<Arc<Mutex<DropTargetLayout>>>) -> AnyElement {
        let pending = Arc::clone(&self.pending);
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let Some(ref target) = shared_layout else {
                    return;
                };
                let scale = window.scale_factor();
                let zones = std::mem::take(&mut *pending.lock().unwrap_or_else(|e| e.into_inner()));
                let mut layout = target.lock().unwrap_or_else(|e| e.into_inner());
                layout.scale_factor = scale;
                layout.zones = zones;
            },
        )
        .absolute()
        .w_0()
        .h_0()
        .into_any_element()
    }
}
