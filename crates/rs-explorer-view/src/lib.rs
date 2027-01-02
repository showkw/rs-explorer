pub mod breadcrumb;
pub mod grouping;
pub mod location;
pub mod tab;
mod tab_nav;
pub mod workspace;

pub use breadcrumb::{
    BreadcrumbSegment, normalize_user_input, parent_directory, parse_breadcrumbs,
};
pub use grouping::{DisplayRow, build_display_rows};
pub use location::TabLocation;
pub use tab::{SelectionMode, TabContentMode, TabState};
pub use workspace::{ExplorerWorkspace, StatusSummary};
