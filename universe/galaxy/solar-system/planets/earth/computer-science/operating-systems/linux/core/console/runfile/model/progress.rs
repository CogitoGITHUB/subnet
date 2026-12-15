//! One job: the progress ledger of a track.
//!
//! Progress is an append-only event log: one tab-separated line per
//! event, and the state of a step is computed from the events, never
//! stored as the truth. A new scheduling kind can be added later and
//! read the old events; regress is just another event.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The event kinds. They are open: a new kind needs no change to the others.
pub const EVENTS: [&str; 7] = ["done", "skip", "back", "pause", "resume", "level", "rename"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub at: u64,
    pub step: String,
    pub event: String,
    pub value: String,
    pub by: String,
}

/// The ledger of a page: .runfile/progress/<page file name>.tsv beside it.
pub fn ledger_path(page: &Path) -> PathBuf {
    let folder = page.parent().unwrap_or_else(|| Path::new("."));
    let name = page
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    folder
        .join(".runfile")
        .join("progress")
        .join(format!("{}.tsv", name))
}

pub fn parse_event(line: &str) -> Option<Event> {
    let parts: Vec<&str> = line.trim_end().split('\t').collect();
    if parts.len() < 5 {
        return None;
    }
    Some(Event {
        at: parts[0].parse().ok()?,
        step: parts[1].to_string(),
        event: parts[2].to_string(),
        value: parts[3].to_string(),
        by: parts[4].to_string(),
    })
}

pub fn read_events(path: &Path) -> Vec<Event> {
    fs::read_to_string(path)
        .map(|text| text.lines().filter_map(parse_event).collect())
        .unwrap_or_default()
}

/// Append one event. An unknown event is refused by name.
pub fn append(
    path: &Path,
    step: &str,
    event: &str,
    value: &str,
    by: &str,
) -> Result<Event, String> {
    if step.is_empty() {
        return Err(String::from("an event needs a step name"));
    }
    if !EVENTS.contains(&event) {
        return Err(format!(
            "unknown event {}; use one of {}",
            event,
            EVENTS.join(", ")
        ));
    }
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let event = Event {
        at,
        step: step.to_string(),
        event: event.to_string(),
        value: value.to_string(),
        by: by.to_string(),
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)
            .map_err(|e| format!("cannot make {}: {}", dir.display(), e))?;
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("cannot open {}: {}", path.display(), e))?;
    writeln!(
        file,
        "{}\t{}\t{}\t{}\t{}",
        event.at, event.step, event.event, event.value, event.by
    )
    .map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
    Ok(event)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepState {
    pub step: String,
    pub state: String,
    pub level: Option<u32>,
    pub at: u64,
    /// How many times the step was done, for a repeat.
    pub done: u32,
    /// When it was last done.
    pub last_done: u64,
}

/// Fold the events into one state per step: the last event wins.
pub fn states(events: &[Event]) -> Vec<StepState> {
    let mut out: Vec<StepState> = Vec::new();
    for ev in events {
        if ev.event == "rename" {
            let new = ev.value.trim().to_string();
            if !new.is_empty() {
                let old = out.iter().position(|s| s.step == ev.step);
                let already = out.iter().position(|s| s.step == new);
                match (old, already) {
                    (Some(o), Some(n)) => {
                        let done = out[o].done;
                        let last = out[o].last_done;
                        out[n].done += done;
                        out[n].last_done = out[n].last_done.max(last);
                        out.remove(o);
                    }
                    (Some(o), None) => out[o].step = new,
                    _ => {}
                }
            }
            continue;
        }
        if !out.iter().any(|s| s.step == ev.step) {
            out.push(StepState {
                step: ev.step.clone(),
                state: String::from("pending"),
                level: None,
                at: 0,
                done: 0,
                last_done: 0,
            });
        }
        let entry = out.iter_mut().find(|s| s.step == ev.step).expect("just added");
        entry.at = ev.at;
        match ev.event.as_str() {
            "done" => {
                entry.state = String::from("done");
                entry.done += 1;
                entry.last_done = ev.at;
            }
            "skip" => entry.state = String::from("skipped"),
            "back" => entry.state = String::from("pending"),
            "pause" => entry.state = String::from("paused"),
            "resume" => entry.state = String::from("running"),
            "level" => entry.level = ev.value.parse().ok(),
            _ => {}
        }
    }
    out
}

pub fn state_of<'a>(states: &'a [StepState], step: &str) -> Option<&'a StepState> {
    states.iter().find(|s| s.step == step)
}

