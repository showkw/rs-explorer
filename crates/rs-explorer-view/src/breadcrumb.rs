use std::path::{Path, PathBuf};

/// One clickable segment inside the Windows-style breadcrumb address bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreadcrumbSegment {
    pub label: String,
    pub path: PathBuf,
}

/// Split a Windows local or UNC path into navigable breadcrumb segments.
#[must_use]
pub fn parse_breadcrumbs(path: &Path) -> Vec<BreadcrumbSegment> {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    let mut segments = Vec::new();

    // UNC path: \\server\share\sub\dir (always use explicit `\` so cross-OS tests/Miri stay consistent).
    if let Some(rest) = trimmed.strip_prefix(r"\\") {
        let parts: Vec<&str> = rest.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
        if parts.len() >= 2 {
            let mut acc_str = format!(r"\\{}\{}", parts[0], parts[1]);
            segments.push(BreadcrumbSegment {
                label: acc_str.clone(),
                path: PathBuf::from(&acc_str),
            });
            for part in &parts[2..] {
                acc_str.push('\\');
                acc_str.push_str(part);
                segments.push(BreadcrumbSegment {
                    label: (*part).to_string(),
                    path: PathBuf::from(&acc_str),
                });
            }
            return segments;
        }
    }

    // Drive-rooted Windows path: C:\Users\Contoso
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let drive = format!("{}:", (bytes[0] as char).to_ascii_uppercase());
        let mut acc_str = format!(r"{drive}\");
        segments.push(BreadcrumbSegment {
            label: drive,
            path: PathBuf::from(&acc_str),
        });

        let tail = trimmed[2..].trim_start_matches(['\\', '/']);
        for part in tail.split(['\\', '/']).filter(|p| !p.is_empty()) {
            if !acc_str.ends_with('\\') {
                acc_str.push('\\');
            }
            acc_str.push_str(part);
            segments.push(BreadcrumbSegment {
                label: part.to_string(),
                path: PathBuf::from(&acc_str),
            });
        }
        return segments;
    }

    // Fallback for generic/relative paths.
    let mut acc = PathBuf::new();
    for part in trimmed.split(['\\', '/']).filter(|p| !p.is_empty()) {
        acc.push(part);
        segments.push(BreadcrumbSegment {
            label: part.to_string(),
            path: acc.clone(),
        });
    }
    segments
}

/// Compute parent directory cleanly without stepping above drive root `C:\` or UNC share root.
#[must_use]
pub fn parent_directory(path: &Path) -> Option<PathBuf> {
    let segs = parse_breadcrumbs(path);
    if segs.len() <= 1 {
        return None;
    }
    Some(segs[segs.len() - 2].path.clone())
}

/// Expand `%VAR%` environment variables (without breaking on literal lone `%` characters)
/// and normalize Windows user input in the address bar.
#[must_use]
pub fn normalize_user_input(input: &str, current_dir: &Path) -> PathBuf {
    let expanded = expand_env_vars(input.trim());
    let mut trimmed = expanded.trim().trim_matches('"').to_string();
    if trimmed.is_empty() {
        return current_dir.to_path_buf();
    }

    // Handle `file:///C:/Users/...` or `file://server/share/...` URIs.
    if let Some(rest) = trimmed
        .strip_prefix("file:///")
        .or_else(|| trimmed.strip_prefix("FILE:///"))
    {
        trimmed = percent_decode_utf8(rest);
    } else if let Some(rest) = trimmed
        .strip_prefix("file://")
        .or_else(|| trimmed.strip_prefix("FILE://"))
    {
        trimmed = format!(r"\\{}", percent_decode_utf8(rest));
    }

    // Expand leading `~` to `%USERPROFILE%`.
    if (trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with(r"~\"))
        && let Ok(home) = std::env::var("USERPROFILE")
    {
        let tail = trimmed[1..].trim_start_matches(['/', '\\']);
        trimmed = if tail.is_empty() {
            home
        } else {
            format!(r"{home}\{tail}")
        };
    }

    // Bare drive letter like `D:` -> `D:\`
    let b = trimmed.as_bytes();
    if b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return PathBuf::from(format!(r"{}:\", (b[0] as char).to_ascii_uppercase()));
    }

    let candidate = PathBuf::from(trimmed.replace('/', r"\"));
    if candidate.is_absolute() || trimmed.starts_with(r"\\") {
        candidate
    } else {
        current_dir.join(candidate)
    }
}

fn percent_decode_utf8(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Expand `%ENV_NAME%` tokens while preserving literal `%` characters when no matching variable
/// exists between a pair of percent signs.
fn expand_env_vars(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'%' {
            if let Some(rel_end) = input[i + 1..].find('%') {
                let end = i + 1 + rel_end;
                let var_name = &input[i + 1..end];
                if !var_name.is_empty()
                    && !var_name.contains(['\\', '/'])
                    && let Ok(val) = std::env::var(var_name)
                {
                    out.push_str(&val);
                    i = end + 1;
                    continue;
                }
            }
            out.push('%');
            i += 1;
        } else {
            let ch = input[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_drive_and_unc_breadcrumbs() {
        let segs = parse_breadcrumbs(Path::new(r"c:\Users\Contoso\Documents"));
        assert_eq!(segs.len(), 4);
        assert_eq!(segs[0].label, "C:");
        assert_eq!(segs[0].path, PathBuf::from(r"C:\"));
        assert_eq!(segs[3].label, "Documents");
        assert_eq!(segs[3].path, PathBuf::from(r"C:\Users\Contoso\Documents"));

        let unc = parse_breadcrumbs(Path::new(r"\\nas\media\movies"));
        assert_eq!(unc.len(), 2);
        assert_eq!(unc[0].label, r"\\nas\media");
        assert_eq!(unc[1].label, "movies");
    }

    #[test]
    fn parent_stops_at_drive_or_share_root() {
        assert_eq!(parent_directory(Path::new(r"C:\")), None);
        assert_eq!(parent_directory(Path::new(r"\\nas\media")), None);
        assert_eq!(
            parent_directory(Path::new(r"C:\Users\Contoso")),
            Some(PathBuf::from(r"C:\Users"))
        );
    }

    #[test]
    fn expands_env_vars_even_after_literal_percent_sign() {
        let expanded = expand_env_vars(r"C:\100% done\%SystemRoot%");
        if let Ok(sysroot) = std::env::var("SystemRoot") {
            assert_eq!(expanded, format!(r"C:\100% done\{sysroot}"));
        }
    }
}
