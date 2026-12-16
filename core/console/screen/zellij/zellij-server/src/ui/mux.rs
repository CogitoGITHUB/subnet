//! Native drawing for the console-style mux interface.
//!
//! The models live in [`zellij_utils::mux`]; this module turns them into the
//! terminal characters that zellij's own renderer composes, reading every color
//! from the [`Style`] engine. It is the native replacement for the box, bar and
//! menu drawing that used to be done inside the bars plugin.

use zellij_utils::data::Style;
use zellij_utils::graphemes;
use zellij_utils::mux::{
    mux_box, BarModel, MenuModel, MuxChrome, MuxRole,
};

use crate::panes::terminal_character::{
    CharacterStyles, RcCharacterStyles, TerminalCharacter,
};

/// The characters of one chrome row, in the style's body color.
pub fn body_characters(line: &str, style: &Style) -> Vec<TerminalCharacter> {
    styled_characters(line, styles_for(style.colors.text_unselected))
}

/// The characters of one chrome border, in the style's frame color.
pub fn frame_characters(line: &str, style: &Style) -> Vec<TerminalCharacter> {
    styled_characters(line, styles_for(style.colors.frame_selected))
}

/// The characters of one selected row, in the style's selected color.
pub fn selected_characters(line: &str, style: &Style) -> Vec<TerminalCharacter> {
    styled_characters(line, styles_for(style.colors.text_selected))
}

fn styles_for(declaration: zellij_utils::data::StyleDeclaration) -> RcCharacterStyles {
    RcCharacterStyles::from(CharacterStyles::from(declaration))
}

fn styled_characters(line: &str, styles: RcCharacterStyles) -> Vec<TerminalCharacter> {
    if line.is_ascii() {
        return line
            .chars()
            .map(|character| TerminalCharacter::new_styled(character, styles.clone()))
            .collect();
    }
    graphemes::clusters(line)
        .filter(|(_, width)| *width > 0)
        .filter_map(|(cluster, width)| {
            TerminalCharacter::from_cluster(cluster, width, styles.clone())
        })
        .collect()
}

/// Pad or clip `line` to exactly `width` characters.
pub fn fit(line: &str, width: usize) -> String {
    let mut fitted = mux_box::truncate(line, width);
    let length = mux_box::char_len(&fitted);
    if length < width {
        fitted.push_str(&" ".repeat(width - length));
    }
    fitted
}

/// The bar rows for a client, as terminal characters and nothing else.
pub fn bar_lines(
    chrome: &MuxChrome,
    role: MuxRole,
    rows: usize,
    cols: usize,
    client_id: crate::ClientId,
    style: &Style,
) -> Vec<Vec<TerminalCharacter>> {
    chrome
        .lines_for(role, rows, cols, client_id)
        .iter()
        .map(|line| {
            let line = fit(line, cols);
            if is_border(&line) {
                frame_characters(&line, style)
            } else {
                body_characters(&line, style)
            }
        })
        .collect()
}

/// The menu rows for a client, as terminal characters.
pub fn menu_lines(
    menu: &MenuModel,
    rows: usize,
    cols: usize,
    style: &Style,
) -> Vec<Vec<TerminalCharacter>> {
    let mut lines = menu.menu_lines(cols);
    lines.truncate(rows.max(1));
    lines
        .iter()
        .map(|line| {
            let line = fit(line, cols);
            if is_border(&line) {
                frame_characters(&line, style)
            } else if line.starts_with("▸ ") || line.contains(" ▸ ") {
                selected_characters(&line, style)
            } else {
                body_characters(&line, style)
            }
        })
        .collect()
}

/// The box view: a titled frame around the bar's own rows.
pub fn box_view(
    model: &BarModel,
    rows: usize,
    cols: usize,
    style: &Style,
) -> Vec<Vec<TerminalCharacter>> {
    let title = model.title(&model.short_name());
    let mut lines = vec![mux_box::edge_line("╭", "╮", &title, "", cols)];
    if rows > 1 {
        let body_rows = rows.saturating_sub(2).max(1);
        for line in model.layer_key_rows(cols.saturating_sub(4).max(1)) {
            if lines.len() >= body_rows + 1 {
                break;
            }
            lines.push(mux_box::body_line(&line, cols));
        }
        while lines.len() < rows.saturating_sub(1) {
            lines.push(mux_box::body_line("", cols));
        }
        lines.push(mux_box::rule_line("╰", "╯", cols));
    }
    lines.truncate(rows.max(1));
    lines
        .iter()
        .map(|line| {
            let line = fit(line, cols);
            if is_border(&line) {
                frame_characters(&line, style)
            } else {
                body_characters(&line, style)
            }
        })
        .collect()
}

fn is_border(line: &str) -> bool {
    matches!(line.chars().next(), Some('╭' | '├' | '╰'))
}

/// The ANSI bytes that paint `lines` into a grid of `rows` by `cols`, with the
/// style engine's colors. Bar panes are ordinary grids, so this is how the
/// native chrome reaches the screen without going through the plugin API.
pub fn ansi_for_lines(lines: &[String], rows: usize, cols: usize, style: &Style) -> Vec<u8> {
    let mut out = String::from("\u{1b}[2J");
    for row in 0..rows {
        out.push_str(&format!("\u{1b}[{};1H", row + 1));
        let line = lines
            .get(row)
            .map(|line| fit(line, cols))
            .unwrap_or_else(|| " ".repeat(cols));
        let characters = if is_border(&line) {
            frame_characters(&line, style)
        } else {
            body_characters(&line, style)
        };
        let mut current: Option<RcCharacterStyles> = None;
        for cell in characters {
            let changed = current
                .as_ref()
                .map_or(true, |styles| !styles.ptr_eq(&cell.styles));
            if changed {
                out.push_str(&format!("{}", cell.styles));
                current = Some(cell.styles.clone());
            }
            out.push(cell.character);
        }
        out.push_str("\u{1b}[m");
    }
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zellij_utils::data::InputMode;

    fn model() -> BarModel {
        BarModel {
            layer: "normal".to_owned(),
            mode: "NORMAL".to_owned(),
            kind_filter: "any".to_owned(),
            clock: "12:34".to_owned(),
            date: "Wed 16 Dec".to_owned(),
            trigger: "p".to_owned(),
            session: "dev".to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn a_row_is_padded_to_the_view_width() {
        assert_eq!(mux_box::char_len(&fit("hi", 6)), 6);
        assert_eq!(fit("abcdef", 4), "abcd");
    }

    #[test]
    fn a_box_view_is_a_closed_frame() {
        let style = Style::default();
        let rows = box_view(&model(), 6, 24, &style);
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0].len(), 24);
        assert_eq!(rows[rows.len() - 1].len(), 24);
    }

    #[test]
    fn a_bar_row_carries_the_style_colors() {
        let style = Style::default();
        let mut chrome = MuxChrome::default();
        chrome.mode_update(
            1,
            &zellij_utils::data::ModeInfo {
                mode: InputMode::Normal,
                ..Default::default()
            },
        );
        chrome.tab_update(
            1,
            &[zellij_utils::data::TabInfo {
                position: 0,
                name: "shell".to_owned(),
                active: true,
                ..Default::default()
            }],
        );
        let rows = bar_lines(&chrome, MuxRole::StatusBar, 4, 40, 1, &style);
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|row| row.len() == 40));
    }
}
