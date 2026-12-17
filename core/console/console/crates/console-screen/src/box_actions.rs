//! The buttons on a box's bottom edge and the hit test for a click.
//!
//! A box shows `[x]` close, `[⛶]` expand, `[✎]` edit and `[i]` info. The
//! drawing code records where each box and button landed ([`BoxHit`]); the
//! mouse code asks [`hit`] what a click at a cell means.

use ratatui::layout::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxAction {
    Close,
    Expand,
    Edit,
    Info,
}

impl BoxAction {
    pub const ALL: [BoxAction; 4] = [
        BoxAction::Close,
        BoxAction::Expand,
        BoxAction::Edit,
        BoxAction::Info,
    ];

    /// The button text on the edge.
    pub fn label(self) -> &'static str {
        match self {
            BoxAction::Close => "[x]",
            BoxAction::Expand => "[⛶]",
            BoxAction::Edit => "[✎]",
            BoxAction::Info => "[i]",
        }
    }

    /// The action as a key name, for the menu and notices.
    pub fn name(self) -> &'static str {
        match self {
            BoxAction::Close => "close",
            BoxAction::Expand => "expand",
            BoxAction::Edit => "edit",
            BoxAction::Info => "info",
        }
    }
}

/// One button placed on the bottom edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonHit {
    pub action: BoxAction,
    pub start: u16,
    pub width: u16,
}

impl ButtonHit {
    pub fn contains(&self, column: u16) -> bool {
        column >= self.start && column < self.start.saturating_add(self.width)
    }
}

/// One drawn box: where it is and which buttons its bottom edge carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoxHit {
    pub flat: usize,
    pub rect: Rect,
    pub buttons: Vec<ButtonHit>,
}

impl BoxHit {
    /// The bottom edge row of the box.
    pub fn edge(&self) -> u16 {
        self.rect.y + self.rect.height.saturating_sub(1)
    }

    pub fn holds(&self, column: u16, row: u16) -> bool {
        row >= self.rect.y
            && row < self.rect.y.saturating_add(self.rect.height)
            && column >= self.rect.x
            && column < self.rect.x.saturating_add(self.rect.width)
    }
}

/// The button row as text, e.g. `[x] [⛶] [✎] [i]`.
pub fn label() -> String {
    BoxAction::ALL
        .iter()
        .map(|action| action.label())
        .collect::<Vec<&str>>()
        .join(" ")
}

/// Place the buttons for a box whose bottom edge starts at `rect.x`.
pub fn buttons(rect: Rect) -> Vec<ButtonHit> {
    let mut out = Vec::new();
    let mut column = rect.x.saturating_add(1);
    for (index, action) in BoxAction::ALL.iter().enumerate() {
        if index > 0 {
            column = column.saturating_add(1);
        }
        let width = action.label().chars().count() as u16;
        out.push(ButtonHit {
            action: *action,
            start: column,
            width,
        });
        column = column.saturating_add(width);
    }
    out
}

/// Record a drawn box and its buttons.
pub fn record(flat: usize, rect: Rect, with_buttons: bool) -> BoxHit {
    BoxHit {
        flat,
        rect,
        buttons: if with_buttons { buttons(rect) } else { Vec::new() },
    }
}

/// The box under a cell, if any.
pub fn box_at(boxes: &[BoxHit], column: u16, row: u16) -> Option<usize> {
    boxes
        .iter()
        .find(|entry| entry.holds(column, row))
        .map(|entry| entry.flat)
}

/// What a click at a cell does: a button on a bottom edge, else the box.
pub fn hit(boxes: &[BoxHit], column: u16, row: u16) -> Option<(usize, Option<BoxAction>)> {
    for entry in boxes {
        if !entry.holds(column, row) {
            continue;
        }
        if row == entry.edge() {
            if let Some(button) = entry
                .buttons
                .iter()
                .find(|button| button.contains(column))
            {
                return Some((entry.flat, Some(button.action)));
            }
        }
        return Some((entry.flat, None));
    }
    None
}

/// Where a drag from one box to another starts and ends, in order.
pub fn drag_range(from: usize, to: usize) -> (usize, usize) {
    if from <= to { (from, to) } else { (to, from) }
}

/// Write a box's rows to a scratch file `runtd` can open.
pub fn edit_file(flat: usize, title: &str, rows: &[String]) -> std::io::Result<std::path::PathBuf> {
    let dir = std::env::temp_dir().join("console-screen");
    std::fs::create_dir_all(&dir)?;
    let name: String = title
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let path = dir.join(format!("box-{}-{}.txt", flat, name.trim_matches('-')));
    let mut text = rows.join("\n");
    text.push('\n');
    std::fs::write(&path, text)?;
    Ok(path)
}
