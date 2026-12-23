//! Touch and mouse handling for the box view.
//!
//! A click focuses a box, a click on a bottom-edge button runs it, a drag
//! across boxes marks the range and copies it, the wheel scrolls, and a
//! second tap on the same box expands it. The router keeps only the press and
//! the last tap; the app applies the [`MouseAction`] it returns.

use crate::box_actions::{self, BoxAction, BoxHit};
use crate::input_state::InputState;
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use std::time::{Duration, Instant};

/// How close two taps must be to count as a double tap.
pub const DOUBLE_TAP: Duration = Duration::from_millis(400);

/// What a mouse event means for the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MouseAction {
    Focus(usize),
    Box(usize, BoxAction),
    Mark(usize, usize),
    Copy(String),
    Wheel(isize),
    Ignored,
}

#[derive(Clone, Debug, Default)]
pub struct MouseState {
    press: Option<usize>,
    extent: Option<usize>,
    last_down: Option<(Instant, u16, u16, usize)>,
}

impl MouseState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forget a half-finished drag.
    pub fn release(&mut self) {
        self.press = None;
        self.extent = None;
    }

    /// Route one mouse event over the boxes drawn last frame.
    pub fn handle(
        &mut self,
        mouse: MouseEvent,
        hits: &[BoxHit],
        state: &InputState,
    ) -> MouseAction {
        match mouse.kind {
            MouseEventKind::ScrollUp => MouseAction::Wheel(-3),
            MouseEventKind::ScrollDown => MouseAction::Wheel(3),
            MouseEventKind::Down(MouseButton::Left) => self.press(mouse, hits, state),
            MouseEventKind::Drag(MouseButton::Left) => self.drag(mouse, hits),
            MouseEventKind::Up(MouseButton::Left) => self.lift(state),
            _ => MouseAction::Ignored,
        }
    }

    fn press(&mut self, mouse: MouseEvent, hits: &[BoxHit], _state: &InputState) -> MouseAction {
        let Some((flat, button)) = box_actions::hit(hits, mouse.column, mouse.row) else {
            self.release();
            return MouseAction::Ignored;
        };
        if let Some(action) = button {
            self.release();
            return MouseAction::Box(flat, action);
        }
        let now = Instant::now();
        let double = self
            .last_down
            .as_ref()
            .map(|(then, column, row, last)| {
                now.duration_since(*then) <= DOUBLE_TAP
                    && *column == mouse.column
                    && *row == mouse.row
                    && *last == flat
            })
            .unwrap_or(false);
        self.last_down = Some((now, mouse.column, mouse.row, flat));
        if double {
            self.release();
            return MouseAction::Box(flat, BoxAction::Expand);
        }
        self.press = Some(flat);
        self.extent = Some(flat);
        MouseAction::Focus(flat)
    }

    fn drag(&mut self, mouse: MouseEvent, hits: &[BoxHit]) -> MouseAction {
        let Some(from) = self.press else {
            return MouseAction::Ignored;
        };
        let to = box_actions::box_at(hits, mouse.column, mouse.row).unwrap_or(from);
        if self.extent == Some(to) {
            return MouseAction::Ignored;
        }
        self.extent = Some(to);
        let (first, last) = box_actions::drag_range(from, to);
        MouseAction::Mark(first, last)
    }

    fn lift(&mut self, state: &InputState) -> MouseAction {
        let pair = self.press.zip(self.extent);
        self.release();
        let Some((from, to)) = pair else {
            return MouseAction::Ignored;
        };
        let (first, last) = box_actions::drag_range(from, to);
        if first == last {
            return MouseAction::Ignored;
        }
        MouseAction::Copy(selection_text(state, first, last))
    }
}

/// The rows of every box from `first` to `last`, joined by newlines.
pub fn selection_text(state: &InputState, first: usize, last: usize) -> String {
    let mut rows: Vec<String> = Vec::new();
    for flat in first..=last {
        let Some(pair) = state.pairs.get(flat / 2) else {
            continue;
        };
        let box_rows = if flat % 2 == 0 {
            &pair.command.rows
        } else {
            &pair.output.rows
        };
        rows.extend(box_rows.iter().cloned());
    }
    rows.join("\n")
}
