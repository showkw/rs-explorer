use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, RenderImage, SharedString,
    StatefulInteractiveElement, Styled, div, img, prelude::*, px,
};

use super::ContextMenuTarget;
use super::widgets::QUICK_BAR_H;
use crate::explorer_view::ExplorerApp;
use crate::theme::{ExplorerTheme, fluent_icons};
use crate::views::menu_geom::{
    EXT_ROW_H, EXT_SEP_H, UiNativeMenuItem, select_promoted_layer1_items,
};

const MAX_CACHED_MENU_KINDS: usize = 32;

/// Target category key used to cache last-seen promoted Layer-1 third-party Shell extensions
/// so subsequent right-clicks open immediately at final height with zero layout jump.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MenuCacheKey {
    Directory,
    MultiSelection,
    FileExt(String),
    Background,
    Drive,
    ThisPc,
}

impl MenuCacheKey {
    #[must_use]
    pub fn from_target(target: &ContextMenuTarget) -> Self {
        match target {
            ContextMenuTarget::Entries {
                paths,
                primary_path,
                primary_is_dir,
                ..
            } => {
                if paths.len() > 1 {
                    Self::MultiSelection
                } else if *primary_is_dir {
                    Self::Directory
                } else {
                    let ext = primary_path
                        .extension()
                        .map(|e| e.to_string_lossy().to_ascii_lowercase())
                        .unwrap_or_default();
                    Self::FileExt(ext)
                }
            }
            ContextMenuTarget::Background { .. } => Self::Background,
            ContextMenuTarget::Drive { .. } => Self::Drive,
            ContextMenuTarget::ThisPc { .. } => Self::ThisPc,
        }
    }
}

/// Lightweight cached visual preview of a promoted Layer-1 Shell extension item.
#[derive(Clone)]
pub struct CachedPromotedItem {
    pub verb: Option<String>,
    pub label: String,
    pub has_submenu: bool,
    pub icon: Option<Arc<RenderImage>>,
}

/// Click on a cached promoted item captured during the tiny window before COM STA `ContextMenuReady`
/// binds live `cmd_id`s; executed automatically once the matching `session_id` arrives.
#[derive(Debug, Clone)]
pub struct PendingPromotedClick {
    pub verb: Option<String>,
    pub label: String,
    pub want_submenu: bool,
}

/// Bounded in-memory cache of promoted Layer-1 Shell extensions keyed by [`MenuCacheKey`].
#[derive(Default)]
pub struct PromotedMenuCache {
    map: HashMap<MenuCacheKey, Vec<CachedPromotedItem>>,
    order: VecDeque<MenuCacheKey>,
}

impl PromotedMenuCache {
    #[must_use]
    pub fn get(&self, key: &MenuCacheKey) -> Option<&[CachedPromotedItem]> {
        self.map.get(key).map(Vec::as_slice)
    }

    pub fn insert(&mut self, key: MenuCacheKey, items: Vec<CachedPromotedItem>) {
        if !self.map.contains_key(&key) {
            self.order.push_back(key.clone());
            while self.order.len() > MAX_CACHED_MENU_KINDS {
                if let Some(evicted) = self.order.pop_front() {
                    self.map.remove(&evicted);
                }
            }
        }
        self.map.insert(key, items);
    }

    #[must_use]
    pub fn snapshot_from_native(
        items: &[UiNativeMenuItem],
        is_background: bool,
    ) -> Vec<CachedPromotedItem> {
        select_promoted_layer1_items(items, is_background)
            .into_iter()
            .map(|(_, item)| CachedPromotedItem {
                verb: item.verb.clone(),
                label: item.label.clone(),
                has_submenu: !item.children.is_empty(),
                icon: item.icon.clone(),
            })
            .collect()
    }
}

/// Exact built-in Layer-1 height (quick bar + built-in actions + bottom "Show more options"),
/// matching `render_context_menu` so initial anchor locking reserves pixel-exact headroom.
#[must_use]
pub fn estimate_builtin_layer1_height(target: &ContextMenuTarget) -> f32 {
    let mut h = match target {
        ContextMenuTarget::ThisPc { .. } => 0.0,
        ContextMenuTarget::Background { can_paste, .. } if !*can_paste => 0.0,
        _ => QUICK_BAR_H + EXT_SEP_H,
    };
    match target {
        ContextMenuTarget::Entries {
            paths,
            primary_path,
            primary_is_dir,
            ..
        } => {
            let single = paths.len() == 1;
            let ext_lower = primary_path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            h += EXT_ROW_H; // Open
            if *primary_is_dir && single {
                h += EXT_ROW_H * 3.0;
            } else if !*primary_is_dir && single {
                h += EXT_ROW_H * 2.0;
                if matches!(
                    ext_lower.as_str(),
                    "exe" | "msi" | "bat" | "cmd" | "ps1" | "msc"
                ) {
                    h += EXT_ROW_H;
                }
            }
            h += EXT_ROW_H; // Extract all OR Compress to ZIP
            h += EXT_ROW_H * 2.0; // Copy path + Properties
        }
        ContextMenuTarget::Background { .. } => h += EXT_ROW_H * 6.0,
        ContextMenuTarget::ThisPc { .. } => h += EXT_ROW_H * 6.0 + EXT_SEP_H,
        ContextMenuTarget::Drive { in_sidebar, .. } => {
            if *in_sidebar {
                h += EXT_ROW_H + EXT_SEP_H;
            }
            h += EXT_ROW_H * 7.0;
        }
    }
    h + EXT_SEP_H + EXT_ROW_H // Bottom divider + "Show more options"
}

