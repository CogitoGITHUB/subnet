//! Bar model: what the multiplexer bar shows and where it sits.
//!
//! Mirrors `tui/bar/bar.rkt`, `bar-rows-shared.rkt`, `bar-state-shared.rkt`
//! and `bar-clock-shared.rkt`: a declarative list of items (mode, keys, time,
//! save, date), a place (bottom, top, left, right, sides, hidden), a style
//! (docked or floating), an optional tab strip and an optional name prompt.

use crate::keymap::{self, Keymap};
use crate::menu;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::Widget;
use std::time::{SystemTime, UNIX_EPOCH};

/// Where the bar sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarPlace {
    Bottom,
    Top,
    Left,
    Right,
    Sides,
    Hidden,
    /// A one-line bar used when the screen is short.
    Line,
}

impl BarPlace {
    pub const PLACES: [BarPlace; 5] = [
        BarPlace::Bottom,
        BarPlace::Top,
        BarPlace::Left,
        BarPlace::Right,
        BarPlace::Sides,
    ];

    pub fn name(self) -> &'static str {
        match self {
            BarPlace::Bottom => "bottom",
            BarPlace::Top => "top",
            BarPlace::Left => "left",
            BarPlace::Right => "right",
            BarPlace::Sides => "sides",
            BarPlace::Hidden => "hidden",
            BarPlace::Line => "line",
        }
    }

    pub fn from_name(name: &str) -> Self {
        match name {
            "top" => BarPlace::Top,
            "left" => BarPlace::Left,
            "right" => BarPlace::Right,
            "sides" => BarPlace::Sides,
            "hidden" => BarPlace::Hidden,
            "line" => BarPlace::Line,
            _ => BarPlace::Bottom,
        }
    }

    /// The next place in the cycle, coming back from hidden to `saved`.
    pub fn next(self, saved: BarPlace) -> Self {
        let now = if self == BarPlace::Hidden {
            saved
        } else {
            self
        };
        match BarPlace::PLACES.iter().position(|place| *place == now) {
            Some(index) if index + 1 < BarPlace::PLACES.len() => BarPlace::PLACES[index + 1],
            _ => BarPlace::PLACES[0],
        }
    }
}

/// Docked bars fill their edge; floating bars only take what they need.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarStyle {
    Docked,
    Floating,
}

/// One part of the bar, in `BAR_ORDER`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BarItem {
    Mode,
    Keys,
    Time,
    Save,
    Date,
}

pub const BAR_ORDER: [BarItem; 5] = [
    BarItem::Mode,
    BarItem::Keys,
    BarItem::Time,
    BarItem::Save,
    BarItem::Date,
];

impl BarItem {
    pub fn name(self) -> &'static str {
        match self {
            BarItem::Mode => "mode",
            BarItem::Keys => "keys",
            BarItem::Time => "time",
            BarItem::Save => "save",
            BarItem::Date => "date",
        }
    }
}

/// The strip of open tabs in the bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabStrip {
    pub names: Vec<String>,
    pub index: usize,
}

impl TabStrip {
    pub fn new(names: Vec<String>, index: usize) -> Self {
        Self { names, index }
    }

    pub fn text(&self) -> String {
        if self.names.is_empty() {
            return String::new();
        }
        let at = self.index.min(self.names.len() - 1);
        self.names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                if index == at {
                    format!("[{}]", name)
                } else {
                    name.clone()
                }
            })
            .collect::<Vec<String>>()
            .join(" ")
    }
}

/// A pending name prompt, drawn instead of the bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BarPrompt {
    pub what: String,
    pub text: String,
    pub hint: String,
}

impl BarPrompt {
    pub fn new(what: &str, text: &str, hint: &str) -> Self {
        Self {
            what: String::from(what),
            text: String::from(text),
            hint: String::from(hint),
        }
    }
}

