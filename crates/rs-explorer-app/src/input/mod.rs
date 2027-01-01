mod element;
mod helpers;

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, Hsla, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, ShapedLine, SharedString, UTF16Selection,
    Window, div, point, prelude::*, px,
};

use self::element::TextFieldElement;
use self::helpers::{
    clamp_boundary as clamp_b, clamp_range as clamp_r, next_grapheme, next_word_boundary,
    offset_from_utf16 as from_u16, offset_to_utf16 as to_u16, prev_grapheme, prev_word_boundary,
};

/// Events emitted by [`TextField`] to parent views.
#[derive(Debug, Clone)]
pub enum TextFieldEvent {
    Changed(String),
    Submit(String),
    Cancel,
    TabNext(String),
    TabPrev(String),
    MoveUp,
    MoveDown,
}

/// Native IME-aware single-line text input for address bar, live search, and inline F2 rename.
pub struct TextField {
    pub(super) focus_handle: FocusHandle,
    pub(super) content: SharedString,
    pub(super) placeholder: SharedString,
    pub(super) selected_range: Range<usize>,
    pub(super) selection_anchor: usize,
    pub(super) is_selecting: bool,
    pub(super) marked_range: Option<Range<usize>>,
    pub(super) last_layout: Option<ShapedLine>,
    pub(super) last_bounds: Option<Bounds<Pixels>>,
    pub(super) text_color: Hsla,
    pub(super) placeholder_color: Hsla,
    pub(super) selection_color: Hsla,
    pub(super) cursor_color: Hsla,
}

impl EventEmitter<TextFieldEvent> for TextField {}

impl Focusable for TextField {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextField {
    #[must_use]
    pub fn new(
        placeholder: impl Into<SharedString>,
        text_color: Hsla,
        placeholder_color: Hsla,
        selection_color: Hsla,
        cursor_color: Hsla,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: SharedString::default(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_anchor: 0,
            is_selecting: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            text_color,
            placeholder_color,
            selection_color,
            cursor_color,
        }
    }

    pub fn update_colors(
        &mut self,
        text_color: Hsla,
        placeholder_color: Hsla,
        selection_color: Hsla,
        cursor_color: Hsla,
    ) {
        self.text_color = text_color;
        self.placeholder_color = placeholder_color;
        self.selection_color = selection_color;
        self.cursor_color = cursor_color;
    }

    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let next: SharedString = placeholder.into();
        if self.placeholder != next {
            self.placeholder = next;
            cx.notify();
        }
    }

    #[must_use]
    pub fn text(&self) -> String {
        self.content.to_string()
    }

