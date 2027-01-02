use std::sync::Arc;

use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, ParentElement, RenderImage,
    StatefulInteractiveElement, Styled, div, img, prelude::*, px,
};
use image::{Frame, RgbaImage};
use rs_explorer_shell::{IconPixels, NativeMenuItem};
use smallvec::smallvec;

use crate::explorer_view::ExplorerApp;
use crate::theme::ExplorerTheme;

/// Exact fixed row & chrome metrics (single source of truth for rendering + submenu alignment).
pub const EXT_ROW_H: f32 = 26.0;
pub const EXT_SEP_H: f32 = 9.0;
pub const MENU_PAD: f32 = 4.0;
pub const MENU_CHROME_TOP: f32 = MENU_PAD + 1.0;
pub const MENU_CHROME_V: f32 = MENU_CHROME_TOP * 2.0;
pub const TOP_SAFE_MARGIN: f32 = 44.0;
/// Guaranteed breathing clearance above the 26px bottom status bar so menus NEVER touch window bottom.
pub const BOTTOM_SAFE_MARGIN: f32 = 38.0;

/// Computed pixel-exact bounding box for a floating GPUI context menu.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuGeometry {
    pub left: f32,
    pub top: f32,
    pub list_h: f32,
    pub box_h: f32,
    pub scrollable: bool,
}

/// Computed pixel-exact bounding box for a cascading submenu aligned to its parent row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubmenuGeometry {
    pub left: f32,
    pub top: f32,
    pub list_h: f32,
    pub box_h: f32,
}

/// GPUI-ready native Windows Shell context menu item with pre-uploaded `RenderImage` icon.
#[derive(Clone)]
pub struct UiNativeMenuItem {
    pub cmd_id: Option<u32>,
    pub verb: Option<String>,
    pub label: String,
    pub is_separator: bool,
    pub disabled: bool,
    pub icon: Option<Arc<RenderImage>>,
    pub children: Vec<UiNativeMenuItem>,
}

/// Convert extracted Win32 Shell menu items & BGRA icon bitmaps into GPUI `RenderImage`s once.
#[must_use]
pub fn convert_native_menu_items(items: Vec<NativeMenuItem>) -> Vec<UiNativeMenuItem> {
    items
        .into_iter()
        .map(|it| UiNativeMenuItem {
            cmd_id: it.cmd_id,
            verb: it.verb,
            label: it.label,
            is_separator: it.is_separator,
            disabled: it.disabled,
            icon: it.icon.and_then(pixels_to_image),
            children: convert_native_menu_items(it.children),
        })
        .collect()
}

fn pixels_to_image(pixels: IconPixels) -> Option<Arc<RenderImage>> {
    let rgba = RgbaImage::from_raw(pixels.width, pixels.height, pixels.bgra)?;
    let frame = Frame::new(rgba);
    Some(Arc::new(RenderImage::new(smallvec![frame])))
}

/// Exact total content height of a list of menu items (`flex_none`, zero flex gap).
#[must_use]
pub fn measure_items_height(items: &[UiNativeMenuItem]) -> f32 {
    items
        .iter()
        .map(|it| {
            if it.is_separator {
                EXT_SEP_H
            } else {
                EXT_ROW_H
            }
        })
        .sum()
}

/// Exact Y offset of `items[index]` from the top of the scrollable content area.
#[must_use]
pub fn item_offset_y(items: &[UiNativeMenuItem], index: usize) -> f32 {
    items
        .iter()
        .take(index)
        .map(|it| {
            if it.is_separator {
                EXT_SEP_H
            } else {
                EXT_ROW_H
            }
        })
        .sum()
}

