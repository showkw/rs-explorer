use std::path::Path;

const MAX_PREVIEW_BYTES: u64 = 64 * 1024;

pub(crate) enum PreviewPayload {
    Image(rs_explorer_shell::IconPixels),
    Text { text: String, is_markdown: bool },
    Unsupported,
}

pub(crate) fn load_preview_payload(path: &Path, text_enabled: bool) -> PreviewPayload {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let is_visual = matches!(
        ext.as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "bmp"
            | "gif"
            | "ico"
            | "heic"
            | "heif"
            | "tif"
            | "tiff"
            | "svg"
            | "avif"
            | "psd"
            | "pdf"
            | "mp4"
            | "mkv"
            | "mov"
            | "avi"
            | "wmv"
            | "webm"
            | "m4v"
            | "docx"
            | "xlsx"
            | "pptx"
    );

    if is_visual && let Some(pixels) = rs_explorer_shell::extract_file_thumbnail(path, 1024) {
        return PreviewPayload::Image(pixels);
    }
    if text_enabled && let Some(text) = read_text_preview(path) {
        let is_markdown = matches!(ext.as_str(), "md" | "markdown" | "mdx");
        return PreviewPayload::Text { text, is_markdown };
    }
    if !is_visual && let Some(pixels) = rs_explorer_shell::extract_file_thumbnail(path, 1024) {
        return PreviewPayload::Image(pixels);
    }
    PreviewPayload::Unsupported
}

fn read_text_preview(path: &Path) -> Option<String> {
    use std::io::Read;
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut buf = Vec::with_capacity(meta.len().min(MAX_PREVIEW_BYTES) as usize);
    file.take(MAX_PREVIEW_BYTES).read_to_end(&mut buf).ok()?;
    if buf.contains(&0) {
        return None;
    }
    let text = String::from_utf8(buf).ok()?;
    let preview: String = text.lines().take(240).collect::<Vec<_>>().join("\n");
    Some(preview)
}