/// The declarative bar.
#[derive(Clone, Debug)]
pub struct BarModel {
    pub place: BarPlace,
    pub saved_place: BarPlace,
    pub style: BarStyle,
    pub count: usize,
    pub focus_on: bool,
    pub order: Vec<BarItem>,
    pub unsaved: bool,
    pub pending: Vec<String>,
    pub layer: String,
    pub kind_filter: String,
    pub short: String,
    pub clock_time: String,
    pub clock_date: String,
    pub tab: Option<TabStrip>,
    pub tab_place: BarPlace,
    pub tab_joined: bool,
    pub prompt: Option<BarPrompt>,
    pub menu_pinned: bool,
    pub split_panes_on: bool,
}

impl Default for BarModel {
    fn default() -> Self {
        Self::new()
    }
}

impl BarModel {
    pub fn new() -> Self {
        Self {
            place: BarPlace::Bottom,
            saved_place: BarPlace::Bottom,
            style: BarStyle::Docked,
            count: BAR_ORDER.len(),
            focus_on: false,
            order: BAR_ORDER.to_vec(),
            unsaved: false,
            pending: Vec::new(),
            layer: String::from("visual"),
            kind_filter: String::from("any"),
            short: String::new(),
            clock_time: clock_time(),
            clock_date: clock_date(),
            tab: None,
            tab_place: BarPlace::Bottom,
            tab_joined: false,
            prompt: None,
            menu_pinned: false,
            split_panes_on: false,
        }
    }

    /// The items currently shown, in order.
    pub fn names(&self) -> Vec<BarItem> {
        self.order
            .iter()
            .copied()
            .take(self.count.min(self.order.len()))
            .collect()
    }

    /// A short screen turns a top or bottom bar into a single line.
    pub fn place_now(&self, height: u16) -> BarPlace {
        match self.place {
            BarPlace::Bottom | BarPlace::Top if height < 14 => BarPlace::Line,
            other => other,
        }
    }

    pub fn set_place(&mut self, place: BarPlace) {
        self.place = place;
        self.saved_place = place;
    }

    pub fn next_place(&mut self) -> BarPlace {
        let next = self.place.next(self.saved_place);
        self.set_place(next);
        next
    }

    pub fn toggle_hidden(&mut self) -> BarPlace {
        if self.place == BarPlace::Hidden {
            self.place = self.saved_place;
        } else {
            self.saved_place = self.place;
            self.place = BarPlace::Hidden;
        }
        self.place
    }

    pub fn toggle_style(&mut self) -> BarStyle {
        self.style = match self.style {
            BarStyle::Docked => BarStyle::Floating,
            BarStyle::Floating => BarStyle::Docked,
        };
        self.style
    }

    pub fn less(&mut self) -> usize {
        self.count = self.count.saturating_sub(1);
        self.count
    }

    pub fn more(&mut self) -> usize {
        self.count = (self.count + 1).min(self.order.len());
        self.count
    }

    /// What one strip cell shows.
    pub fn cell_chars(&self, item: BarItem) -> String {
        match item {
            BarItem::Mode => format!(
                "{} {}",
                menu::mode_label(&self.layer, &self.kind_filter),
                self.kind_filter
            ),
            BarItem::Time => self.clock_time.clone(),
            BarItem::Date => self.clock_date.clone(),
            BarItem::Save => String::from("SAVE"),
            BarItem::Keys => keymap::trigger_of(&self.layer)
                .map(keymap::kname)
                .unwrap_or_else(|| String::from("-")),
        }
    }

    /// A narrow vertical strip for the left or right edge.
    pub fn strip_lines(&self, names: &[BarItem], height: usize, docked: bool) -> Vec<String> {
        if names.is_empty() {
            return Vec::new();
        }
        let count = names.len();
        let budget = ((height.saturating_sub(2 + count.saturating_sub(1))) / count).max(1);
        let mut body: Vec<String> = Vec::new();
        for (index, name) in names.iter().enumerate() {
            if index > 0 {
                body.push(String::from("├───┤"));
            }
            let chars: Vec<char> = self.cell_chars(*name).chars().collect();
            for ch in chars.into_iter().take(budget) {
                body.push(format!("│ {} │", ch));
            }
        }
        let filler = if docked {
            (0..height.saturating_sub(2 + body.len()))
                .map(|_| String::from("│   │"))
                .collect::<Vec<String>>()
        } else {
            Vec::new()
        };
        let mut out = vec![String::from("╭───╮")];
        out.extend(body);
        out.extend(filler);
        out.push(String::from("╰───╯"));
        out
    }