/// Strictly match a premature cached-item click ONLY within the live Layer-1 promoted subset,
/// enforcing submenu-kind parity, no verb-to-label downgrade, and unique label matching when
/// `verb` is `None` so an outdated preview can never execute a different or unpromoted COM verb.
#[must_use]
pub fn match_pending_promoted_item(
    items: &[UiNativeMenuItem],
    is_background: bool,
    pending: &PendingPromotedClick,
) -> Option<(usize, Option<u32>, bool)> {
    let promoted = select_promoted_layer1_items(items, is_background);
    let want_label = pending.label.trim();
    let matches: Vec<(usize, Option<u32>, bool)> = promoted
        .into_iter()
        .filter_map(|(ix, it)| {
            let has_sub = !it.children.is_empty();
            if has_sub != pending.want_submenu {
                return None;
            }
            if !it.label.trim().eq_ignore_ascii_case(want_label) {
                return None;
            }
            match (&pending.verb, &it.verb) {
                (Some(wv), Some(lv)) if lv.eq_ignore_ascii_case(wv) => {
                    Some((ix, it.cmd_id, has_sub))
                }
                (None, None) => Some((ix, it.cmd_id, has_sub)),
                _ => None,
            }
        })
        .collect();
    if matches.len() == 1 {
        Some(matches[0])
    } else {
        None
    }
}

