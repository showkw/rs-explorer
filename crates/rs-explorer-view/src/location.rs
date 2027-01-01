use std::path::{Path, PathBuf};

use rs_explorer_core::i18n::{UiLocale, strings_for, system_locale};

use crate::breadcrumb::parent_directory;

/// Active location rendered by a tab — either a native Windows virtual page or a real directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabLocation {
    /// Windows 11 Home ("主文件夹" / "Home") showing Quick Access cards and drives.
    Home,
    /// Windows 11 This PC ("此电脑" / "This PC") showing drives with storage usage bars.
    ThisPc,
    /// Windows 11 Network ("网络" / "Network") showing mapped network shares.
    Network,
    /// Windows 11 Linux ("Linux") showing installed WSL distributions (`\\wsl.localhost\<distro>`).
    Linux,
    /// Independent Argus-style Settings & About tab (`rs-explorer` preferences & diagnostics).
    Settings,
    /// Standard filesystem directory.
    Directory(PathBuf),
}

impl TabLocation {
    #[must_use]
    pub const fn is_virtual(&self) -> bool {
        !matches!(self, Self::Directory(_))
    }

    #[must_use]
    pub const fn is_home(&self) -> bool {
        matches!(self, Self::Home)
    }

    #[must_use]
    pub const fn is_this_pc(&self) -> bool {
        matches!(self, Self::ThisPc)
    }

    #[must_use]
    pub const fn is_settings(&self) -> bool {
        matches!(self, Self::Settings)
    }

    #[must_use]
    pub fn directory_path(&self) -> Option<&Path> {
        match self {
            Self::Directory(path) => Some(path.as_path()),
            Self::Home | Self::ThisPc | Self::Network | Self::Linux | Self::Settings => None,
        }
    }

    /// Display title matching Windows 11 File Explorer in the active OS UI language.
    #[must_use]
    pub fn title(&self) -> String {
        self.title_for(system_locale())
    }

    /// Display title formatted for an explicit [`UiLocale`].
    #[must_use]
    pub fn title_for(&self, locale: UiLocale) -> String {
        let s = strings_for(locale);
        match self {
            Self::Home => s.home.to_string(),
            Self::ThisPc => s.this_pc.to_string(),
            Self::Network => s.network.to_string(),
            Self::Linux => s.linux_wsl.to_string(),
            Self::Settings => s.cmd_settings.to_string(),
            Self::Directory(path) => {
                if let Some(name) = path.file_name() {
                    let text = name.to_string_lossy();
                    if !text.is_empty() {
                        return text.into_owned();
                    }
                }
                path.to_string_lossy().into_owned()
            }
        }
    }

    /// Parent navigation target matching Windows 11 Explorer (`dir -> parent -> This PC -> Home`).
    #[must_use]
    pub fn parent_location(&self) -> Option<Self> {
        match self {
            Self::Home => None,
            Self::ThisPc | Self::Network | Self::Linux | Self::Settings => Some(Self::Home),
            Self::Directory(path) => match parent_directory(path) {
                Some(parent) => Some(Self::Directory(parent)),
                None => Some(Self::ThisPc),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_locations_localize_and_walk_up_hierarchy() {
        assert_eq!(TabLocation::Home.title_for(UiLocale::ZhCn), "主文件夹");
        assert_eq!(TabLocation::Home.title_for(UiLocale::EnUs), "Home");
        assert_eq!(TabLocation::ThisPc.title_for(UiLocale::ZhCn), "此电脑");
        assert_eq!(TabLocation::ThisPc.title_for(UiLocale::EnUs), "This PC");

        let root = TabLocation::Directory(PathBuf::from(r"C:\"));
        assert_eq!(root.parent_location(), Some(TabLocation::ThisPc));
        assert_eq!(
            TabLocation::ThisPc.parent_location(),
            Some(TabLocation::Home)
        );
        assert_eq!(TabLocation::Home.parent_location(), None);
    }
}