/// Compute viewport-clamped floating menu coordinates that NEVER clip below the status bar.
#[must_use]
pub fn compute_menu_geometry(
    raw_x: f32,
    raw_y: f32,
    menu_w: f32,
    content_h: f32,
    vp_w: f32,
    vp_h: f32,
) -> MenuGeometry {
    let safe_bottom = (vp_h - BOTTOM_SAFE_MARGIN).max(TOP_SAFE_MARGIN + 140.0);
    let max_box_h = (safe_bottom - TOP_SAFE_MARGIN).clamp(140.0, 520.0);
    let max_list_h = (max_box_h - MENU_CHROME_V).max(100.0);
    let list_h = content_h.max(EXT_ROW_H).min(max_list_h);
    let box_h = list_h + MENU_CHROME_V;
    let scrollable = content_h > max_list_h + 0.5;

    let left = if raw_x + menu_w + 8.0 <= vp_w {
        raw_x.max(8.0)
    } else {
        (raw_x - menu_w)
            .min((vp_w - menu_w - 8.0).max(8.0))
            .max(8.0)
    };

    let top = if raw_y + box_h <= safe_bottom {
        raw_y.max(TOP_SAFE_MARGIN)
    } else if raw_y - box_h >= TOP_SAFE_MARGIN {
        raw_y - box_h
    } else {
        (safe_bottom - box_h).max(TOP_SAFE_MARGIN)
    };

    MenuGeometry {
        left,
        top,
        list_h,
        box_h,
        scrollable,
    }
}

/// Compute viewport-clamped floating menu geometry that locks `(left, top)` on initial open
/// using `reserved_content_h` (built-in items + expected async Shell extensions) so late-arriving
/// third-party items expand strictly downward or scroll internally — NEVER shifting upper buttons.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn compute_locked_menu_geometry(
    raw_x: f32,
    raw_y: f32,
    menu_w: f32,
    actual_content_h: f32,
    reserved_content_h: f32,
    locked_origin: Option<(f32, f32)>,
    vp_w: f32,
    vp_h: f32,
) -> MenuGeometry {
    let safe_bottom = (vp_h - BOTTOM_SAFE_MARGIN).max(TOP_SAFE_MARGIN + 140.0);
    let max_box_h = (safe_bottom - TOP_SAFE_MARGIN).clamp(140.0, 560.0);
    let (left, top) = if let Some((l, t)) = locked_origin {
        (
            l.clamp(8.0, (vp_w - menu_w - 8.0).max(8.0)),
            t.clamp(
                TOP_SAFE_MARGIN,
                (safe_bottom - EXT_ROW_H - MENU_CHROME_V).max(TOP_SAFE_MARGIN),
            ),
        )
    } else {
        let reserve = reserved_content_h.max(actual_content_h);
        let initial = compute_menu_geometry(raw_x, raw_y, menu_w, reserve, vp_w, vp_h);
        (initial.left, initial.top)
    };
    let avail_box_h = (safe_bottom - top)
        .min(max_box_h)
        .max(EXT_ROW_H + MENU_CHROME_V);
    let max_list_h = (avail_box_h - MENU_CHROME_V).max(EXT_ROW_H);
    let list_h = actual_content_h.max(EXT_ROW_H).min(max_list_h);
    let box_h = list_h + MENU_CHROME_V;
    let scrollable = actual_content_h > max_list_h + 0.5;
    MenuGeometry {
        left,
        top,
        list_h,
        box_h,
        scrollable,
    }
}

/// Compute pixel-aligned cascading submenu geometry anchored directly beside its parent row,
/// accounting for the parent's exact scroll offset and flipping upward/leftward near edges.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn compute_submenu_geometry(
    parent_left: f32,
    parent_top: f32,
    parent_w: f32,
    parent_box_h: f32,
    row_y_in_parent: f32,
    scroll_offset_y: f32,
    sub_w: f32,
    sub_content_h: f32,
    vp_w: f32,
    vp_h: f32,
) -> SubmenuGeometry {
    let safe_bottom = (vp_h - BOTTOM_SAFE_MARGIN).max(TOP_SAFE_MARGIN + 140.0);
    let max_box_h = (safe_bottom - TOP_SAFE_MARGIN).clamp(140.0, 520.0);
    let max_list_h = (max_box_h - MENU_CHROME_V).max(100.0);
    let list_h = sub_content_h.max(EXT_ROW_H).min(max_list_h);
    let box_h = list_h + MENU_CHROME_V;

    let left = if parent_left + parent_w + sub_w + 8.0 <= vp_w {
        parent_left + parent_w - 4.0
    } else {
        (parent_left - sub_w + 4.0).max(8.0)
    };

    let min_row_y = parent_top + MENU_CHROME_TOP;
    let max_row_y = (parent_top + parent_box_h - MENU_CHROME_TOP - EXT_ROW_H).max(min_row_y);
    let row_top = (parent_top + MENU_CHROME_TOP + row_y_in_parent + scroll_offset_y)
        .clamp(min_row_y, max_row_y);
    let desired_top = row_top - MENU_CHROME_TOP;

    let top = if desired_top + box_h <= safe_bottom {
        desired_top.max(TOP_SAFE_MARGIN)
    } else {
        (row_top + EXT_ROW_H + MENU_CHROME_TOP - box_h)
            .min(safe_bottom - box_h)
            .max(TOP_SAFE_MARGIN)
    };

    SubmenuGeometry {
        left,
        top,
        list_h,
        box_h,
    }
}