/// The state of every step of a compiled checklist: the events of every
/// track's ledger, in time order, so the last event wins across files.
pub fn compiled_states(tracks: &[PathBuf]) -> Vec<StepState> {
    let mut events: Vec<Event> = Vec::new();
    for track in tracks {
        events.extend(read_events(&ledger_path(track)));
    }
    events.sort_by_key(|e| e.at);
    states(&events)
}

/// One reference block of a track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub target: String,
    /// The line of the reference block, where a link to this step leads.
    pub line: u32,
    pub level: u32,
    pub every: String,
    pub minutes: u32,
    pub note: String,
    pub replaces: String,
    /// Steps that must be done first: nested link blocks with relation prerequisite.
    pub after: Vec<String>,
    /// Steps that wait for this one: nested link blocks with relation leads-to.
    pub leads_to: Vec<String>,
    /// How the step repeats, from a nested repeat block.
    pub repeat: Option<Repeat>,
    /// After this time (seconds since 1970) the step is no longer due.
    pub until: Option<u64>,
    /// The minutes a nested timer block gives.
    pub timer: Option<Timer>,
}

/// The timer kinds: a countdown, a count up, work and rest, or a clock time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Timer {
    Countdown(u32),
    Countup(u32),
    Interval(u32, u32),
    Until(String),
}

/// Minutes and seconds as m:ss.
pub fn clock(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// What a timer says at `elapsed` seconds after it started.
pub fn timer_text(timer: &Timer, elapsed: u64) -> String {
    match timer {
        Timer::Countdown(m) => {
            let total = *m as u64 * 60;
            if elapsed >= total {
                String::from("done")
            } else {
                format!("{} left", clock(total - elapsed))
            }
        }
        Timer::Countup(m) => {
            let total = *m as u64 * 60;
            format!("{} of {}", clock(elapsed.min(total)), clock(total))
        }
        Timer::Interval(work, rest) => {
            let cycle = (*work + *rest) as u64 * 60;
            let pos = if cycle == 0 { 0 } else { elapsed % cycle };
            if pos < *work as u64 * 60 {
                format!("work {} left", clock(*work as u64 * 60 - pos))
            } else {
                format!("rest {} left", clock(cycle - pos))
            }
        }
        Timer::Until(at) => format!("until {}", at),
    }
}

/// The timer as one short word and number, for the walk line.
pub fn timer_label(timer: &Timer) -> String {
    match timer {
        Timer::Countdown(m) => format!("timer {} min", m),
        Timer::Countup(m) => format!("timer up to {} min", m),
        Timer::Interval(w, r) => format!("timer {} work {} rest", w, r),
        Timer::Until(at) => format!("timer until {}", at),
    }
}

/// The repeat kinds: a number of times, forever, or spaced practice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Repeat {
    Times(u32),
    Forever,
    Spaced,
}

/// The days spaced practice waits after the 1st, 2nd, ... done, then the last.
pub const SPACED_DAYS: [u64; 6] = [1, 3, 7, 16, 35, 70];

