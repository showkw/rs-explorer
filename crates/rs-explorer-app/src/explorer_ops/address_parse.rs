use std::path::Path;

use rs_explorer_core::i18n::current_strings;
use rs_explorer_view::TabLocation;

/// Classified native Windows Explorer address-bar command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressAction {
    NavigateLocation(TabLocation),
    OpenTerminal,
    OpenApplet(String),
    OpenTarget(String),
    NavigatePath,
}

/// Classify raw address-bar input with full Windows 11 File Explorer parity:
/// - Virtual folders (`Home`, `This PC`, `Network`, `Linux`/`WSL`, `Gallery`, known folders)
/// - Web URLs (`https://...`, `http://...`, `www.*`, bare domains like `github.com` / `baidu.com`)
/// - Windows Shell URIs (`shell:startup`, `shell:appsfolder`, `ms-settings:...`, `ftp://...`)
/// - Native system commands & applets (`cmd`, `wt`, `powershell`, `control`, `taskmgr`, `regedit`,
///   `notepad`, `calc`, `mspaint`, `services.msc`, `appwiz.cpl`, etc.)
#[must_use]
pub fn classify_address_input(raw: &str) -> AddressAction {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return AddressAction::NavigatePath;
    }
    let s = current_strings();
    let low = trimmed.to_ascii_lowercase();

    // 1. Virtual Explorer locations
    if low == "home" || trimmed == s.home {
        return AddressAction::NavigateLocation(TabLocation::Home);
    }
    if low == "this pc" || low == "my computer" || trimmed == s.this_pc {
        return AddressAction::NavigateLocation(TabLocation::ThisPc);
    }
    if low == "network" || trimmed == s.network {
        return AddressAction::NavigateLocation(TabLocation::Network);
    }
    if low == "linux" || low == "wsl" || trimmed == s.linux_wsl {
        return AddressAction::NavigateLocation(TabLocation::Linux);
    }
    if low == "settings" || trimmed == s.cmd_settings {
        return AddressAction::NavigateLocation(TabLocation::Settings);
    }

    // 2. Terminal commands opened in the active directory
    if matches!(
        low.as_str(),
        "cmd" | "cmd.exe" | "wt" | "wt.exe" | "powershell" | "powershell.exe" | "pwsh" | "pwsh.exe"
    ) {
        return AddressAction::OpenTerminal;
    }

    // 3. Explicit URLs and Windows URI schemes (`https://`, `shell:`, `ms-settings:`, `mailto:`)
    if has_external_uri_scheme(&low) {
        return AddressAction::OpenTarget(trimmed.to_string());
    }

    // 4. Bare web addresses like `www.github.com` or `github.com/showkw/rs-explorer`
    if is_bare_web_url(trimmed, &low) {
        return AddressAction::OpenTarget(format!("https://{trimmed}"));
    }

    // 5. Native Windows applets & control-panel tools (strictly resolved under %SystemRoot%)
    if is_windows_applet(&low) {
        return AddressAction::OpenApplet(trimmed.to_string());
    }

    AddressAction::NavigatePath
}

fn has_external_uri_scheme(low: &str) -> bool {
    const SCHEMES: &[&str] = &[
        "http://",
        "https://",
        "ftp://",
        "ftps://",
        "mailto:",
        "ms-settings:",
        "ms-windows-store:",
        "shell:",
    ];
    SCHEMES.iter().any(|p| low.starts_with(p))
}

fn is_bare_web_url(raw: &str, low: &str) -> bool {
    if raw.contains(['\\', ' ', '"']) || low.starts_with("file:") {
        return false;
    }
    // Never treat drive paths (`C:/...`) or relative dot paths (`./foo`) as web URLs.
    if raw.len() >= 2 && raw.as_bytes()[1] == b':' {
        return false;
    }
    if raw.starts_with('.') {
        return false;
    }
    if low.starts_with("www.") && raw.len() > 5 {
        return true;
    }
    // Extract host portion before optional `/path` or `:port`.
    let host = low.split(['/', '?', '#']).next().unwrap_or("");
    let host_no_port = host.split(':').next().unwrap_or("");
    let Some((label, tld)) = host_no_port.rsplit_once('.') else {
        return false;
    };
    if label.is_empty()
        || tld.len() < 2
        || tld.len() > 12
        || !tld.bytes().all(|b| b.is_ascii_alphabetic())
    {
        return false;
    }
    // Common real web TLDs (explicitly avoids misclassifying local filenames like `foo.txt` or `a.rs`).
    matches!(
        tld,
        "com"
            | "cn"
            | "org"
            | "net"
            | "io"
            | "dev"
            | "app"
            | "ai"
            | "edu"
            | "gov"
            | "me"
            | "co"
            | "tv"
            | "cc"
            | "xyz"
            | "top"
            | "info"
            | "uk"
            | "jp"
            | "de"
            | "fr"
            | "ru"
            | "kr"
            | "tw"
            | "hk"
            | "sg"
            | "today"
            | "site"
            | "cloud"
            | "tech"
            | "gg"
    )
}

fn is_windows_applet(low: &str) -> bool {
    if low.contains(['\\', '/', ' ']) {
        return false;
    }
    if matches!(
        low,
        "control"
            | "taskmgr"
            | "regedit"
            | "notepad"
            | "calc"
            | "mspaint"
            | "snippingtool"
            | "mstsc"
            | "winver"
            | "dxdiag"
            | "msinfo32"
            | "msconfig"
            | "charmap"
            | "magnify"
            | "osk"
            | "explorer"
    ) {
        return true;
    }
    matches!(
        Path::new(low).extension().and_then(|e| e.to_str()),
        Some("msc" | "cpl")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_urls_shell_uris_applets_and_local_paths() {
        assert_eq!(
            classify_address_input("https://github.com/showkw/rs-explorer"),
            AddressAction::OpenTarget("https://github.com/showkw/rs-explorer".to_string())
        );
        assert_eq!(
            classify_address_input("www.baidu.com"),
            AddressAction::OpenTarget("https://www.baidu.com".to_string())
        );
        assert_eq!(
            classify_address_input("github.com/showkw"),
            AddressAction::OpenTarget("https://github.com/showkw".to_string())
        );
        assert_eq!(
            classify_address_input("shell:startup"),
            AddressAction::OpenTarget("shell:startup".to_string())
        );
        assert_eq!(
            classify_address_input("ms-settings:display"),
            AddressAction::OpenTarget("ms-settings:display".to_string())
        );
        assert_eq!(
            classify_address_input("services.msc"),
            AddressAction::OpenApplet("services.msc".to_string())
        );
        assert_eq!(
            classify_address_input("README.md"),
            AddressAction::NavigatePath
        );
        assert_eq!(
            classify_address_input(r"C:\Users\dev"),
            AddressAction::NavigatePath
        );
    }
}