    /// The keys line for the active layer.
    pub fn layer_keys_line(&self, keymap: &Keymap, width: usize) -> String {
        let mut names: Vec<String> = Vec::new();
        for binding in keymap.keys_of(&self.layer) {
            let text = format!("{} {}", binding.text(), menu::label_of(&binding.command));
            if !names.contains(&text) {
                names.push(text);
            }
        }
        let all = names.join("  ");
        let room = width.max(1);
        if all.chars().count() > room {
            format!("{}…", cut(&all, room.saturating_sub(1)))
        } else {
            all
        }
    }

    /// The keys line wrapped to `width`.
    pub fn layer_key_rows(&self, keymap: &Keymap, width: usize) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for binding in keymap.keys_of(&self.layer) {
            let text = format!("{} {}", binding.text(), menu::label_of(&binding.command));
            if !names.contains(&text) {
                names.push(text);
            }
        }
        let mut rows: Vec<String> = Vec::new();
        let mut row = String::new();
        for name in names {
            if row.is_empty() {
                row = name;
            } else if row.chars().count() + 2 + name.chars().count() > width {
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

    /// The bar box rows for the top or bottom edge.
    pub fn bar_rows(&self, keymap: &Keymap, width: usize) -> Vec<String> {
        if let Some(prompt) = &self.prompt {
            return prompt_rows(prompt, width);
        }
        let names = self.names();
        if names.is_empty() {
            return Vec::new();
        }
        let title = if names.contains(&BarItem::Mode) {
            format!(
                "{} [{}] · {}",
                menu::mode_label(&self.layer, &self.kind_filter),
                self.kind_filter,
                self.short
            )
        } else {
            String::from("bar")
        };
        let mut middle: Vec<String> = Vec::new();
        if names.contains(&BarItem::Keys) {
            let show = !self.pending.is_empty()
                || self.menu_pinned
                || !matches!(self.layer.as_str(), "visual" | "write");
            if show {
                for row in self.menu_rows(keymap, width) {
                    middle.push(body_line(&row, width));
                }
            }
        }
        if names.contains(&BarItem::Save) && self.unsaved {
            middle.push(edge_line("├", "┤", "save", "", width));
            middle.push(body_line("unsaved  SPC s saves", width));
        }
        let mut out = vec![edge_line("╭", "╮", &title, "", width)];
        out.extend(middle);
        out.push(rule_line("╰", "╯", width));
        out
    }

    /// The keys menu as plain text rows, built from the keymap.
    fn menu_rows(&self, keymap: &Keymap, width: usize) -> Vec<String> {
        let inner = width.saturating_sub(4).max(1);
        let data = crate::menu_shell::shell_menu(keymap, &self.layer, &self.pending, inner);
        let mut out: Vec<String> = Vec::new();
        for section in &data.sections {
            match section {
                menu::MenuSection::Table { headers, rows, .. } => {
                    if rows.is_empty() {
                        continue;
                    }
                    out.push(cut(&join_cells(headers), inner));
                    for row in rows {
                        out.push(cut(&join_cells(row), inner));
                    }
                }
                menu::MenuSection::Group { title, cells } => {
                    if cells.is_empty() {
                        continue;
                    }
                    out.push(cut(title, inner));
                    for cell in cells {
                        out.push(cut(&format!("  {}", cell), inner));
                    }
                }
            }
        }
        out
    }

    /// Compose the bar into the parts the layered view draws.
    pub fn plan(&self, keymap: &Keymap, width: usize, height: usize) -> BarPlan {
        if self.focus_on {
            return BarPlan::default();
        }
        if self.prompt.is_some() {
            let mut plan = BarPlan::default();
            plan.bottom = self.bar_rows(keymap, width);
            return plan;
        }
        let place = self.place_now(height as u16);
        let names = self.names();
        if names.is_empty() {
            return BarPlan::default();
        }
        let mut plan = BarPlan::default();
        let mut left_names: Vec<BarItem> = Vec::new();
        let mut right_names: Vec<BarItem> = Vec::new();
        match place {
            BarPlace::Top => plan.top = fit_rows(self.bar_rows(keymap, width), height),
            BarPlace::Bottom => plan.bottom = fit_rows(self.bar_rows(keymap, width), height),
            BarPlace::Line => {
                plan.bottom = self.bar_rows(keymap, width).into_iter().take(1).collect();
                plan.line = true;
            }
            BarPlace::Left | BarPlace::Right | BarPlace::Sides => match place {
                BarPlace::Left => left_names = names.clone(),
                BarPlace::Right => right_names = names.clone(),
                _ => {
                    for item in &names {
                        if matches!(*item, BarItem::Mode | BarItem::Keys)
                            || (*item == BarItem::Save && self.unsaved)
                        {
                            left_names.push(*item);
                        }
                        if matches!(*item, BarItem::Time | BarItem::Date) {
                            right_names.push(*item);
                        }
                    }
                }
            },
            BarPlace::Hidden => {}
        }
        if let Some(tab) = &self.tab {
            if height >= 16 && self.tab_place != BarPlace::Hidden {
                let tab_rows = tab_box(tab, width);
                let target = if self.tab_place == BarPlace::Top {
                    &mut plan.top
                } else {
                    &mut plan.bottom
                };
                if self.tab_joined && !target.is_empty() {
                    let joined = join_edge(&target[0]);
                    let mut combined = tab_rows;
                    combined.pop();
                    combined.push(joined);
                    combined.extend(target.iter().skip(1).cloned());
                    *target = combined;
                } else {
                    let mut combined = tab_rows;
                    combined.extend(target.iter().cloned());
                    *target = combined;
                }
            }
        }
        if !left_names.is_empty() || !right_names.is_empty() {
            let middle = height
                .saturating_sub(plan.top.len() + plan.bottom.len())
                .max(3);
            let room = width.saturating_sub(
                usize::from(!left_names.is_empty()) * 5
                    + usize::from(!right_names.is_empty()) * 5,
            );
            let docked = self.style == BarStyle::Docked && room >= 20;
            plan.left = self.strip_lines(&left_names, middle, docked);
            plan.right = self.strip_lines(&right_names, middle, docked);
        }
        plan
    }
}

/// Keep a box within `limit` rows, dropping body rows but keeping its bottom edge.
fn fit_rows(rows: Vec<String>, limit: usize) -> Vec<String> {
    let limit = limit.saturating_sub(4).max(2);
    if rows.len() <= limit {
        return rows;
    }
    let last = rows.last().cloned().unwrap_or_default();
    let mut out: Vec<String> = rows.into_iter().take(limit - 1).collect();
    out.push(last);
    out
}

/// The bar split into the edges it occupies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BarPlan {
    pub top: Vec<String>,
    pub left: Vec<String>,
    pub right: Vec<String>,
    pub bottom: Vec<String>,
    pub line: bool,
}

impl BarPlan {
    pub fn rows(&self) -> Vec<String> {
        let mut out = self.top.clone();
        out.extend(self.bottom.iter().cloned());
        out
    }