/// The references a track file holds, in order.
pub fn references(text: &str) -> Vec<Reference> {
    use crate::buffer::Buffer;
    use crate::parser::{parse, Node};

    fn get(block: &crate::parser::Block, key: &str) -> String {
        block
            .declarations
            .iter()
            .find(|d| d.keyword == key)
            .map(|d| d.value.trim().to_string())
            .unwrap_or_default()
    }

    fn walk(nodes: &[Node], buffer: &Buffer, out: &mut Vec<Reference>) {
        for node in nodes {
            if let Node::Block(block) = node {
                if block.name == "reference" {
                    let target = get(block, "target");
                    if !target.is_empty() {
                        let mut after: Vec<String> = Vec::new();
                        linked(&block.children, "prerequisite", &mut after);
                        let mut leads: Vec<String> = Vec::new();
                        linked(&block.children, "leads-to", &mut leads);
                        let (repeat, until, timer) = repeat_part(block, buffer);
                        out.push(Reference {
                            target,
                            line: block.line as u32,
                            level: get(block, "level").parse().unwrap_or(1),
                            every: get(block, "every"),
                            minutes: get(block, "minutes").parse().unwrap_or(0),
                            note: get(block, "note"),
                            replaces: get(block, "replaces"),
                            after,
                            leads_to: leads,
                            repeat,
                            until,
                            timer,
                        });
                    }
                }
                walk(&block.children, buffer, out);
            }
        }
    }

    /// The text lines of a block, without its start and end lines and its
    /// declarations.
    fn content_lines(buffer: &Buffer, block: &crate::parser::Block) -> Vec<String> {
        let raw = String::from_utf8_lossy(buffer.slice(block.span.start, block.span.end)).to_string();
        let end = format!("{} end", block.name);
        let mut out: Vec<String> = Vec::new();
        for line in raw.lines().skip(1) {
            let t = line.trim();
            if t.is_empty() {
                continue;
            }
            if t == end {
                break;
            }
            if let Some((key, _)) = t.split_once(':') {
                if crate::parser::DECLARATION_KEYWORDS.contains(&key) {
                    continue;
                }
            }
            out.push(t.to_string());
        }
        out
    }

    /// One timer kind, from its first line: a number is a countdown of that
    /// many minutes.
    fn parse_timer(lines: &[String]) -> Option<Timer> {
        let parts: Vec<&str> = lines.first()?.split_whitespace().collect();
        match *parts.first()? {
            "countdown" => parts.get(1)?.parse().ok().map(Timer::Countdown),
            "countup" => parts.get(1)?.parse().ok().map(Timer::Countup),
            "interval" => Some(Timer::Interval(parts.get(1)?.parse().ok()?, parts.get(2)?.parse().ok()?)),
            "until" => Some(Timer::Until(parts.get(1)?.to_string())),
            n => n.parse().ok().map(Timer::Countdown),
        }
    }

    /// The repeat, until and timer parts of a step, from its nested blocks.
    fn repeat_part(
        block: &crate::parser::Block,
        buffer: &Buffer,
    ) -> (Option<Repeat>, Option<u64>, Option<Timer>) {
        let mut repeat: Option<Repeat> = None;
        let mut until: Option<u64> = None;
        let mut timer: Option<Timer> = None;
        for child in &block.children {
            if let Node::Block(c) = child {
                let lines = content_lines(buffer, c);
                match c.name.as_str() {
                    "repeat" => {
                        for line in lines {
                            if let Some(rest) = line.strip_prefix("until ") {
                                until = rest.trim().parse().ok();
                            } else if repeat.is_none() {
                                repeat = match line.as_str() {
                                    "forever" => Some(Repeat::Forever),
                                    "spaced" => Some(Repeat::Spaced),
                                    n => n.parse::<u32>().ok().map(Repeat::Times),
                                };
                            }
                        }
                    }
                    "timer" => {
                        timer = parse_timer(&lines);
                    }
                    _ => {}
                }
            }
        }
        (repeat, until, timer)
    }

    /// A link block with the relation names a step: prerequisite is a step
    /// to wait for, leads-to is a step that waits for this one.
    fn linked(nodes: &[Node], relation: &str, out: &mut Vec<String>) {
        for node in nodes {
            if let Node::Block(block) = node {
                if block.name == "link" && get(block, "relation") == relation {
                    let target = get(block, "target");
                    if !target.is_empty() && !out.contains(&target) {
                        out.push(target);
                    }
                }
                linked(&block.children, relation, out);
            }
        }
    }

    let buffer = Buffer::from_text(text);
    let tree = parse(&buffer);
    let mut out: Vec<Reference> = Vec::new();
    walk(&tree.nodes, &buffer, &mut out);
    // leads-to is the other side of prerequisite: the named step waits.
    let edges: Vec<(String, String)> = out
        .iter()
        .flat_map(|r| r.leads_to.iter().map(move |t| (r.target.clone(), t.clone())))
        .collect();
    for (from, to) in edges {
        if let Some(r) = out.iter_mut().find(|r| r.target == to) {
            if !r.after.contains(&from) {
                r.after.push(from);
            }
        }
    }
    out
}

/// The prerequisite cycles of a track, each as its steps and back to the
/// first, such as a -> b -> a. Empty when there is none.
pub fn prerequisite_cycles(refs: &[Reference]) -> Vec<Vec<String>> {
    let mut cycles: Vec<Vec<String>> = Vec::new();
    for r in refs {
        let mut path: Vec<String> = vec![r.target.clone()];
        let mut at = r.target.clone();
        loop {
            let next = refs
                .iter()
                .find(|x| x.target == at)
                .and_then(|x| x.after.first().cloned());
            match next {
                Some(n) if path.contains(&n) => {
                    let from = path.iter().position(|p| *p == n).unwrap();
                    let mut cycle: Vec<String> = path[from..].to_vec();
                    cycle.push(n);
                    if !cycles.iter().any(|c| c.len() == cycle.len() && c.iter().all(|x| cycle.contains(x))) {
                        cycles.push(cycle);
                    }
                    break;
                }
                Some(n) => {
                    path.push(n.clone());
                    at = n;
                }
                None => break,
            }
        }
    }
    cycles
}