/// Select top third-party / Windows app Shell extensions to promote onto the Layer 1 Fluent menu.
#[must_use]
pub fn select_promoted_layer1_items(
    items: &[UiNativeMenuItem],
    is_background: bool,
) -> Vec<(usize, &UiNativeMenuItem)> {
    const BUILTIN_VERBS: &[&str] = &[
        "open",
        "cut",
        "copy",
        "paste",
        "rename",
        "delete",
        "properties",
        "copyaspath",
        "link",
        "pintohome",
        "unpinfromhome",
        "pintostartscreen",
        "sendto",
        "previousversions",
        "library",
        "opennewwindow",
        "explore",
        "find",
        "openas",
        "runas",
        "print",
        "printto",
        "refresh",
        "view",
        "arrange",
        "sort",
        "groupby",
        "customize",
        "new",
        "paste shortcut",
        "windows.modernshare",
        "share",
        "format",
        "eject",
        "encrypt-bde",
        "encrypt-bde-elev",
        "manage-bde",
        "unlock-bde",
        "decrypt-bde",
        "shred",
        "wipe",
    ];
    const BUILTIN_PREFIXES: &[&str] = &[
        "打开(",
        "剪切(",
        "复制(",
        "粘贴(",
        "重命名(",
        "删除(",
        "属性(",
        "复制文件地址",
        "创建快捷方式",
        "固定到快速访问",
        "固定到“开始”",
        "固定到\"开始\"",
        "还原以前的版本",
        "发送到(",
        "包含到库中",
        "刷新(",
        "打开方式",
        "新建(",
        "排序方式",
        "查看(",
        "分组依据",
        "自定义此文件夹",
        "授予访问权限",
        "共享(",
        "open",
        "cut",
        "copy",
        "paste",
        "rename",
        "delete",
        "properties",
        "copy as path",
        "create shortcut",
        "pin to quick access",
        "pin to start",
        "restore previous versions",
        "send to",
        "include in library",
        "refresh",
        "open with",
        "new",
        "sort by",
        "view",
        "group by",
        "customize this folder",
        "give access to",
        "share",
        "格式化",
        "弹出",
        "启用 bitlocker",
        "关闭 bitlocker",
        "粉碎",
        "format",
        "eject",
        "turn on bitlocker",
        "turn off bitlocker",
        "shred",
        "wipe",
    ];

    let mut out = Vec::new();
    let max_items = if is_background { 5 } else { 7 };

    for (ix, item) in items.iter().enumerate() {
        if item.is_separator || item.disabled {
            continue;
        }
        if let Some(ref verb) = item.verb
            && BUILTIN_VERBS.iter().any(|b| verb == b)
        {
            continue;
        }
        let lower = item.label.trim().to_lowercase();
        if matches!(
            lower.as_str(),
            "打开" | "剪切" | "复制" | "粘贴" | "删除" | "属性" | "刷新"
        ) || BUILTIN_PREFIXES.iter().any(|p| lower.starts_with(p))
        {
            continue;
        }
        out.push((ix, item));
        if out.len() >= max_items {
            break;
        }
    }
    out
}

