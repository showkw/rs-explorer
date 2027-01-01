use gpui::{
    App, Bounds, ElementId, ElementInputHandler, Entity, GlobalElementId, LayoutId, PaintQuad,
    Pixels, ShapedLine, Style, TextRun, UnderlineStyle, Window, fill, point, px, relative, size,
};

use super::TextField;

pub(super) struct TextFieldElement {
    pub input: Entity<TextField>,
}

pub(super) struct TextFieldPrepaint {
    line: ShapedLine,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
}

impl gpui::Element for TextFieldElement {
    type RequestLayoutState = ();
    type PrepaintState = TextFieldPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let field = self.input.read(cx);
        let (content, placeholder) = (field.content.clone(), field.placeholder.clone());
        let selected = field.clamp_range(field.selected_range.clone());
        let marked = field.marked_range.clone().map(|r| field.clamp_range(r));
        let focused = field.focus_handle.is_focused(window);
        let (tc, pc, sc, cc) = (
            field.text_color,
            field.placeholder_color,
            field.selection_color,
            field.cursor_color,
        );

        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let (display, color) = if content.is_empty() {
            (placeholder, pc)
        } else {
            (content.clone(), tc)
        };
        let run = TextRun {
            len: display.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: marked.as_ref().map(|_| UnderlineStyle {
                color: Some(cc),
                thickness: px(1.0),
                wavy: false,
            }),
            strikethrough: None,
        };
        let line = window
            .text_system()
            .shape_line(display, font_size, &[run], None);

        let (selection, cursor) = if !focused {
            (None, None)
        } else if !selected.is_empty() && !content.is_empty() {
            let x0 = line.x_for_index(selected.start);
            let x1 = line.x_for_index(selected.end);
            (
                Some(fill(
                    Bounds::from_corners(
                        point(bounds.left() + x0, bounds.top()),
                        point(bounds.left() + x1, bounds.bottom()),
                    ),
                    sc,
                )),
                None,
            )
        } else {
            let x = if content.is_empty() {
                px(0.0)
            } else {
                line.x_for_index(selected.end)
            };
            (
                None,
                Some(fill(
                    Bounds::new(
                        point(bounds.left() + x, bounds.top() + px(1.0)),
                        size(px(1.5), (bounds.size.height - px(2.0)).max(px(10.0))),
                    ),
                    cc,
                )),
            )
        };

        TextFieldPrepaint {
            line,
            cursor,
            selection,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        if let Some(sel) = prepaint.selection.take() {
            window.paint_quad(sel);
        }
        let line = prepaint.line.clone();
        let _ = line.paint(
            bounds.origin,
            window.line_height(),
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        );
        if let Some(cur) = prepaint.cursor.take() {
            window.paint_quad(cur);
        }
        self.input.update(cx, |this, _cx| {
            this.last_layout = Some(line);
            this.last_bounds = Some(bounds);
        });
    }
}