    pub fn left_width(&self) -> u16 {
        if self.left.is_empty() { 0 } else { 5 }
    }

    pub fn right_width(&self) -> u16 {
        if self.right.is_empty() { 0 } else { 5 }
    }

    pub fn is_empty(&self) -> bool {
        self.top.is_empty()
            && self.left.is_empty()
            && self.right.is_empty()
            && self.bottom.is_empty()
    }
}

fn prompt_rows(prompt: &BarPrompt, width: usize) -> Vec<String> {
    vec![
        edge_line("╭", "╮", "name", "", width),
        body_line(
            &format!("name for the new {}: {}▏", prompt.what, prompt.text),
            width,
        ),
        body_line(
            &format!("return creates   escape cancels   {}", prompt.hint),
            width,
        ),
        rule_line("╰", "╯", width),
    ]
}

fn tab_box(tab: &TabStrip, width: usize) -> Vec<String> {
    let inner = width.saturating_sub(4).max(1);
    let at = if tab.names.is_empty() {
        0
    } else {
        tab.index.min(tab.names.len() - 1)
    };
    let text = tab
        .names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            if index == at {
                format!("● {}", name)
            } else {
                name.clone()
            }
        })
        .collect::<Vec<String>>()
        .join("   ");
    vec![
        edge_line("╭", "╮", "buffer", "", width),
        body_line(&cut(&text, inner), width),
        rule_line("╰", "╯", width),
    ]
}