/// The steps a walk at `level` shows, in order: every reference up to
/// the level, and a replaced step is hidden once its replacement enters.
pub fn visible_steps(refs: &[Reference], level: u32) -> Vec<String> {
    let shown: Vec<&Reference> = refs.iter().filter(|r| r.level <= level).collect();
    let mut out: Vec<String> = Vec::new();
    for r in &shown {
        let replaced = shown
            .iter()
            .any(|other| other.replaces == r.target && other.level > r.level);
        if !replaced && !out.contains(&r.target) {
            out.push(r.target.clone());
        }
    }
    out
}

/// The steps a track file names: every target of its reference blocks.
pub fn reference_targets(text: &str) -> Vec<String> {
    references(text).into_iter().map(|r| r.target).collect()
}

/// "every: 1h" as seconds. Units: m minutes, h hours, d days.
pub fn every_seconds(every: &str) -> Option<u64> {
    let every = every.trim();
    if every.is_empty() {
        return None;
    }
    let unit = every.chars().last()?;
    let number: u64 = every[..every.len() - unit.len_utf8()].trim().parse().ok()?;
    let scale = match unit {
        'm' => 60,
        'h' => 60 * 60,
        'd' => 24 * 60 * 60,
        _ => return None,
    };
    Some(number * scale)
}

/// True when a step should come up now: it has a period and its last
/// done is older than one period, or it was never done.
pub fn is_due(reference: &Reference, state: Option<&StepState>, now: u64) -> bool {
    if let Some(until) = reference.until {
        if now >= until {
            return false;
        }
    }
    match &reference.repeat {
        Some(Repeat::Times(times)) => {
            let done = state.map(|s| s.done).unwrap_or(0);
            if done < *times {
                return state.map(|s| s.state != "paused").unwrap_or(true);
            }
        }
        Some(Repeat::Forever) => {
            return state.map(|s| s.state != "paused").unwrap_or(true);
        }
        Some(Repeat::Spaced) => {
            let done = state.map(|s| s.done).unwrap_or(0);
            if done == 0 {
                return true;
            }
            let last = state.map(|s| s.last_done).unwrap_or(0);
            let days = SPACED_DAYS[(done as usize - 1).min(SPACED_DAYS.len() - 1)];
            return now >= last + days * 86400;
        }
        None => {}
    }
    match every_seconds(&reference.every) {
        None => state.map(|s| s.state != "done").unwrap_or(true),
        Some(period) => match state {
            Some(s) if s.state == "done" => now >= s.at + period,
            _ => true,
        },
    }
}

/// True when every prerequisite of a step is done.
pub fn is_ready(reference: &Reference, states: &[StepState]) -> bool {
    reference
        .after
        .iter()
        .all(|dep| state_of(states, dep).map(|s| s.state == "done").unwrap_or(false))
}

/// The due steps of a walk at `level`, in track order.
pub fn due_steps(refs: &[Reference], states: &[StepState], level: u32, now: u64) -> Vec<String> {
    visible_steps(refs, level)
        .into_iter()
        .filter(|step| {
            let reference = refs.iter().find(|r| &r.target == step);
            match reference {
                Some(r) => is_ready(r, states) && is_due(r, state_of(states, step), now),
                None => state_of(states, step).map(|s| s.state != "done").unwrap_or(true),
            }
        })
        .collect()
}

/// One track file: its title, goal, sort, chain parts and references.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Track {
    pub title: String,
    pub goal: String,
    pub sort: String,
    pub next: Vec<String>,
    pub parallel: Vec<String>,
    pub include: Vec<String>,
    pub refs: Vec<Reference>,
}

fn name_list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

/// The text of a title block, without its declarations and openers.
fn title_text(buffer: &crate::buffer::Buffer, block: &crate::parser::Block) -> String {
    let raw = buffer.slice(block.span.start, block.span.end);
    let text = String::from_utf8_lossy(raw).to_string();
    let all: Vec<&str> = text.lines().collect();
    if all.len() < 3 {
        return String::new();
    }
    let mut parts: Vec<String> = Vec::new();
    for line in &all[1..all.len() - 1] {
        let t = line.trim();
        let decl = block
            .declarations
            .iter()
            .any(|d| t.starts_with(&format!("{}:", d.keyword)));
        if t.ends_with(" start") {
            break;
        }
        if !decl && !t.is_empty() {
            parts.push(t.to_string());
        }
    }
    parts.join(" ")
}