/// Render live Layer-1 promoted Shell extension rows and return `(rows, row_offsets_y, height)`.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_live_promoted_rows(
    promoted: &[(usize, &UiNativeMenuItem)],
    session_id: u64,
    hovered_submenu: Option<usize>,
    start_y: f32,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> (Vec<AnyElement>, Vec<(usize, f32)>, f32) {
    let mut rows = Vec::with_capacity(promoted.len());
    let mut offsets = Vec::with_capacity(promoted.len());
    let mut y = start_y;
    for (orig_ix, item) in promoted {
        let orig_ix = *orig_ix;
        let has_sub = !item.children.is_empty();
        let active_sub = hovered_submenu == Some(orig_ix);
        let cmd_id = item.cmd_id;
        let font = icon_font.clone();
        offsets.push((orig_ix, y));
        rows.push(
            div()
                .id(("ctx-promoted", orig_ix))
                .h(px(EXT_ROW_H))
                .w_full()
                .flex_none()
                .px_2p5()
                .rounded(px(5.0))
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .cursor_pointer()
                .bg(if active_sub {
                    theme.row_hover_bg
                } else {
                    ExplorerTheme::transparent()
                })
                .hover(|st| st.bg(theme.row_hover_bg))
                .on_mouse_move(cx.listener(move |this, _: &gpui::MouseMoveEvent, _, cx| {
                    this.set_hovered_submenu(has_sub.then_some(orig_ix), cx);
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if has_sub {
                        this.set_hovered_submenu(Some(orig_ix), cx);
                    } else if let Some(id) = cmd_id {
                        this.invoke_native_menu_command(session_id, id, cx);
                    }
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .overflow_hidden()
                        .child(if let Some(ref ic) = item.icon {
                            img(ic.clone())
                                .w(px(16.0))
                                .h(px(16.0))
                                .flex_none()
                                .into_any_element()
                        } else {
                            div().w(px(16.0)).h(px(16.0)).flex_none().into_any_element()
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .child(item.label.clone()),
                        ),
                )
                .when(has_sub, |el| {
                    el.child(
                        div()
                            .font_family(font)
                            .text_size(px(9.0))
                            .text_color(theme.text_muted)
                            .child(fluent_icons::CHEVRON_RIGHT),
                    )
                })
                .into_any_element(),
        );
        y += EXT_ROW_H;
    }
    (rows, offsets, y - start_y)
}

/// Render cached Layer-1 promoted extension rows at `t = 0ms` while COM STA binds live `cmd_id`s.
pub(super) fn render_cached_promoted_rows(
    cached: &[CachedPromotedItem],
    pending: Option<&PendingPromotedClick>,
    icon_font: &SharedString,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> Vec<AnyElement> {
    cached
        .iter()
        .enumerate()
        .map(|(ix, item)| {
            let click_payload = PendingPromotedClick {
                verb: item.verb.clone(),
                label: item.label.clone(),
                want_submenu: item.has_submenu,
            };
            let is_pending = pending.is_some_and(|p| p.label == item.label);
            let font = icon_font.clone();
            div()
                .id(("ctx-promoted-cached", ix))
                .h(px(EXT_ROW_H))
                .w_full()
                .flex_none()
                .px_2p5()
                .rounded(px(5.0))
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .cursor_pointer()
                .bg(if is_pending {
                    theme.row_hover_bg
                } else {
                    ExplorerTheme::transparent()
                })
                .hover(|st| st.bg(theme.row_hover_bg))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.queue_cached_promoted_click(click_payload.clone(), cx);
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .overflow_hidden()
                        .child(if let Some(ref ic) = item.icon {
                            img(ic.clone())
                                .w(px(16.0))
                                .h(px(16.0))
                                .flex_none()
                                .into_any_element()
                        } else {
                            div().w(px(16.0)).h(px(16.0)).flex_none().into_any_element()
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .child(item.label.clone()),
                        ),
                )
                .when(item.has_submenu, |el| {
                    el.child(
                        div()
                            .font_family(font)
                            .text_size(px(9.0))
                            .text_color(theme.text_muted)
                            .child(fluent_icons::CHEVRON_RIGHT),
                    )
                })
                .into_any_element()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(verb: Option<&str>, label: &str, cmd_id: u32, sub: bool) -> UiNativeMenuItem {
        UiNativeMenuItem {
            cmd_id: Some(cmd_id),
            verb: verb.map(str::to_string),
            label: label.to_string(),
            is_separator: false,
            disabled: false,
            icon: None,
            children: if sub {
                vec![UiNativeMenuItem {
                    cmd_id: Some(cmd_id + 100),
                    verb: None,
                    label: "Child".to_string(),
                    is_separator: false,
                    disabled: false,
                    icon: None,
                    children: Vec::new(),
                }]
            } else {
                Vec::new()
            },
        }
    }

    #[test]
    fn pending_promoted_match_blocks_verb_downgrade_destructive_and_ambiguous_items() {
        let live = vec![
            mk(Some("format"), "格式化...", 1, false),
            mk(Some("other_verb"), "Open in Editor", 2, false),
            mk(None, "Duplicate Label", 3, false),
            mk(None, "Duplicate Label", 4, false),
            mk(Some("zed"), "通过 Zed 打开", 5, false),
            mk(None, "7-Zip", 6, true),
        ];
        assert!(
            match_pending_promoted_item(
                &live,
                false,
                &PendingPromotedClick {
                    verb: Some("format".to_string()),
                    label: "格式化...".to_string(),
                    want_submenu: false,
                }
            )
            .is_none()
        );
        assert!(
            match_pending_promoted_item(
                &live,
                false,
                &PendingPromotedClick {
                    verb: Some("expected_verb".to_string()),
                    label: "Open in Editor".to_string(),
                    want_submenu: false,
                }
            )
            .is_none()
        );
        assert!(
            match_pending_promoted_item(
                &live,
                false,
                &PendingPromotedClick {
                    verb: None,
                    label: "Duplicate Label".to_string(),
                    want_submenu: false,
                }
            )
            .is_none()
        );
        assert!(
            match_pending_promoted_item(
                &live,
                false,
                &PendingPromotedClick {
                    verb: None,
                    label: "7-Zip".to_string(),
                    want_submenu: false,
                }
            )
            .is_none()
        );
        assert_eq!(
            match_pending_promoted_item(
                &live,
                false,
                &PendingPromotedClick {
                    verb: Some("zed".to_string()),
                    label: "通过 Zed 打开".to_string(),
                    want_submenu: false,
                }
            ),
            Some((4, Some(5), false))
        );
    }

    #[test]
    fn background_menu_height_omits_quick_bar_when_clipboard_cannot_paste() {
        let with_paste = estimate_builtin_layer1_height(&ContextMenuTarget::Background {
            dir: std::path::PathBuf::from(r"C:\Temp"),
            can_paste: true,
        });
        let without_paste = estimate_builtin_layer1_height(&ContextMenuTarget::Background {
            dir: std::path::PathBuf::from(r"C:\Temp"),
            can_paste: false,
        });
        assert!((with_paste - without_paste - (QUICK_BAR_H + EXT_SEP_H)).abs() < 0.01);
    }
}