pub fn cut(text: &str, width: usize) -> String {
    text.chars().take(width).collect()
}

/// Join table cells with two spaces, dropping the empty trailing ones.
fn join_cells(cells: &[String]) -> String {
    cells
        .iter()
        .filter(|cell| !cell.is_empty())
        .map(|cell| cell.trim_end().to_string())
        .collect::<Vec<String>>()
        .join("  ")
}

pub fn pad(text: &str, width: usize) -> String {
    let mut out = cut(text, width);
    let used = out.chars().count();
    out.push_str(&" ".repeat(width.saturating_sub(used)));
    out
}

/// `╭─┤ label ├────╮`, with an optional label on the right edge too.
pub fn edge_line(left: &str, right: &str, label: &str, right_label: &str, width: usize) -> String {
    if width < 2 {
        return String::new();
    }
    let head = if label.is_empty() {
        String::from(left)
    } else {
        format!("{}─┤ {} ├", left, label)
    };
    let tail0 = if right_label.is_empty() {
        String::new()
    } else {
        format!("┤ {} ├─", right_label)
    };
    let tail = if head.chars().count() + tail0.chars().count() + 2 < width {
        tail0
    } else {
        String::new()
    };
    let head = if head.chars().count() + 1 > width {
        cut(&head, width.saturating_sub(1))
    } else {
        head
    };
    let fill = width.saturating_sub(head.chars().count() + tail.chars().count() + 1);
    format!("{}{}{}{}", head, "─".repeat(fill), tail, right)
}

pub fn rule_line(left: &str, right: &str, width: usize) -> String {
    format!("{}{}{}", left, "─".repeat(width.saturating_sub(2)), right)
}

pub fn body_line(text: &str, width: usize) -> String {
    let inner = width.saturating_sub(4).max(1);
    format!("│ {} │", pad(&cut(text, inner), inner))
}

/// Turn `╭──╮` into `├──┤` so a box can share an edge with the one above.
pub fn join_edge(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    if chars.len() < 2 {
        return String::from(line);
    }
    let mut out = String::from("├");
    out.extend(chars[1..chars.len() - 1].iter());
    out.push('┤');
    out
}

const DAY_NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTH_NAMES: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub fn two(number: u32) -> String {
    format!("{:02}", number)
}

// Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// (hour, minute, second, weekday, day, month, year), in UTC.
fn now_parts() -> (u32, u32, u32, u32, u32, u32, i64) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|span| span.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86400);
    let rest = secs.rem_euclid(86400);
    let (year, month, day) = civil_from_days(days);
    let hour = (rest / 3600) as u32;
    let minute = ((rest % 3600) / 60) as u32;
    let second = (rest % 60) as u32;
    let weekday = ((days + 4).rem_euclid(7)) as u32;
    (hour, minute, second, weekday, day, month, year)
}

pub fn clock_time() -> String {
    let (hour, minute, ..) = now_parts();
    format!("{}:{}", two(hour), two(minute))
}

pub fn clock_date() -> String {
    let (_, _, _, weekday, day, month, _) = now_parts();
    format!(
        "{} {} {}",
        DAY_NAMES[weekday as usize],
        day,
        MONTH_NAMES[(month.saturating_sub(1)) as usize]
    )
}

pub fn day_part(hour: u32) -> &'static str {
    match hour {
        0..=5 => "Night",
        6..=11 => "Morning",
        12..=13 => "Midday",
        14..=17 => "Afternoon",
        _ => "Evening",
    }
}

fn join_parts(parts: &[Option<String>]) -> String {
    let mut out: Vec<String> = Vec::new();
    for part in parts {
        if let Some(text) = part {
            if !text.is_empty() {
                out.push(text.clone());
            }
        }
    }
    out.join("  ")
}