/// Read a track file: the title block gives the title and the parts,
/// the reference blocks give the steps.
pub fn read_track(text: &str) -> Track {
    use crate::buffer::Buffer;
    use crate::parser::{parse, Node};

    let buffer = Buffer::from_text(text);
    let tree = parse(&buffer);
    let mut track = Track::default();
    fn walk(nodes: &[Node], buffer: &crate::buffer::Buffer, track: &mut Track) {
        for node in nodes {
            if let Node::Block(block) = node {
                if block.name == "title" && track.title.is_empty() {
                    track.title = title_text(buffer, block);
                    for d in &block.declarations {
                        match d.keyword.as_str() {
                            "goal" => track.goal = d.value.trim().to_string(),
                            "sort" => track.sort = d.value.trim().to_string(),
                            "next" => track.next = name_list(&d.value),
                            "parallel" => track.parallel = name_list(&d.value),
                            "include" => track.include = name_list(&d.value),
                            _ => {}
                        }
                    }
                }
                walk(&block.children, buffer, track);
            }
        }
    }
    walk(&tree.nodes, &buffer, &mut track);
    track.refs = references(text);
    track
}

/// Days since 1970-01-01.
pub fn day_of(at: u64) -> u64 {
    at / 86400
}

/// The civil date of a day count (Howard Hinnant's algorithm).
pub fn civil(days: u64) -> (i64, u32, u32) {
    let z = days as i64 + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 0 is Monday: 1970-01-01 was a Thursday.
pub fn weekday(days: u64) -> usize {
    ((days + 3) % 7) as usize
}

/// Done and skipped counts per day, oldest first.
pub fn history(events: &[Event]) -> Vec<(u64, usize, usize)> {
    let mut days: Vec<(u64, usize, usize)> = Vec::new();
    for ev in events {
        let day = day_of(ev.at);
        if !days.iter().any(|d| d.0 == day) {
            days.push((day, 0, 0));
        }
        let entry = days.iter_mut().find(|d| d.0 == day).expect("just added");
        match ev.event.as_str() {
            "done" => entry.1 += 1,
            "skip" => entry.2 += 1,
            _ => {}
        }
    }
    days.sort();
    days
}

/// How many days back from the newest done day are consecutive.
pub fn streak(events: &[Event]) -> u32 {
    let mut done_days: Vec<u64> = Vec::new();
    for ev in events {
        if ev.event == "done" {
            let day = day_of(ev.at);
            if !done_days.contains(&day) {
                done_days.push(day);
            }
        }
    }
    done_days.sort();
    let mut count = 0u32;
    let mut last: Option<u64> = None;
    for day in done_days.iter().rev() {
        match last {
            None => count = 1,
            Some(prev) if prev == day + 1 => count += 1,
            _ => break,
        }
        last = Some(*day);
    }
    count
}

/// The last seven days, one symbol each: x done, o other events, . none.
pub fn week(events: &[Event]) -> Vec<(u64, char)> {
    let today = day_of(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    );
    (0..7u64)
        .map(|back| {
            let day = today.saturating_sub(6 - back);
            let mut symbol = '.';
            for ev in events {
                if day_of(ev.at) == day {
                    if ev.event == "done" {
                        symbol = 'x';
                    } else if symbol == '.' {
                        symbol = 'o';
                    }
                }
            }
            (day, symbol)
        })
        .collect()
}

/// The week as two lines: the day names, then the marks.
pub fn week_grid(events: &[Event]) -> String {
    const NAMES: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
    let marks = week(events);
    let mut top = String::new();
    let mut bottom = String::new();
    for (day, symbol) in &marks {
        let name = NAMES[weekday(*day)];
        top.push_str(&format!("{:<3}", name));
        bottom.push_str(&format!("{:<3}", symbol));
    }
    format!("{}\n{}", top.trim_end(), bottom.trim_end())
}

/// The current step of a walk: the first visible step not done.
pub fn current_step(steps: &[String], states: &[StepState]) -> Option<String> {
    steps
        .iter()
        .find(|s| state_of(states, s).map(|st| st.state != "done").unwrap_or(true))
        .cloned()
}

/// One line for the walk: the step, its state and what it holds.
pub fn walk_line(reference: Option<&Reference>, state: Option<&StepState>) -> String {
    let target = reference.map(|r| r.target.clone()).unwrap_or_default();
    let state = state.map(|s| s.state.clone()).unwrap_or_else(|| String::from("pending"));
    let mut parts: Vec<String> = Vec::new();
    if let Some(r) = reference {
        if r.minutes > 0 {
            parts.push(format!("{} min", r.minutes));
        }
        if !r.every.is_empty() {
            parts.push(format!("every {}", r.every));
        }
        match &r.repeat {
            Some(Repeat::Times(n)) => parts.push(format!("{} times", n)),
            Some(Repeat::Forever) => parts.push(String::from("forever")),
            Some(Repeat::Spaced) => parts.push(String::from("spaced")),
            None => {}
        }
        if let Some(until) = r.until {
            parts.push(format!("until {}", until));
        }
        if let Some(t) = &r.timer {
            parts.push(timer_label(t));
        }
        if !r.note.is_empty() {
            parts.push(r.note.clone());
        }
    }
    if parts.is_empty() {
        format!("{}  ({})", target, state)
    } else {
        format!("{}  ({})  {}", target, state, parts.join(", "))
    }
}

/// The alerts of now: what is due, with how late or how soon.
pub fn alerts(refs: &[Reference], states: &[StepState], level: u32, now: u64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for step in visible_steps(refs, level) {
        let reference = refs.iter().find(|r| r.target == step);
        let state = state_of(states, &step);
        if !reference.map(|r| is_due(r, state, now)).unwrap_or(true) {
            continue;
        }
        let text = match (reference.and_then(|r| every_seconds(&r.every)), state) {
            (Some(period), Some(s)) if s.state == "done" => {
                let late = now.saturating_sub(s.at + period);
                if late == 0 {
                    format!("{}: due now", step)
                } else {
                    format!("{}: due {}m ago", step, late / 60)
                }
            }
            _ => format!("{}: due", step),
        };
        out.push(text);
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_event_wins() {
        let events = vec![
            Event { at: 1, step: "a".into(), event: "done".into(), value: "".into(), by: "".into() },
            Event { at: 2, step: "a".into(), event: "back".into(), value: "".into(), by: "".into() },
        ];
        let states = states(&events);
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].state, "pending");
    }

    #[test]
    fn a_level_event_keeps_its_number() {
        let events = vec![Event { at: 1, step: "a".into(), event: "level".into(), value: "2".into(), by: "".into() }];
        assert_eq!(states(&events)[0].level, Some(2));
    }

    #[test]
    fn a_line_round_trips() {
        let line = "1700000000\tstep one\tdone\t\tcli";
        let ev = parse_event(line).unwrap();
        assert_eq!(ev.step, "step one");
        assert_eq!(ev.event, "done");
    }

    #[test]
    fn an_unknown_event_is_refused() {
        let dir = std::env::temp_dir().join(format!("runfile-progress-{}", std::process::id()));
        let path = dir.join("x.tsv");
        assert!(append(&path, "a", "explode", "", "test").is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn reference_targets_reads_a_track() {
        let text = "reference start\ntarget: stretch\nreference end\nreference start\ntarget: water\nreference end\n";
        assert_eq!(reference_targets(text), vec!["stretch", "water"]);
    }

    #[test]
    fn a_level_hides_what_is_above_it() {
        let text = "reference start\ntarget: a\nreference end\nreference start\ntarget: b\nlevel: 2\nreference end\n";
        let refs = references(text);
        assert_eq!(visible_steps(&refs, 1), vec!["a"]);
        assert_eq!(visible_steps(&refs, 2), vec!["a", "b"]);
    }

    #[test]
    fn a_replacement_hides_the_replaced_step() {
        let text = "reference start\ntarget: push-ups\nreference end\nreference start\ntarget: push-ups-twenty\nlevel: 2\nreplaces: push-ups\nreference end\n";
        let refs = references(text);
        assert_eq!(visible_steps(&refs, 1), vec!["push-ups"]);
        assert_eq!(visible_steps(&refs, 2), vec!["push-ups-twenty"]);
    }

    #[test]
    fn every_reads_minutes_hours_days() {
        assert_eq!(every_seconds("30m"), Some(1800));
        assert_eq!(every_seconds("1h"), Some(3600));
        assert_eq!(every_seconds("2d"), Some(172800));
        assert_eq!(every_seconds("soon"), None);
    }

    #[test]
    fn a_done_step_is_due_after_its_period() {
        let refs = references("reference start\ntarget: water\nevery: 1h\nreference end\n");
        let done = states(&[Event { at: 1000, step: "water".into(), event: "done".into(), value: "".into(), by: "".into() }]);
        assert!(!is_due(&refs[0], state_of(&done, "water"), 1000 + 3599));
        assert!(is_due(&refs[0], state_of(&done, "water"), 1000 + 3600));
    }

    #[test]
    fn a_fresh_step_is_due() {
        let refs = references("reference start\ntarget: water\nreference end\n");
        assert!(is_due(&refs[0], None, 0));
        assert_eq!(due_steps(&refs, &[], 1, 0), vec!["water"]);
    }

    #[test]
    fn a_prerequisite_step_waits() {
        let text = "reference start\ntarget: warm up\nreference end\nreference start\ntarget: run\nlink start\nrelation: prerequisite\ntarget: warm up\nlink end\nreference end\n";
        let refs = references(text);
        assert_eq!(refs[1].after, vec!["warm up"]);
        assert!(!is_ready(&refs[1], &[]));
        assert_eq!(due_steps(&refs, &[], 1, 0), vec!["warm up"]);
        let done = states(&[Event { at: 1, step: "warm up".into(), event: "done".into(), value: "".into(), by: "".into() }]);
        assert!(is_ready(&refs[1], &done));
        assert_eq!(due_steps(&refs, &done, 1, 0), vec!["run"]);
    }

    #[test]
    fn a_repeat_brings_a_step_back() {
        let text = "reference start\ntarget: push-ups\nrepeat start\n3\nrepeat end\nreference end\n";
        let refs = references(text);
        assert_eq!(refs[0].repeat, Some(Repeat::Times(3)));
        let done = |at: u64| Event {
            at,
            step: "push-ups".into(),
            event: "done".into(),
            value: "".into(),
            by: "".into(),
        };
        let once = states(&[done(1)]);
        assert!(is_due(&refs[0], state_of(&once, "push-ups"), 0));
        let thrice = states(&[done(1), done(2), done(3)]);
        assert_eq!(state_of(&thrice, "push-ups").unwrap().done, 3);
        assert!(!is_due(&refs[0], state_of(&thrice, "push-ups"), 0));
    }

    #[test]
    fn a_forever_repeat_never_ends() {
        let refs = references("reference start\ntarget: water\nrepeat start\nforever\nrepeat end\nreference end\n");
        assert_eq!(refs[0].repeat, Some(Repeat::Forever));
        let done = states(&[Event { at: 1, step: "water".into(), event: "done".into(), value: "".into(), by: "".into() }]);
        assert!(is_due(&refs[0], state_of(&done, "water"), 2));
    }

    #[test]
    fn spaced_practice_waits_longer_after_each_done() {
        let refs = references("reference start\ntarget: card\nrepeat start\nspaced\nrepeat end\nreference end\n");
        assert_eq!(refs[0].repeat, Some(Repeat::Spaced));
        let day = 86400;
        let one = states(&[Event { at: 100, step: "card".into(), event: "done".into(), value: "".into(), by: "".into() }]);
        assert!(!is_due(&refs[0], state_of(&one, "card"), 100 + day - 1));
        assert!(is_due(&refs[0], state_of(&one, "card"), 100 + day));
        let two = states(&[
            Event { at: 100, step: "card".into(), event: "done".into(), value: "".into(), by: "".into() },
            Event { at: 100 + day, step: "card".into(), event: "done".into(), value: "".into(), by: "".into() },
        ]);
        assert!(!is_due(&refs[0], state_of(&two, "card"), 100 + day + 3 * day - 1));
        assert!(is_due(&refs[0], state_of(&two, "card"), 100 + day + 3 * day));
    }

    #[test]
    fn a_repeat_stops_at_its_until_and_reads_its_timer() {
        let refs = references(
            "reference start\ntarget: stretch\nrepeat start\nforever\nuntil 500\nrepeat end\ntimer start\n5\ntimer end\nreference end\n",
        );
        assert_eq!(refs[0].until, Some(500));
        assert_eq!(refs[0].timer, Some(Timer::Countdown(5)));
        assert!(is_due(&refs[0], None, 499));
        assert!(!is_due(&refs[0], None, 500));
        assert!(walk_line(Some(&refs[0]), None).contains("timer 5 min"));
    }

    #[test]
    fn a_compiled_checklist_reads_every_ledger() {
        let dir = std::env::temp_dir().join(format!("runfile-compiled-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.run");
        let b = dir.join("b.run");
        std::fs::write(&a, "").unwrap();
        std::fs::write(&b, "").unwrap();
        let la = ledger_path(&a);
        let lb = ledger_path(&b);
        std::fs::create_dir_all(la.parent().unwrap()).unwrap();
        std::fs::write(&la, "10\twarm up\tdone\t\tme\n").unwrap();
        std::fs::write(&lb, "5\trun\tback\t\tme\n20\trun\tdone\t\tme\n").unwrap();
        let states = compiled_states(&[a, b]);
        assert_eq!(state_of(&states, "warm up").unwrap().state, "done");
        assert_eq!(state_of(&states, "run").unwrap().state, "done");
        let refs = references("reference start\ntarget: warm up\nreference end\nreference start\ntarget: run\nlink start\nrelation: prerequisite\ntarget: warm up\nlink end\nreference end\n");
        assert!(is_ready(&refs[1], &states));
    }

    #[test]
    fn a_timer_says_where_it_is() {
        assert_eq!(timer_text(&Timer::Countdown(5), 60), "4:00 left");
        assert_eq!(timer_text(&Timer::Countdown(5), 300), "done");
        assert_eq!(timer_text(&Timer::Countup(5), 90), "1:30 of 5:00");
        assert_eq!(timer_text(&Timer::Interval(1, 1), 30), "work 0:30 left");
        assert_eq!(timer_text(&Timer::Interval(1, 1), 90), "rest 0:30 left");
        assert_eq!(timer_text(&Timer::Until(String::from("08:00")), 0), "until 08:00");
    }

    #[test]
    fn leads_to_waits_for_the_step_it_names() {
        let text = "reference start\ntarget: warm up\nlink start\nrelation: leads-to\ntarget: run\nlink end\nreference end\nreference start\ntarget: run\nreference end\n";
        let refs = references(text);
        assert_eq!(refs[1].after, vec!["warm up"]);
        assert!(!is_ready(&refs[1], &[]));
        assert_eq!(due_steps(&refs, &[], 1, 0), vec!["warm up"]);
    }

    #[test]
    fn a_prerequisite_cycle_is_found() {
        let text = "reference start\ntarget: a\nlink start\nrelation: prerequisite\ntarget: b\nlink end\nreference end\nreference start\ntarget: b\nlink start\nrelation: prerequisite\ntarget: a\nlink end\nreference end\n";
        let refs = references(text);
        assert_eq!(
            prerequisite_cycles(&refs),
            vec![vec!["a".to_string(), "b".to_string(), "a".to_string()]]
        );
    }

    #[test]
    fn a_rename_moves_the_progress() {
        let events = vec![
            Event { at: 1, step: "old".into(), event: "done".into(), value: "".into(), by: "".into() },
            Event { at: 2, step: "old".into(), event: "rename".into(), value: "new".into(), by: "".into() },
            Event { at: 3, step: "new".into(), event: "done".into(), value: "".into(), by: "".into() },
        ];
        let s = states(&events);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].step, "new");
        assert_eq!(s[0].done, 2);
    }

    #[test]
    fn a_track_reads_its_title_goal_and_parts() {
        let text = "title start\nkind: track\ngoal: stay strong\nnext: evening\ninclude: body, mind\nDay track\ntitle end\nreference start\ntarget: stretch\nreference end\n";
        let track = read_track(text);
        assert_eq!(track.title, "Day track");
        assert_eq!(track.goal, "stay strong");
        assert_eq!(track.next, vec!["evening"]);
        assert_eq!(track.include, vec!["body", "mind"]);
        assert_eq!(track.refs.len(), 1);
    }

    #[test]
    fn days_become_dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20000), (2024, 10, 4));
        assert_eq!(weekday(0), 3); // Thursday, 0 is Monday
    }

    #[test]
    fn history_counts_per_day() {
        let events = vec![
            Event { at: 0, step: "a".into(), event: "done".into(), value: "".into(), by: "".into() },
            Event { at: 10, step: "b".into(), event: "skip".into(), value: "".into(), by: "".into() },
            Event { at: 86400 * 2, step: "a".into(), event: "done".into(), value: "".into(), by: "".into() },
        ];
        assert_eq!(history(&events), vec![(0, 1, 1), (2, 1, 0)]);
    }

    #[test]
    fn a_streak_counts_consecutive_done_days() {
        let day = 86400;
        let events = vec![
            Event { at: day, step: "a".into(), event: "done".into(), value: "".into(), by: "".into() },
            Event { at: day * 2, step: "a".into(), event: "done".into(), value: "".into(), by: "".into() },
            Event { at: day * 3, step: "a".into(), event: "done".into(), value: "".into(), by: "".into() },
        ];
        assert_eq!(streak(&events), 3);
    }

    #[test]
    fn the_walk_points_at_the_first_step_not_done() {
        let steps = vec!["a".to_string(), "b".to_string()];
        let states = states(&[
            Event { at: 1, step: "a".into(), event: "done".into(), value: "".into(), by: "".into() },
        ]);
        assert_eq!(current_step(&steps, &states), Some("b".to_string()));
    }

    #[test]
    fn an_alert_says_due() {
        let refs = references("reference start\ntarget: water\nevery: 1h\nreference end\n");
        let done = states(&[Event { at: 1000, step: "water".into(), event: "done".into(), value: "".into(), by: "".into() }]);
        assert_eq!(alerts(&refs, &done, 1, 1000 + 600), Vec::<String>::new());
        assert_eq!(alerts(&refs, &done, 1, 1000 + 7200), vec!["water: due 60m ago"]);
    }
}