/// Render a cascading native submenu panel positioned pixel-for-pixel beside its parent item.
pub fn render_cascading_submenu(
    session_id: u64,
    children: Vec<UiNativeMenuItem>,
    geom: SubmenuGeometry,
    sub_w: f32,
    theme: &ExplorerTheme,
    cx: &mut Context<ExplorerApp>,
) -> impl IntoElement + use<> {
    div()
        .id("extended-submenu")
        .absolute()
        .left(px(geom.left))
        .top(px(geom.top))
        .w(px(sub_w))
        .p(px(MENU_PAD))
        .rounded(px(8.0))
        .bg(theme.surface_bg)
        .border_1()
        .border_color(theme.border)
        .shadow_lg()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .id("extended-submenu-scroll")
                .h(px(geom.list_h))
                .w_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(children.into_iter().enumerate().map(|(cix, child)| {
                    if child.is_separator {
                        return div()
                            .h(px(EXT_SEP_H))
                            .w_full()
                            .flex_none()
                            .flex()
                            .items_center()
                            .child(div().h(px(1.0)).w_full().bg(theme.border_subtle))
                            .into_any_element();
                    }
                    let cmd_id = child.cmd_id;
                    let disabled = child.disabled;
                    div()
                        .id(("ext-sub-item", cix))
                        .h(px(EXT_ROW_H))
                        .w_full()
                        .flex_none()
                        .px_2()
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .gap_2()
                        .opacity(if disabled { 0.45 } else { 1.0 })
                        .when(!disabled, |el| {
                            el.cursor_pointer()
                                .hover(|st| st.bg(theme.row_hover_bg))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(id) = cmd_id {
                                        this.invoke_native_menu_command(session_id, id, cx);
                                    }
                                }))
                        })
                        .child(if let Some(ref ic) = child.icon {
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
                                .child(child.label),
                        )
                        .into_any_element()
                })),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_item(label: &str, sep: bool) -> UiNativeMenuItem {
        UiNativeMenuItem {
            cmd_id: (!sep).then_some(1),
            verb: None,
            label: label.to_string(),
            is_separator: sep,
            disabled: false,
            icon: None,
            children: Vec::new(),
        }
    }

    #[test]
    fn tall_menu_never_clips_bottom_and_flips_cleanly() {
        let items: Vec<_> = (0..28)
            .map(|i| fake_item(&format!("Item {i}"), i % 7 == 6))
            .collect();
        let content_h = measure_items_height(&items);
        let vp_h = 720.0;
        let g = compute_menu_geometry(250.0, 220.0, 276.0, content_h, 1200.0, vp_h);
        assert!(g.scrollable);
        assert!(g.top >= TOP_SAFE_MARGIN);
        assert!(g.top + g.box_h <= vp_h - BOTTOM_SAFE_MARGIN + 0.01);
    }

    #[test]
    fn submenu_aligns_pixel_for_pixel_with_parent_row_and_scroll_offset() {
        let items = vec![
            fake_item("A", false),
            fake_item("B", false),
            fake_item("", true),
            fake_item("PowerShell 7", false),
        ];
        let row_y = item_offset_y(&items, 3);
        let sub = compute_submenu_geometry(
            200.0,
            100.0,
            276.0,
            300.0,
            row_y,
            -26.0,
            244.0,
            EXT_ROW_H * 2.0,
            1200.0,
            800.0,
        );
        let expected_row_top = 100.0 + MENU_CHROME_TOP + row_y - 26.0;
        assert!((sub.top + MENU_CHROME_TOP - expected_row_top).abs() < 0.01);
    }

    #[test]
    fn locked_layer1_menu_never_shifts_top_when_async_extensions_arrive() {
        let builtin_h = 270.0;
        let ext_h = EXT_SEP_H + 7.0 * EXT_ROW_H;
        let full_h = builtin_h + ext_h;
        let vp_w = 1280.0;
        let vp_h = 720.0;
        for raw_y in [60.0_f32, 260.0, 400.0, 540.0, 660.0] {
            let initial = compute_locked_menu_geometry(
                180.0, raw_y, 264.0, builtin_h, full_h, None, vp_w, vp_h,
            );
            let after_ext = compute_locked_menu_geometry(
                180.0,
                raw_y,
                264.0,
                full_h,
                full_h,
                Some((initial.left, initial.top)),
                vp_w,
                vp_h,
            );
            assert!(
                (after_ext.top - initial.top).abs() < 0.001,
                "raw_y={raw_y}: top shifted from {} to {}",
                initial.top,
                after_ext.top
            );
            assert!((after_ext.left - initial.left).abs() < 0.001);
            assert!(after_ext.top >= TOP_SAFE_MARGIN);
            assert!(after_ext.top + after_ext.box_h <= vp_h - BOTTOM_SAFE_MARGIN + 0.01);
        }
    }
}