fn maybe(on: bool, text: String) -> Option<String> {
    if on { Some(text) } else { None }
}

/// The clock text that fits in `room`, dropping parts as space runs out.
pub fn clock_stamp(room: usize, time: bool, date: bool) -> String {
    let (hour, minute, second, weekday, day, month, year) = now_parts();
    let hm = format!("{}:{}", two(hour), two(minute));
    let hms = format!("{}:{}", hm, two(second));
    let ymd = format!("{}-{}-{}", year, two(month), two(day));
    let part = String::from(day_part(hour));
    let weekday = String::from(DAY_NAMES[weekday as usize]);
    let variants = [
        join_parts(&[
            maybe(time, part.clone()),
            maybe(time, hms.clone()),
            maybe(date, format!("{} {}", ymd, weekday)),
        ]),
        join_parts(&[
            maybe(time, part.clone()),
            maybe(time, hms.clone()),
            maybe(date, ymd.clone()),
        ]),
        join_parts(&[maybe(time, hms.clone()), maybe(date, ymd.clone())]),
        join_parts(&[maybe(time, hm.clone()), maybe(date, ymd.clone())]),
        join_parts(&[maybe(time, hm.clone())]),
        String::new(),
    ];
    variants
        .into_iter()
        .find(|variant| variant.chars().count() <= room)
        .unwrap_or_default()
}

/// A rule with the clock in a chip near the right edge.
pub fn clock_rule_line(left: &str, right: &str, width: usize, time: bool, date: bool) -> String {
    let gap = 4;
    let text = clock_stamp(width.saturating_sub(10), time, date);
    if text.is_empty() {
        return rule_line(left, right, width);
    }
    let used = 4 + text.chars().count() + gap;
    format!(
        "{}{}┤ {} ├{}{}",
        left,
        "─".repeat(width.saturating_sub(2 + used)),
        text,
        "─".repeat(gap),
        right
    )
}

/// A ratatui widget that draws a [`BarPlan`] on the four edges of its area.
pub struct BarWidget<'a> {
    pub plan: &'a BarPlan,
}

fn put_line(buf: &mut Buffer, area: Rect, x: u16, y: u16, line: &str, style: Style) {
    if y >= area.bottom() || x >= area.right() {
        return;
    }
    match line.split_once('\u{1}') {
        Some((left, right)) => {
            buf.set_string(x, y, left, style);
            let offset = left.chars().count() as u16;
            buf.set_string(
                x + offset,
                y,
                right,
                Style::default()
                    .fg(crate::theme::error())
                    .add_modifier(Modifier::BOLD),
            );
        }
        None => buf.set_string(x, y, line, style),
    }
}

fn put_lines(buf: &mut Buffer, area: Rect, x: u16, y: u16, lines: &[String], style: Style) {
    for (index, line) in lines.iter().enumerate() {
        let row = y + index as u16;
        if row >= area.bottom() {
            break;
        }
        put_line(buf, area, x, row, line, style);
    }
}

impl Widget for BarWidget<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let plan = self.plan;
        let text = Style::default().fg(crate::theme::text());
        let quiet = Style::default().fg(crate::theme::dim());
        let top_height = (plan.top.len() as u16).min(area.height);
        put_lines(buf, area, area.x, area.y, &plan.top, text);
        let bottom_height = (plan.bottom.len() as u16).min(area.height);
        let bottom_y = area.y + area.height.saturating_sub(bottom_height);
        put_lines(buf, area, area.x, bottom_y, &plan.bottom, text);
        let middle_y = area.y + top_height;
        let middle_height = area.height.saturating_sub(top_height + bottom_height);
        if !plan.left.is_empty() {
            let rect = Rect {
                x: area.x,
                y: middle_y,
                width: 5.min(area.width),
                height: middle_height,
            };
            put_lines(buf, rect, area.x, middle_y, &plan.left, quiet);
        }
        if !plan.right.is_empty() {
            let x = area.x + area.width.saturating_sub(5);
            let rect = Rect {
                x,
                y: middle_y,
                width: 5.min(area.width),
                height: middle_height,
            };
            put_lines(buf, rect, x, middle_y, &plan.right, quiet);
        }
    }
}