    #[must_use]
    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window)
    }

    pub fn set_text(
        &mut self,
        value: impl Into<String>,
        selection: Option<Range<usize>>,
        cx: &mut Context<Self>,
    ) {
        let s = value.into();
        let len = s.len();
        self.content = s.into();
        self.marked_range = None;
        self.selected_range = match selection {
            Some(r) => self.clamp_range(r),
            None => len..len,
        };
        self.selection_anchor = self.selected_range.start;
        self.is_selecting = false;
        cx.notify();
    }

    pub fn focus_and_select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_anchor = 0;
        self.is_selecting = false;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub fn focus_with_selection(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.clamp_range(range);
        self.selection_anchor = self.selected_range.start;
        self.is_selecting = false;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(super) fn clamp_boundary(&self, offset: usize) -> usize {
        clamp_b(&self.content, offset)
    }

    pub(super) fn clamp_range(&self, range: Range<usize>) -> Range<usize> {
        clamp_r(&self.content, range)
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        let (ctrl, shift) = (ks.modifiers.control, ks.modifiers.shift);

        match ks.key.as_str() {
            "enter" | "numpadenter" => cx.emit(TextFieldEvent::Submit(self.content.to_string())),
            "escape" => cx.emit(TextFieldEvent::Cancel),
            "up" => cx.emit(TextFieldEvent::MoveUp),
            "down" => cx.emit(TextFieldEvent::MoveDown),
            "tab" => {
                if shift {
                    cx.emit(TextFieldEvent::TabPrev(self.content.to_string()));
                } else {
                    cx.emit(TextFieldEvent::TabNext(self.content.to_string()));
                }
            }
            "backspace" => {
                if self.selected_range.is_empty() {
                    let prev = if ctrl {
                        self.prev_word_boundary(self.selected_range.start)
                    } else {
                        self.prev_boundary(self.selected_range.start)
                    };
                    self.selected_range = prev..self.selected_range.start;
                }
                self.replace_text_in_range(None, "", window, cx);
            }
            "delete" => {
                if self.selected_range.is_empty() {
                    let next = self.next_boundary(self.selected_range.end);
                    self.selected_range = self.selected_range.end..next;
                }
                self.replace_text_in_range(None, "", window, cx);
            }
            "left" => {
                let active = self.active_cursor();
                let next_pos = if ctrl {
                    self.prev_word_boundary(active)
                } else if !shift && !self.selected_range.is_empty() {
                    self.selected_range.start
                } else {
                    self.prev_boundary(active)
                };
                self.set_cursor_or_extend(next_pos, shift);
                cx.notify();
            }
            "right" => {
                let active = self.active_cursor();
                let next_pos = if ctrl {
                    self.next_word_boundary(active)
                } else if !shift && !self.selected_range.is_empty() {
                    self.selected_range.end
                } else {
                    self.next_boundary(active)
                };
                self.set_cursor_or_extend(next_pos, shift);
                cx.notify();
            }
            "home" => {
                self.set_cursor_or_extend(0, shift);
                cx.notify();
            }
            "end" => {
                let len = self.content.len();
                self.set_cursor_or_extend(len, shift);
                cx.notify();
            }
            "a" if ctrl => {
                self.selection_anchor = 0;
                self.selected_range = 0..self.content.len();
                cx.notify();
            }
            "c" if ctrl => {
                let range = self.clamp_range(self.selected_range.clone());
                if !range.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.content[range].to_string(),
                    ));
                }
            }
            "x" if ctrl => {
                let range = self.clamp_range(self.selected_range.clone());
                if !range.is_empty() {
                    self.selected_range = range.clone();
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.content[range].to_string(),
                    ));
                    self.replace_text_in_range(None, "", window, cx);
                }
            }
            "v" if ctrl => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    let single = text.replace(['\r', '\n'], "");
                    self.replace_text_in_range(None, &single, window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn prev_boundary(&self, offset: usize) -> usize {
        prev_grapheme(&self.content, offset)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        next_grapheme(&self.content, offset)
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        from_u16(&self.content, offset)
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        to_u16(&self.content, offset)
    }

    fn range_from_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(r.start)..self.offset_from_utf16(r.end)
    }

    fn range_to_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(r.start)..self.offset_to_utf16(r.end)
    }

    fn active_cursor(&self) -> usize {
        if self.selected_range.start == self.selection_anchor {
            self.selected_range.end
        } else {
            self.selected_range.start
        }
    }

    fn set_cursor_or_extend(&mut self, pos: usize, extend: bool) {
        let p = self.clamp_boundary(pos);
        if extend {
            let a = self.clamp_boundary(self.selection_anchor);
            self.selected_range = if p >= a { a..p } else { p..a };
        } else {
            self.selection_anchor = p;
            self.selected_range = p..p;
        }
    }

    fn prev_word_boundary(&self, offset: usize) -> usize {
        prev_word_boundary(&self.content, offset)
    }

    fn next_word_boundary(&self, offset: usize) -> usize {
        next_word_boundary(&self.content, offset)
    }

    fn index_for_mouse_x(&self, x: Pixels) -> usize {
        let (Some(bounds), Some(layout)) = (self.last_bounds, self.last_layout.as_ref()) else {
            return self.content.len();
        };
        if x <= bounds.left() {
            return 0;
        }
        self.clamp_boundary(layout.closest_index_for_x(x - bounds.left()))
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        if self.content.is_empty() {
            self.selected_range = 0..0;
            self.selection_anchor = 0;
            self.is_selecting = false;
        } else if event.click_count >= 3 {
            self.selection_anchor = 0;
            self.selected_range = 0..self.content.len();
            self.is_selecting = false;
        } else if event.click_count == 2 {
            let idx = self.index_for_mouse_x(event.position.x);
            let start = self.prev_word_boundary(idx);
            let end = self.next_word_boundary(idx);
            self.selection_anchor = start;
            self.selected_range = start..end;
            self.is_selecting = false;
        } else {
            let idx = self.index_for_mouse_x(event.position.x);
            if event.modifiers.shift {
                self.set_cursor_or_extend(idx, true);
            } else {
                self.selection_anchor = idx;
                self.selected_range = idx..idx;
            }
            self.is_selecting = true;
        }
        cx.notify();
        cx.stop_propagation();
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_selecting {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.is_selecting = false;
            return;
        }
        if !self.content.is_empty() {
            let idx = self.index_for_mouse_x(event.position.x);
            self.set_cursor_or_extend(idx, true);
            cx.notify();
        }
    }

    fn on_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.is_selecting = false;
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.clamp_range(self.range_from_utf16(&range_utf16));
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let safe = self.clamp_range(self.selected_range.clone());
        self.selected_range = safe.clone();
        Some(UTF16Selection {
            range: self.range_to_utf16(&safe),
            reversed: false,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.clamp_range(self.range_from_utf16(&range_utf16));
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw_range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let range = self.clamp_range(raw_range);
        let updated = format!(
            "{}{}{}",
            &self.content[..range.start],
            new_text,
            &self.content[range.end..]
        );
        let cursor = range.start + new_text.len();
        self.content = updated.clone().into();
        self.selected_range = cursor..cursor;
        self.selection_anchor = cursor;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextFieldEvent::Changed(updated));
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw_range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let range = self.clamp_range(raw_range);
        let updated = format!(
            "{}{}{}",
            &self.content[..range.start],
            new_text,
            &self.content[range.end..]
        );
        self.content = updated.clone().into();
        self.marked_range =
            (!new_text.is_empty()).then_some(range.start..range.start + new_text.len());
        let base = self.offset_to_utf16(range.start);
        let added = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16.map_or_else(
            || (range.start + new_text.len())..(range.start + new_text.len()),
            |sel| {
                let mapped = self
                    .range_from_utf16(&(base + sel.start.min(added)..base + sel.end.min(added)));
                self.clamp_range(mapped)
            },
        );
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextFieldEvent::Changed(updated));
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if self.content.is_empty() {
            return Some(Bounds::from_corners(
                point(bounds.left(), bounds.top()),
                point(bounds.left(), bounds.bottom()),
            ));
        }
        let layout = self.last_layout.as_ref()?;
        let range = self.clamp_range(self.range_from_utf16(&range_utf16));
        Some(Bounds::from_corners(
            point(
                bounds.left() + layout.x_for_index(range.start),
                bounds.top(),
            ),
            point(
                bounds.left() + layout.x_for_index(range.end),
                bounds.bottom(),
            ),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        pt: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        if self.content.is_empty() {
            return Some(0);
        }
        let local = self.last_bounds?.localize(&pt)?;
        let layout = self.last_layout.as_ref()?;
        let idx = self.clamp_boundary(layout.closest_index_for_x(local.x));
        Some(self.offset_to_utf16(idx))
    }
}

impl Render for TextField {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("TextField")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .text_size(px(12.0))
            .overflow_hidden()
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .child(TextFieldElement { input: cx.entity() })
    }
}
