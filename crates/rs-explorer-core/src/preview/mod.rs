pub mod exif;
pub mod highlight;
mod keywords;

pub use exif::{ExifMetadata, parse_jpeg_exif, read_jpeg_exif};
pub use highlight::{
    CodeLanguage, CodeSpan, CodeTokenKind, detect_code_language, highlight_code_lines,
};
