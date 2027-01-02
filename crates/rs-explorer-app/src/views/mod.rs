mod breadcrumbs;
mod context_menu;
mod extended_menu;
mod home;
mod icon_grid;
mod md_preview;
mod menu_geom;
mod popovers;
mod side_pane;
mod sidebar_tree;
mod this_pc;

pub use breadcrumbs::{
    address_autocomplete_matches, render_address_autocomplete, render_breadcrumbs,
    split_address_prefix,
};
pub use context_menu::cache::{
    MenuCacheKey, PendingPromotedClick, PromotedMenuCache, estimate_builtin_layer1_height,
    match_pending_promoted_item,
};
pub use context_menu::{ContextMenuState, ContextMenuTarget, render_context_menu};
pub use home::{HomeSubTab, render_home_view};
pub use icon_grid::{build_grid_card, grid_layout_metrics, render_icon_grid};
pub use md_preview::{render_highlighted_code_preview, render_markdown_preview};
pub use menu_geom::{
    EXT_ROW_H, EXT_SEP_H, compute_locked_menu_geometry, convert_native_menu_items,
};
pub use popovers::transfer_panel::{TransferUiState, render_transfer_panel};
pub use popovers::{ActivePopover, render_active_popover};
pub use side_pane::{PreviewState, render_side_pane};
pub use sidebar_tree::{NavExtras, build_libraries_section, push_tree_node};
pub use this_pc::{render_linux_view, render_network_view, render_this_pc_view};
