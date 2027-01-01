use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use gpui::RenderImage;
use image::{Frame, RgbaImage};
use rs_explorer_shell::{IconPixels, extract_drive_icon, extract_entry_icon};
use smallvec::smallvec;

/// In-memory cache mapping Windows file extensions / folders / drive roots to GPUI `RenderImage`.
/// Uses `SHGFI_USEFILEATTRIBUTES` for extension icons so rendering 100k+ entries incurs zero disk I/O.
#[derive(Default)]
pub struct IconCache {
    folder_icon: Option<Arc<RenderImage>>,
    folder_loaded: bool,
    ext_icons: HashMap<String, Option<Arc<RenderImage>>>,
    drive_icons: HashMap<String, Option<Arc<RenderImage>>>,
}

impl IconCache {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn icon_for_entry(&mut self, extension: &str, is_dir: bool) -> Option<Arc<RenderImage>> {
        if is_dir {
            if !self.folder_loaded {
                self.folder_loaded = true;
                self.folder_icon = extract_entry_icon("", true).and_then(pixels_to_render_image);
            }
            return self.folder_icon.clone();
        }

        let key = extension.to_lowercase();
        if let Some(cached) = self.ext_icons.get(&key) {
            return cached.clone();
        }
        let loaded = extract_entry_icon(&key, false).and_then(pixels_to_render_image);
        self.ext_icons.insert(key, loaded.clone());
        loaded
    }

    pub fn icon_for_drive(&mut self, path: &Path) -> Option<Arc<RenderImage>> {
        let key = path.to_string_lossy().to_uppercase();
        if let Some(cached) = self.drive_icons.get(&key) {
            return cached.clone();
        }
        let loaded = extract_drive_icon(path).and_then(pixels_to_render_image);
        self.drive_icons.insert(key, loaded.clone());
        loaded
    }
}

fn pixels_to_render_image(pixels: IconPixels) -> Option<Arc<RenderImage>> {
    // GPUI `RenderImage` expects BGRA bytes inside `image::RgbaImage` buffer directly on Windows.
    let rgba = RgbaImage::from_raw(pixels.width, pixels.height, pixels.bgra)?;
    let frame = Frame::new(rgba);
    Some(Arc::new(RenderImage::new(smallvec![frame])))
}
