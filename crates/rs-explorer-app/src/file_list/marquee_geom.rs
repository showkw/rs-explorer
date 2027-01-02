use std::ops::RangeInclusive;

/// Compute vertical slot indices intersected by a marquee box in Details view.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn intersect_details_slots(
    min_x: f32,
    max_x: f32,
    min_y: f32,
    max_y: f32,
    row_left: f32,
    row_right: f32,
    list_top: f32,
    scroll_y: f32,
    row_h: f32,
    total_slots: usize,
) -> Option<RangeInclusive<usize>> {
    if total_slots == 0
        || row_h <= 1.0
        || max_x < row_left
        || min_x > row_right
        || max_y <= list_top
    {
        return None;
    }
    let vis_top = min_y.max(list_top);
    let content_top = (vis_top - list_top + scroll_y).max(0.0);
    let content_bot = max_y - list_top + scroll_y;
    if content_bot <= 0.0 || content_bot <= content_top {
        return None;
    }
    let first = (content_top / row_h).floor() as usize;
    let last = ((content_bot - 0.5).max(0.0) / row_h).floor() as usize;
    if first >= total_slots {
        return None;
    }
    Some(first..=last.min(total_slots - 1))
}

/// Compute visible item indices intersected by a marquee box in row-major Icon Grid / Tiles / Content views.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn intersect_grid_indices(
    min_x: f32,
    max_x: f32,
    min_y: f32,
    max_y: f32,
    origin_x: f32,
    origin_y: f32,
    scroll_y: f32,
    card_w: f32,
    gap_x: f32,
    row_h: f32,
    cols: usize,
    item_count: usize,
) -> Vec<usize> {
    if item_count == 0 || cols == 0 || row_h <= 1.0 || card_w <= 1.0 || max_y <= origin_y {
        return Vec::new();
    }
    let vis_top = min_y.max(origin_y);
    let content_top = (vis_top - origin_y + scroll_y).max(0.0);
    let content_bot = max_y - origin_y + scroll_y;
    if content_bot <= 0.0 || content_bot <= content_top {
        return Vec::new();
    }
    let total_rows = item_count.div_ceil(cols);
    let first_row = (content_top / row_h).floor() as usize;
    if first_row >= total_rows {
        return Vec::new();
    }
    let last_row = (((content_bot - 0.5).max(0.0) / row_h).floor() as usize).min(total_rows - 1);

    let pad_x = 20.0_f32;
    let stride = card_w + gap_x;
    let mut hits = Vec::new();
    for r in first_row..=last_row {
        for c in 0..cols {
            let idx = r.saturating_mul(cols) + c;
            if idx >= item_count {
                break;
            }
            let x0 = origin_x + pad_x + (c as f32) * stride;
            let x1 = x0 + card_w;
            if max_x >= x0 && min_x <= x1 {
                hits.push(idx);
            }
        }
    }
    hits
}

/// Compute visible item indices intersected by a marquee box in column-major `ViewMode::List`
/// (supports arbitrary column counts in O(intersected cols) without truncation).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn intersect_list_column_indices(
    min_x: f32,
    max_x: f32,
    min_y: f32,
    max_y: f32,
    origin_x: f32,
    origin_y: f32,
    scroll_x: f32,
    rows_per_col: usize,
    item_count: usize,
) -> Vec<usize> {
    if item_count == 0 || rows_per_col == 0 || max_x <= origin_x || max_y <= origin_y {
        return Vec::new();
    }
    let vis_min_x = min_x.max(origin_x);
    let vis_min_y = min_y.max(origin_y);
    let col_w = 232.0_f32;
    let col_gap = 12.0_f32;
    let stride = col_w + col_gap;
    let pad_x = 16.0_f32;
    let pad_y = 8.0_f32;
    let row_h = 25.0_f32;
    let total_cols = item_count.div_ceil(rows_per_col);
    let rel_top = (vis_min_y - origin_y - pad_y).max(0.0);
    let rel_bot = max_y - origin_y - pad_y;
    if rel_bot <= 0.0 || rel_bot <= rel_top {
        return Vec::new();
    }
    let first_r = (rel_top / row_h).floor() as usize;
    let last_r = (((rel_bot - 0.5).max(0.0) / row_h).floor() as usize).min(rows_per_col - 1);

    let left_content = (vis_min_x - origin_x - pad_x + scroll_x).max(0.0);
    let right_content = max_x - origin_x - pad_x + scroll_x;
    if right_content < 0.0 {
        return Vec::new();
    }
    let first_col = (left_content / stride).floor() as usize;
    let last_col = ((right_content / stride).floor() as usize).min(total_cols.saturating_sub(1));
    if first_col >= total_cols {
        return Vec::new();
    }

    let mut hits = Vec::new();
    for col in first_col..=last_col {
        let x0 = origin_x + pad_x - scroll_x + (col as f32) * stride;
        let x1 = x0 + col_w;
        if max_x < x0 || vis_min_x > x1 {
            continue;
        }
        for r in first_r..=last_r {
            let idx = col.saturating_mul(rows_per_col) + r;
            if idx < item_count {
                hits.push(idx);
            }
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::grid_layout_metrics;
    use rs_explorer_core::config::ViewMode;

    #[test]
    fn details_marquee_intersects_exact_rows_and_ignores_right_whitespace() {
        let miss = intersect_details_slots(
            700.0, 820.0, 140.0, 260.0, 244.0, 660.0, 120.0, 0.0, 30.0, 20,
        );
        assert_eq!(miss, None);

        let hit = intersect_details_slots(
            300.0, 720.0, 155.0, 235.0, 244.0, 660.0, 120.0, 60.0, 30.0, 20,
        );
        assert_eq!(hit, Some(3..=5));

        let above_header = intersect_details_slots(
            300.0, 500.0, 40.0, 90.0, 244.0, 660.0, 120.0, 300.0, 30.0, 20,
        );
        assert_eq!(above_header, None);
    }

    #[test]
    fn grid_and_list_marquee_intersect_expected_tiles() {
        let (card_w, gap_x, row_h) = grid_layout_metrics(ViewMode::LargeIcons);
        let col2 = intersect_grid_indices(
            488.0, 500.0, 130.0, 150.0, 224.0, 120.0, 0.0, card_w, gap_x, row_h, 4, 10,
        );
        assert_eq!(col2, vec![2]);

        let list_hits =
            intersect_list_column_indices(240.0, 500.0, 130.0, 180.0, 224.0, 120.0, 0.0, 5, 12);
        assert_eq!(list_hits, vec![0, 1, 2, 5, 6, 7]);

        let far_col = 70usize;
        let scroll_x = (far_col as f32) * 244.0;
        let far_hits = intersect_list_column_indices(
            245.0, 300.0, 130.0, 150.0, 224.0, 120.0, scroll_x, 5, 500,
        );
        assert_eq!(far_hits, vec![far_col * 5]);
    }
}
