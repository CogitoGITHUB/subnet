//! The multiplexer's bar model: mode, keys, clock, save, date, tab strip and
//! prompt.
//!
//! The model is filled from zellij's `ModeInfo` and `TabInfo`, then drawn as
//! the multiplexer's boxed rows. Keeping the model separate from the drawing
//! lets every bar role share one description of what the chrome shows.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::data::*;

use crate::mux::mux_box::{self, Row};
use crate::mux::mux_menu::{self, MenuModel};

pub const BAR_ORDER: [&str; 5] = ["mode", "keys", "time", "save", "date"];
pub const BAR_PLACES: [&str; 5] = ["bottom", "top", "left", "right", "sides"];

pub const DAY_NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
pub const MONTH_NAMES: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clock {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    /// 0 is Sunday.
    pub weekday: usize,
}

impl Clock {
    pub fn now() -> Clock {
        Clock::from_unix(now_seconds())
    }

    /// A UTC civil date from a unix timestamp (Howard Hinnant's algorithm).
    pub fn from_unix(secs: i64) -> Clock {
        let days = secs.div_euclid(86_400);
        let in_day = secs.rem_euclid(86_400);
        let hour = (in_day / 3600) as u32;
        let minute = ((in_day % 3600) / 60) as u32;
        let second = (in_day % 60) as u32;
        let z = days + 719_468;
        let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
        let year = y + (if month <= 2 { 1 } else { 0 });
        let weekday = ((days % 7 + 4).rem_euclid(7)) as usize;
        Clock {
            year,
            month,
            day,
            hour,
            minute,
            second,
            weekday,
        }
    }

    pub fn time(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    pub fn date(&self) -> String {
        format!(
            "{} {} {}",
            DAY_NAMES[self.weekday % 7],
            self.day,
            MONTH_NAMES[(self.month.saturating_sub(1) as usize) % 12]
        )
    }

    pub fn day_part(&self) -> &'static str {
        match self.hour {
            0..=5 => "Night",
            6..=11 => "Morning",
            12..=13 => "Midday",
            14..=17 => "Afternoon",
            _ => "Evening",
        }
    }

