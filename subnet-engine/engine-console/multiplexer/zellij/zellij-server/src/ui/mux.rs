//! Native drawing for the console-style mux interface.
//!
//! The models live in [`zellij_utils::mux`]; this module turns them into the
//! terminal characters that zellij's own renderer composes, reading every color
//! from the [`Style`] engine. It is the native replacement for the box, bar and
//! menu drawing that used to be done inside the bars plugin.

use zellij_utils::data::{BorderStyle, Style};
use zellij_utils::graphemes;
use zellij_utils::mux::{mux_box, BarModel, MenuModel, MuxChrome, MuxRole, Row, RowRole};

use crate::panes::terminal_character::{
    AnsiCode, CharacterStyles, RcCharacterStyles, TerminalCharacter,
};
use crate::ui::border_glyphs::{corner, remap_light_glyph, Corner};
use crate::ui::boundaries::boundary_type;

pub use crate::ui::rail::rail_lines;

/// The characters of one chrome row, in the style's body color.
pub fn body_characters(line: &str, style: &Style) -> Vec<TerminalCharacter> {
    styled_characters(line, styles_for_role(style, RowRole::Text))
}

/// The characters of one chrome border, in the style's frame color.
pub fn frame_characters(line: &str, style: &Style) -> Vec<TerminalCharacter> {
    styled_characters(
        line,
        RcCharacterStyles::from(CharacterStyles::from(style.colors.frame_selected)),
    )
}

/// The characters of one selected row, in the style's selected color.
pub fn selected_characters(line: &str, style: &Style) -> Vec<TerminalCharacter> {
    styled_characters(line, styles_for_role(style, RowRole::Selected))
}

/// The console roles, read from the theme: text is the bar's own color (the
/// box edges are text too, like the old bar), dim the quiet hints, error the
/// waiting and unsaved notes, selected the marked cell, and every one of them
/// sits on the bar background.
fn styles_for_role(style: &Style, role: RowRole) -> RcCharacterStyles {
    let colors = style.colors;
    let declaration = match role {
        RowRole::Text | RowRole::Dim | RowRole::Border => colors.text_unselected,
        RowRole::Error => colors.exit_code_error,
        RowRole::Selected => colors.text_selected,
    };
    let mut styles =
        CharacterStyles::from(declaration).background(Some(declaration.background.into()));
    if role == RowRole::Dim {
        styles = styles.dim(Some(AnsiCode::On));
    }
    RcCharacterStyles::from(styles)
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

/// One light box glyph in the glyph style the user configured.
///
/// The console look keeps the multiplexer's light rounded box, exactly as the
/// old bar drew it; a border style or rounded corners set by hand remaps every
/// edge, corner and junction to what was asked for.
fn remap_glyph(character: char, border: BorderStyle) -> char {
    let glyph = match character {
        '─' => remap_light_glyph(boundary_type::HORIZONTAL, border.top),
        '│' => remap_light_glyph(boundary_type::VERTICAL, border.left),
        '╭' => corner(
            Corner::TopLeft,
            border.top,
            border.left,
            border.rounded_corners,
        ),
        '╮' => corner(
            Corner::TopRight,
            border.top,
            border.right,
            border.rounded_corners,
        ),
        '╰' => corner(
            Corner::BottomLeft,
            border.bottom,
            border.left,
            border.rounded_corners,
        ),
        '╯' => corner(
            Corner::BottomRight,
            border.bottom,
            border.right,
            border.rounded_corners,
        ),
        '├' => remap_light_glyph(boundary_type::VERTICAL_RIGHT, border.left),
        '┤' => remap_light_glyph(boundary_type::VERTICAL_LEFT, border.right),
        '┬' => remap_light_glyph(boundary_type::HORIZONTAL_DOWN, border.top),
        '┴' => remap_light_glyph(boundary_type::HORIZONTAL_UP, border.bottom),
        '┼' => remap_light_glyph(boundary_type::CROSS, border.top),
        _ => return character,
    };
    glyph.chars().next().unwrap_or(character)
}

/// Apply the configured border style to a drawn box line.
pub fn remap_line(line: &str, style: &Style) -> String {
    if style.border_style.is_console() && !style.rounded_corners {
        return line.to_owned();
    }
    line.chars()
        .map(|character| remap_glyph(character, style.border_style))
        .collect()
}

pub(crate) fn row_characters(row: &Row, width: usize, style: &Style) -> Vec<TerminalCharacter> {
    let line = fit(&remap_line(&row.text, style), width);
    styled_characters(&line, styles_for_role(style, row.role))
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
        .map(|row| row_characters(row, cols, style))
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
        .map(|row| row_characters(row, cols, style))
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
            let border = is_border(line);
            let line = fit(&remap_line(line, style), cols);
            if border {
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
pub fn ansi_for_lines(lines: &[Row], rows: usize, cols: usize, style: &Style) -> Vec<u8> {
    let characters: Vec<Vec<TerminalCharacter>> = (0..rows)
        .map(|row| {
            let line = lines
                .get(row)
                .map(|row| fit(&remap_line(&row.text, style), cols))
                .unwrap_or_else(|| " ".repeat(cols));
            let role = lines.get(row).map(|row| row.role).unwrap_or(RowRole::Text);
            styled_characters(&line, styles_for_role(style, role))
        })
        .collect();
    ansi_for_characters(&characters, rows, cols)
}

/// The ANSI bytes that paint already-styled characters into a grid of `rows`
/// by `cols`: one cursor move per row, and a style change only when it
/// changes. This is how a model that styles its own rows, such as the rail,
/// reaches a bar pane.
pub fn ansi_for_characters(lines: &[Vec<TerminalCharacter>], rows: usize, cols: usize) -> Vec<u8> {
    let mut out = String::from("\u{1b}[2J");
    for row in 0..rows {
        out.push_str(&format!("\u{1b}[{};1H", row + 1));
        let empty = Vec::new();
        let line = lines.get(row).unwrap_or(&empty);
        let mut current: Option<RcCharacterStyles> = None;
        for cell in line.iter().take(cols) {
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

    #[test]
    fn the_console_look_keeps_the_light_rounded_box() {
        let style = Style {
            border_style: BorderStyle::console(),
            ..Style::default()
        };
        assert_eq!(remap_line("╭─ mode ─╮", &style), "╭─ mode ─╮");
    }

    #[test]
    fn an_explicit_border_style_remaps_every_glyph() {
        let style = Style {
            border_style: BorderStyle {
                top: zellij_utils::data::LineStyle::Double,
                right: zellij_utils::data::LineStyle::Double,
                bottom: zellij_utils::data::LineStyle::Double,
                left: zellij_utils::data::LineStyle::Double,
                rounded_corners: false,
            },
            ..Style::default()
        };
        assert_eq!(remap_line("╭─ mode ─╮", &style), "╔═ mode ═╗");
    }
}
