//! The boxed chrome shared with the console shell.
//!
//! Every panel is drawn inside a frame: a rounded box when it's not
//! focused, a thick one when it is, with a title on the top edge and a
//! short label on the bottom edge. The shell's `console-screen` boxes
//! (`box_frame.rs`) use the same vocabulary, so a reader moves between
//! the shell, the editor and this file manager without relearning it.

use {
    super::{
        Screen,
        W,
    },
    crate::errors::ProgramError,
    termimad::{
        Area,
        CompoundStyle,
    },
};

/// The eight glyphs of a box.
#[derive(Debug, Clone, Copy)]
pub struct BoxChars {
    pub top_left: &'static str,
    pub top_right: &'static str,
    pub bottom_left: &'static str,
    pub bottom_right: &'static str,
    pub horizontal: &'static str,
    pub vertical: &'static str,
}

/// The shell's unfocused box.
pub const ROUNDED: BoxChars = BoxChars {
    top_left: "╭",
    top_right: "╮",
    bottom_left: "╰",
    bottom_right: "╯",
    horizontal: "─",
    vertical: "│",
};

/// The shell's focused box.
pub const THICK: BoxChars = BoxChars {
    top_left: "┏",
    top_right: "┓",
    bottom_left: "┗",
    bottom_right: "┛",
    horizontal: "━",
    vertical: "┃",
};

/// Draw a box around `area`, with `title` on the top edge and `label`
/// on the bottom edge. The content is drawn by the caller inside the
/// area the box leaves free.
pub fn draw(
    w: &mut W,
    screen: Screen,
    area: &Area,
    title: &str,
    label: &str,
    focused: bool,
    style: &CompoundStyle,
) -> Result<(), ProgramError> {
    if area.width < 4 || area.height < 2 {
        return Ok(());
    }
    let chars = if focused { THICK } else { ROUNDED };
    let right = area.left + area.width - 1;
    let bottom = area.top + area.height - 1;
    let horizontal = chars.horizontal.repeat((area.width - 2) as usize);

    // top edge
    screen.goto(w, area.left, area.top)?;
    style.queue_str(w, chars.top_left)?;
    style.queue_str(w, &horizontal)?;
    style.queue_str(w, chars.top_right)?;

    // bottom edge
    screen.goto(w, area.left, bottom)?;
    style.queue_str(w, chars.bottom_left)?;
    style.queue_str(w, &horizontal)?;
    style.queue_str(w, chars.bottom_right)?;

    // vertical edges
    for y in area.top + 1..bottom {
        screen.goto(w, area.left, y)?;
        style.queue_str(w, chars.vertical)?;
        screen.goto(w, right, y)?;
        style.queue_str(w, chars.vertical)?;
    }

    // labels, clipped to what the edges can hold
    let room = (area.width as usize).saturating_sub(3);
    if !title.is_empty() && room > 0 {
        let title: String = format!(" {title} ").chars().take(room).collect();
        screen.goto(w, area.left + 1, area.top)?;
        style.queue_str(w, &title)?;
    }
    if !label.is_empty() && room > 0 {
        let label: String = format!(" {label} ").chars().take(room).collect();
        screen.goto(w, area.left + 1, bottom)?;
        style.queue_str(w, &label)?;
    }
    Ok(())
}