    fn ymd(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// The longest clock stamp that fits `room`, like the multiplexer's.
    pub fn stamp(&self, room: usize, time: bool, date: bool) -> String {
        let hm = self.time();
        let hms = format!("{}:{:02}", hm, self.second);
        let part = self.day_part();
        let weekday = DAY_NAMES[self.weekday % 7];
        let ymd = self.ymd();
        let full_date = format!("{} {}", ymd, weekday);
        let variants = [
            join_parts(&[
                if time { Some(part) } else { None },
                if time { Some(hms.as_str()) } else { None },
                if date { Some(full_date.as_str()) } else { None },
            ]),
            join_parts(&[
                if time { Some(part) } else { None },
                if time { Some(hms.as_str()) } else { None },
                if date { Some(ymd.as_str()) } else { None },
            ]),
            join_parts(&[
                if time { Some(hms.as_str()) } else { None },
                if date { Some(ymd.as_str()) } else { None },
            ]),
            join_parts(&[
                if time { Some(hm.as_str()) } else { None },
                if date { Some(ymd.as_str()) } else { None },
            ]),
            join_parts(&[if time { Some(hm.as_str()) } else { None }]),
            String::new(),
        ];
        variants
            .into_iter()
            .find(|variant| mux_box::char_len(variant) <= room)
            .unwrap_or_default()
    }
}

fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

fn join_parts(parts: &[Option<&str>]) -> String {
    let mut out = String::new();
    for part in parts.iter().flatten() {
        if !out.is_empty() {
            out.push_str("  ");
        }
        out.push_str(part);
    }
    out
}

/// A stack of titled sections as one box of exactly `rows` rows: the first
/// section opens with `╭`, the others branch with `├`, and the last row is
/// the closing rule. A one-row box is one closed content row.
fn sections_box(sections: &[(String, String)], width: usize, rows: usize) -> Vec<Row> {
    let rows = rows.max(1);
    if rows == 1 {
        let text = sections
            .first()
            .map(|(title, body)| format!("{}  {}", title, body))
            .unwrap_or_default();
        return vec![Row::text(mux_box::body_line(&text, width))];
    }
    if rows == 2 {
        let title = sections
            .first()
            .map(|(title, _)| title.as_str())
            .unwrap_or("");
        return vec![
            Row::border(mux_box::edge_line("╭", "╮", title, "", width)),
            Row::border(mux_box::rule_line("╰", "╯", width)),
        ];
    }
    let mut out: Vec<Row> = Vec::new();
    for (index, (title, body)) in sections.iter().enumerate() {
        if !out.is_empty() && out.len() + 3 > rows {
            break;
        }
        let (l, r) = if index == 0 {
            ("╭", "╮")
        } else {
            ("├", "┤")
        };
        out.push(Row::border(mux_box::edge_line(l, r, title, "", width)));
        out.push(Row::text(mux_box::body_line(body, width)));
    }
    while out.len() + 1 < rows {
        out.push(Row::text(mux_box::body_line("", width)));
    }
    out.push(Row::border(mux_box::rule_line("╰", "╯", width)));
    out.truncate(rows);
    out
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyHint {
    pub keys: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabEntry {
    pub position: usize,
    pub name: String,
    pub active: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prompt {
    pub title: String,
    /// What is being named: tab, session or pane.
    pub kind: String,
    /// The current draft.
    pub value: String,
    pub hint: String,
}

impl Prompt {
    pub fn text(&self) -> String {
        format!("name for the new {}: {}▏", self.kind, self.value)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BarModel {
    pub layer: String,
    pub mode: String,
    pub kind_filter: String,
    pub keys: Vec<KeyHint>,
    pub clock: String,
    pub date: String,
    pub save: bool,
    pub tabs: Vec<TabEntry>,
    pub active_tab: Option<usize>,
    pub prompt: Option<Prompt>,
    pub pending: Vec<String>,
    pub trigger: String,
    pub session: String,
}

impl BarModel {
    pub fn from_mode_info(mode_info: &ModeInfo, tabs: &[TabInfo], pending: &[String]) -> BarModel {
        let clock = Clock::now();
        let mut keys: Vec<KeyHint> = Vec::new();
        for (key, actions) in mode_info.get_keybinds_for_mode(mode_info.mode) {
            let hint = KeyHint {
                keys: mux_menu::key_name(&key),
                label: actions
                    .first()
                    .map(mux_menu::action_label)
                    .unwrap_or_else(|| "no op".to_owned()),
            };
            if !keys.contains(&hint) {
                keys.push(hint);
            }
        }
        let tab_entries: Vec<TabEntry> = tabs
            .iter()
            .map(|tab| TabEntry {
                position: tab.position,
                name: tab.name.clone(),
                active: tab.active,
            })
            .collect();
        let active_tab = tab_entries
            .iter()
            .find(|tab| tab.active)
            .map(|tab| tab.position);
        let trigger = mux_menu::enter_key(mode_info, mode_info.mode).unwrap_or_else(|| {
            if mode_info.mode == InputMode::Normal {
                String::new()
            } else {
                "-".to_owned()
            }
        });
        BarModel {
            layer: mux_menu::mode_name(mode_info.mode).to_owned(),
            mode: mux_menu::mode_label(mode_info.mode),
            kind_filter: "any".to_owned(),
            keys,
            clock: clock.time(),
            date: clock.date(),
            save: false,
            tabs: tab_entries,
            active_tab,
            prompt: prompt_for(mode_info, tabs),
            pending: pending.to_vec(),
            trigger,
            session: mode_info.session_name.clone().unwrap_or_default(),
        }
    }

    pub fn has(&self, name: &str) -> bool {
        BAR_ORDER.contains(&name)
    }

    pub fn cell_chars(&self, name: &str) -> String {
        match name {
            "mode" => format!("{} {}", self.mode, self.kind_filter),
            "time" => self.clock.clone(),
            "date" => self.date.clone(),
            "save" => "SAVE".to_owned(),
            _ => {
                if self.trigger.is_empty() {
                    "-".to_owned()
                } else {
                    self.trigger.clone()
                }
            },
        }
    }

    pub fn active_tab_name(&self) -> Option<&str> {
        self.tabs
            .iter()
            .find(|tab| tab.active)
            .map(|tab| tab.name.as_str())
    }

    pub fn short_name(&self) -> String {
        if !self.session.is_empty() {
            self.session.clone()
        } else if let Some(name) = self.active_tab_name() {
            name.to_owned()
        } else {
            "zellij".to_owned()
        }
    }

    pub fn title(&self, short: &str) -> String {
        if self.has("mode") {
            format!("{} [{}] · {}", self.mode, self.kind_filter, short)
        } else {
            "bar".to_owned()
        }
    }

    pub fn should_show_menu(&self) -> bool {
        !self.pending.is_empty() || !matches!(self.layer.as_str(), "normal" | "locked")
    }

    /// The chord the user has typed but not finished, while a binding waits
    /// for the rest of its keys.
    pub fn waiting(&self) -> Option<String> {
        if self.pending.is_empty() {
            None
        } else {
            Some(format!("waiting after {}", self.pending.join(" ")))
        }
    }

    pub fn prompt_rows(&self, width: usize) -> Vec<Row> {
        match &self.prompt {
            Some(prompt) => vec![
                Row::border(mux_box::edge_line("╭", "╮", &prompt.title, "", width)),
                Row::text(mux_box::body_line(&prompt.text(), width)),
                Row::dim(mux_box::body_line(&prompt.hint, width)),
                Row::border(mux_box::rule_line("╰", "╯", width)),
            ],
            None => Vec::new(),
        }
    }

    /// The bar box: a titled edge, the menu or key rows inside it, the save
    /// section while there is unsaved state, and the closing rule.
    pub fn bar_rows(&self, width: usize, names: &[&str], menu: &MenuModel) -> Vec<Row> {
        if self.prompt.is_some() {
            return self.prompt_rows(width);
        }
        if names.is_empty() {
            return Vec::new();
        }
        let title = self.title(&self.short_name());
        let inner = width.saturating_sub(4).max(1);
        let mut middle: Vec<Row> = Vec::new();
        if names.contains(&"keys") {
            if self.pending.is_empty() {
                middle.extend(
                    self.layer_key_rows(inner)
                        .into_iter()
                        .map(|row| Row::text(row)),
                );
            } else {
                middle.extend(menu.menu_lines(inner));
            }
        }
        if names.contains(&"save") && self.save {
            middle.push(Row::border(mux_box::edge_line("├", "┤", "save", "", width)));
            middle.push(Row::error(mux_box::body_line(
                "unsaved  SPC s saves",
                width,
            )));
        }
        let mut out = vec![Row::border(mux_box::edge_line("╭", "╮", &title, "", width))];
        out.extend(middle.into_iter().map(|row| mux_box::body_row(row, width)));
        out.push(Row::border(mux_box::rule_line("╰", "╯", width)));
        out
    }

    pub fn keys_body_rows(&self, width: usize, menu: &MenuModel) -> Vec<Row> {
        let mut rows: Vec<Row> = Vec::new();
        if let Some(waiting) = self.waiting() {
            rows.push(Row::error(waiting));
        }
        if self.should_show_menu() {
            rows.extend(menu.menu_lines(width.saturating_sub(4).max(20)));
        } else {
            rows.push(Row::dim(self.layer_keys_line(width.saturating_sub(4))));
        }
        rows
    }

    pub fn layer_key_rows(&self, width: usize) -> Vec<String> {
        let names: Vec<String> = self
            .keys
            .iter()
            .map(|hint| format!("{} {}", hint.keys, hint.label))
            .collect();
        let mut rows: Vec<String> = Vec::new();
        let mut row = String::new();
        for name in names {
            if row.is_empty() {
                row = name;
            } else if mux_box::char_len(&row) + 2 + mux_box::char_len(&name) > width {
                rows.push(row);
                row = name;
            } else {
                row.push_str("  ");
                row.push_str(&name);
            }
        }
        if !row.is_empty() {
            rows.push(row);
        }
        rows
    }

    pub fn layer_keys_line(&self, width: usize) -> String {
        let all = self
            .keys
            .iter()
            .map(|hint| format!("{} {}", hint.keys, hint.label))
            .collect::<Vec<_>>()
            .join("  ");
        let room = width.max(1);
        if mux_box::char_len(&all) > room {
            format!("{}…", mux_box::truncate(&all, room.saturating_sub(1)))
        } else {
            all
        }
    }

    /// The vertical boxes of the mode, keys, time, save and date cells.
    ///
    /// Each cell gets as many rows as the height allows and is stacked one
    /// character per row, separated by `├───┤`, exactly like the multiplexer's
    /// strip. The box always closes inside `height`: when the cells do not
    /// all fit, the rest is dropped rather than drawn past the pane.
    pub fn strip_lines(&self, names: &[&str], height: usize, docked: bool) -> Vec<String> {
        if names.is_empty() {
            return Vec::new();
        }
        let height = height.max(2);
        let count = names.len();
        let budget = ((height.saturating_sub(2 + count.saturating_sub(1))) / count).max(1);
        let mut out = vec!["╭───╮".to_owned()];
        'cells: for (index, name) in names.iter().enumerate() {
            if index > 0 {
                if out.len() + 3 > height {
                    break;
                }
                out.push("├───┤".to_owned());
            }
            let chars: Vec<char> = self.cell_chars(name).chars().take(budget).collect();
            for character in chars {
                if out.len() + 1 >= height {
                    break 'cells;
                }
                out.push(format!("│ {} │", character));
            }
        }
        if docked {
            while out.len() + 1 < height {
                out.push("│   │".to_owned());
            }
        }
        if out.len() < height {
            out.push("╰───╯".to_owned());
        } else if let Some(last) = out.last_mut() {
            *last = "╰───╯".to_owned();
        }
        out.truncate(height);
        out
    }

    /// The tab strip text: the active tab marked with `●`, tabs joined by
    /// three spaces, scrolled right with a `‹` while the active one does not
    /// fit, exactly like the multiplexer's mark row.
    fn tab_strip_text(&self, inner: usize) -> String {
        let names: Vec<String> = self.tabs.iter().map(|tab| tab.name.clone()).collect();
        let active = self.tabs.iter().position(|tab| tab.active);
        let cells: Vec<String> = names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                if Some(index) == active {
                    format!("● {}", name)
                } else {
                    name.clone()
                }
            })
            .collect();
        let text = |start: usize| -> String {
            let shown = cells.get(start..).unwrap_or(&[]);
            format!("{}{}", if start > 0 { "‹ " } else { "" }, shown.join("   "))
        };
        let mut start = 0;
        while let Some(at) = active {
            if start >= at || mux_box::char_len(&text(start)) <= inner {
                break;
            }
            start += 1;
        }
        if cells.is_empty() {
            return "no tabs".to_owned();
        }
        text(start)
    }

    /// The tab strip box: one section per tab list, the first edge opened with
    /// `╭`, later sections joined with `├`, and the bottom rule last.
    pub fn tab_rows(&self, width: usize, rows: usize) -> Vec<Row> {
        let sections = [(
            "buffer".to_owned(),
            self.tab_strip_text(width.saturating_sub(4).max(1)),
        )];
        sections_box(&sections, width, rows)
    }

    pub fn compact_rows(&self, width: usize, rows: usize) -> Vec<Row> {
        let title = format!("{} [{}]", self.mode, self.kind_filter);
        let mut lines = vec![Row::text(format!(
            "{}{}",
            self.active_tab_name()
                .map(|name| format!("{}  ", name))
                .unwrap_or_default(),
            self.clock
        ))];
        lines.push(Row::dim(self.date.clone()));
        lines.push(Row::dim(format!(
            "{}  {}",
            self.trigger,
            self.layer_keys_line(width.saturating_sub(4))
        )));
        if let Some(waiting) = self.waiting() {
            lines.push(Row::error(waiting));
        }
        mux_box::layout_box(&title, &lines, width, rows)
    }

    fn cell_names(&self) -> Vec<&'static str> {
        BAR_ORDER
            .iter()
            .copied()
            .filter(|name| *name != "save" || self.save)
            .collect()
    }

    /// The rows the mode, keys, clock, save, date and tab strip cells show,
    /// in bar order, each one labelled with its own name.
    pub fn cell_rows(&self) -> Vec<Row> {
        self.cell_names()
            .iter()
            .map(|name| match *name {
                "mode" => Row::text(format!("mode  {}", self.cell_chars(name))),
                "time" => Row::dim(format!("time  {}", self.cell_chars(name))),
                "date" => Row::dim(format!("date  {}", self.cell_chars(name))),
                "save" => Row::error("save  unsaved  SPC s saves".to_owned()),
                _ => Row::dim(format!("keys  {}", self.cell_chars(name))),
            })
            .collect()
    }

    /// The status bar: the bar box on the left and the narrow column of
    /// mode, keys, time, save and date cells on the right, every row exactly
    /// `width` wide.
    pub fn status_rows(&self, width: usize, rows: usize, menu: &MenuModel) -> Vec<Row> {
        let rows = rows.max(1);
        let strip_width = if width >= 12 { 5 } else { 0 };
        let main_width = width.saturating_sub(strip_width);
        let mut left = self.bar_rows(main_width, &BAR_ORDER, menu);
        if left.len() > rows {
            if rows == 1 {
                left.truncate(1);
            } else {
                left.truncate(rows - 1);
                left.push(Row::border(mux_box::rule_line("╰", "╯", main_width)));
            }
        }
        let right = if strip_width > 0 {
            self.strip_lines(&BAR_ORDER, rows, true)
        } else {
            Vec::new()
        };
        (0..rows)
            .map(|index| {
                let row = left.get(index).cloned().unwrap_or_default();
                let cell = right.get(index).cloned().unwrap_or_default();
                Row {
                    text: format!("{}{}", mux_box::box_pad(&row.text, main_width), cell),
                    role: row.role,
                }
            })
            .collect()
    }
}

fn prompt_for(mode_info: &ModeInfo, tabs: &[TabInfo]) -> Option<Prompt> {
    let active_tab = tabs
        .iter()
        .find(|tab| tab.active)
        .map(|tab| tab.name.as_str())
        .unwrap_or("");
    match mode_info.mode {
        InputMode::RenameTab => Some(Prompt {
            title: "name".to_owned(),
            kind: "tab".to_owned(),
            value: active_tab.to_owned(),
            hint: "return creates   escape cancels   tab rename".to_owned(),
        }),
        InputMode::RenameSession => Some(Prompt {
            title: "name".to_owned(),
            kind: "session".to_owned(),
            value: mode_info.session_name.clone().unwrap_or_default(),
            hint: "return creates   escape cancels   session rename".to_owned(),
        }),
        InputMode::RenamePane => Some(Prompt {
            title: "name".to_owned(),
            kind: "pane".to_owned(),
            value: String::new(),
            hint: "return creates   escape cancels   pane rename".to_owned(),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_epoch_is_a_thursday() {
        let clock = Clock::from_unix(0);
        assert_eq!(
            (clock.year, clock.month, clock.day, clock.hour, clock.minute),
            (1970, 1, 1, 0, 0)
        );
        assert_eq!(clock.weekday, 4);
        assert_eq!(clock.date(), "Thu 1 Jan");
        assert_eq!(clock.time(), "00:00");
    }

    #[test]
    fn a_known_timestamp_becomes_a_civil_date() {
        let clock = Clock::from_unix(1_700_000_000);
        assert_eq!(
            (
                clock.year,
                clock.month,
                clock.day,
                clock.hour,
                clock.minute,
                clock.second
            ),
            (2023, 11, 14, 22, 13, 20)
        );
        assert_eq!(clock.weekday, 2);
    }

    #[test]
    fn leap_years_are_counted() {
        let clock = Clock::from_unix(951_782_400); // 2000-02-29T00:00:00Z
        assert_eq!((clock.year, clock.month, clock.day), (2000, 2, 29));
    }

    #[test]
    fn a_stamp_falls_back_until_it_fits() {
        let clock = Clock::from_unix(1_700_000_000);
        assert_eq!(
            clock.stamp(80, true, true),
            "Evening  22:13:20  2023-11-14 Tue"
        );
        assert_eq!(clock.stamp(20, true, true), "22:13:20  2023-11-14");
        assert_eq!(clock.stamp(5, true, false), "22:13");
        assert_eq!(clock.stamp(4, true, false), "");
    }

    fn model() -> BarModel {
        BarModel {
            layer: "pane".to_owned(),
            mode: "PANE".to_owned(),
            kind_filter: "any".to_owned(),
            clock: "12:34".to_owned(),
            date: "Wed 16 Dec".to_owned(),
            trigger: "p".to_owned(),
            session: "dev".to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn cells_name_the_model_parts() {
        let model = model();
        assert_eq!(model.cell_chars("mode"), "PANE any");
        assert_eq!(model.cell_chars("time"), "12:34");
        assert_eq!(model.cell_chars("date"), "Wed 16 Dec");
        assert_eq!(model.cell_chars("save"), "SAVE");
        assert_eq!(model.cell_chars("keys"), "p");
    }

    #[test]
    fn a_strip_is_a_stack_of_three_wide_boxes() {
        let model = model();
        let lines = model.strip_lines(&["mode"], 5, false);
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0], "╭───╮");
        assert_eq!(lines[1], "│ P │");
        assert_eq!(lines[4], "╰───╯");
    }

    #[test]
    fn a_docked_strip_fills_the_height() {
        let model = model();
        let lines = model.strip_lines(&["mode", "time"], 9, true);
        assert_eq!(lines.len(), 9);
        assert_eq!(lines[0], "╭───╮");
        assert_eq!(lines[lines.len() - 1], "╰───╯");
    }

    #[test]
    fn bar_rows_are_a_closed_box_with_the_title_on_top() {
        let model = model();
        let menu = MenuModel::from_mode_info(&ModeInfo::default(), &[], "any");
        let rows = model.bar_rows(30, &["mode", "keys"], &menu);
        assert_eq!(mux_box::char_len(&rows[0].text), 30);
        assert!(rows[0].text.starts_with("╭─┤ PANE [any] · dev ├"));
        assert_eq!(rows[rows.len() - 1].text, mux_box::rule_line("╰", "╯", 30));
        assert_eq!(rows[0].role, mux_box::RowRole::Border);
    }

    #[test]
    fn a_prompt_replaces_the_bar_rows() {
        let model = BarModel {
            prompt: Some(Prompt {
                title: "name".to_owned(),
                kind: "tab".to_owned(),
                value: "shell".to_owned(),
                hint: "return creates   escape cancels".to_owned(),
            }),
            ..model()
        };
        let rows = model.prompt_rows(40);
        assert_eq!(rows.len(), 4);
        assert!(rows[0].text.starts_with("╭─┤ name ├"));
        assert!(rows[1].text.starts_with("│ name for the new tab: shell▏"));
    }

    #[test]
    fn tab_rows_list_every_tab_and_mark_the_active_one() {
        let model = BarModel {
            tabs: vec![
                TabEntry {
                    position: 0,
                    name: "shell".to_owned(),
                    active: true,
                },
                TabEntry {
                    position: 1,
                    name: "vim".to_owned(),
                    active: false,
                },
            ],
            ..model()
        };
        let rows = model.tab_rows(40, 4);
        assert_eq!(rows.len(), 4);
        assert!(rows[1].text.contains("● shell"));
        assert!(rows[1].text.contains("vim"));
        assert_eq!(rows[1].role, mux_box::RowRole::Text);
    }

    #[test]
    fn the_status_bar_is_the_bar_box_beside_the_cell_column() {
        let model = model();
        let menu = MenuModel::from_mode_info(&ModeInfo::default(), &[], "any");
        let rows = model.status_rows(40, 6, &menu);
        assert_eq!(rows.len(), 6);
        assert!(rows.iter().all(|row| mux_box::char_len(&row.text) == 40));
        assert!(rows[0].text.starts_with("╭─┤ PANE [any] · dev ├"));
        assert!(rows[0].text.ends_with("╭───╮"));
    }

    #[test]
    fn a_one_row_tab_bar_stays_on_one_closed_row() {
        let model = model();
        let rows = model.tab_rows(40, 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(mux_box::char_len(&rows[0].text), 40);
        assert!(rows[0].text.starts_with('│'));
        assert!(rows[0].text.ends_with('│'));
    }
}
