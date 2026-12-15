//! One job: a track file's steps and its links to other tracks, as index
//! records, so the server and every surface read them from the database.

use crate::database_record::Record;
use crate::database_store::Store;
use crate::model_progress::read_track;
use std::path::Path;

const ITEM_KIND: &str = "track-item";
const LINK_KIND: &str = "track-link";
const EVENT_KIND: &str = "progress-event";

fn repeat_text(repeat: &Option<crate::model_progress::Repeat>) -> String {
    use crate::model_progress::Repeat;
    match repeat {
        Some(Repeat::Times(n)) => format!("times {}", n),
        Some(Repeat::Forever) => String::from("forever"),
        Some(Repeat::Spaced) => String::from("spaced"),
        None => String::new(),
    }
}

fn timer_text(timer: &crate::model_progress::Timer) -> String {
    use crate::model_progress::Timer;
    match timer {
        Timer::Countdown(m) => m.to_string(),
        Timer::Countup(m) => format!("countup {}", m),
        Timer::Interval(w, r) => format!("interval {} {}", w, r),
        Timer::Until(at) => format!("until {}", at),
    }
}

/// One record per reference block, in track order.
pub fn track_item_records(source: &str, text: &str) -> Vec<Record> {
    let track = read_track(text);
    let mut out: Vec<Record> = Vec::new();
    for (i, r) in track.refs.iter().enumerate() {
        let key = format!("{}:{}", source, i + 1);
        out.push(
            Record::new(ITEM_KIND, &key, source)
                .with_field("target", &r.target)
                .with_field("line", &r.line.to_string())
                .with_field("level", &r.level.to_string())
                .with_field("every", &r.every)
                .with_field("minutes", &r.minutes.to_string())
                .with_field("note", &r.note)
                .with_field("replaces", &r.replaces)
                .with_field("repeat", &repeat_text(&r.repeat))
                .with_field("until", &r.until.map(|u| u.to_string()).unwrap_or_default())
                .with_field("timer", &r.timer.as_ref().map(timer_text).unwrap_or_default())
                .with_field("after", &r.after.join(","))
                .with_field("order", &(i + 1).to_string()),
        );
    }
    out
}

/// One record per next, include or parallel track.
pub fn track_link_records(source: &str, text: &str) -> Vec<Record> {
    let track = read_track(text);
    let mut out: Vec<Record> = Vec::new();
    let mut add = |relation: &str, target: &str| {
        let key = format!("{}:{}:{}", source, relation, target);
        out.push(
            Record::new(LINK_KIND, &key, source)
                .with_field("relation", relation)
                .with_field("target", target),
        );
    };
    for target in &track.next {
        add("next", target);
    }
    for target in &track.include {
        add("include", target);
    }
    for target in &track.parallel {
        add("parallel", target);
    }
    out
}

pub fn index_tracks(store: &mut Store, source: &str, text: &str) -> Result<(), String> {
    store.replace_source(source, ITEM_KIND, track_item_records(source, text))?;
    store.replace_source(source, LINK_KIND, track_link_records(source, text))
}

/// One record per ledger line, under the track it belongs to.
pub fn progress_event_records(track: &str, text: &str) -> Vec<Record> {
    let mut out: Vec<Record> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if let Some(ev) = crate::model_progress::parse_event(line) {
            let key = format!("{}:{}", track, i + 1);
            out.push(
                Record::new(EVENT_KIND, &key, track)
                    .with_field("track", track)
                    .with_field("step", &ev.step)
                    .with_field("event", &ev.event)
                    .with_field("value", &ev.value)
                    .with_field("at", &ev.at.to_string())
                    .with_field("by", &ev.by),
            );
        }
    }
    out
}

/// Index every progress ledger under root/.runfile/progress, and drop the
/// records of a track whose ledger is gone.
pub fn index_progress(store: &mut Store, root: &Path) -> Result<(), String> {
    let folder = root.join(".runfile").join("progress");
    let mut seen: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&folder) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            let track = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let track = track.strip_suffix(".tsv").unwrap_or(&track).to_string();
            let text = match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(_) => continue,
            };
            seen.push(track.clone());
            store.replace_source(&track, EVENT_KIND, progress_event_records(&track, &text))?;
        }
    }
    let stale: Vec<String> = store
        .of_kind(EVENT_KIND)
        .iter()
        .map(|r| r.source.clone())
        .filter(|s| !seen.contains(s))
        .collect();
    for source in stale {
        store.replace_source(&source, EVENT_KIND, Vec::new())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACK: &str = "title start\ninclude: body.run\nnext: evening.run\nDay\ntitle end\nreference start\ntarget: water\nevery: 1h\nreference end\nreference start\ntarget: push-ups\nlevel: 2\nreplaces: push-ups ten\nreference end\n";

    #[test]
    fn each_reference_is_an_item_in_order() {
        let items = track_item_records("day.run", TRACK);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].field("target"), Some("water"));
        assert_eq!(items[0].field("every"), Some("1h"));
        assert_eq!(items[0].field("order"), Some("1"));
        assert_eq!(items[1].field("level"), Some("2"));
        assert_eq!(items[1].field("replaces"), Some("push-ups ten"));
    }

    #[test]
    fn each_track_link_keeps_its_relation() {
        let links = track_link_records("day.run", TRACK);
        let pairs: Vec<(String, String)> = links
            .iter()
            .map(|r| {
                (
                    r.field("relation").unwrap().to_string(),
                    r.field("target").unwrap().to_string(),
                )
            })
            .collect();
        assert!(pairs.contains(&("include".to_string(), "body.run".to_string())));
        assert!(pairs.contains(&("next".to_string(), "evening.run".to_string())));
    }

    #[test]
    fn a_plain_page_has_no_track_records() {
        let text = "title start\nNote\ntitle end\nparagraph start\nplain\nparagraph end\n";
        assert!(track_item_records("note.run", text).is_empty());
        assert!(track_link_records("note.run", text).is_empty());
    }

    #[test]
    fn a_ledger_line_is_a_progress_event() {
        let records = progress_event_records("day.run", "1700000000\twater\tdone\t\tcli\n1700000100\twater\tlevel\t2\tcli\n");
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].field("step"), Some("water"));
        assert_eq!(records[1].field("value"), Some("2"));
        assert_eq!(records[0].kind, EVENT_KIND);
    }

    #[test]
    fn index_progress_reads_the_ledgers_and_drops_the_gone() {
        let dir = std::env::temp_dir().join(format!("runfile-ledger-{}", std::process::id()));
        let ledger = dir.join(".runfile").join("progress");
        std::fs::create_dir_all(&ledger).unwrap();
        std::fs::write(ledger.join("day.run.tsv"), "1700000000\twater\tdone\t\tcli\n").unwrap();
        let mut store = Store::new();
        index_progress(&mut store, &dir).unwrap();
        assert_eq!(store.of_kind(EVENT_KIND).len(), 1);
        std::fs::remove_file(ledger.join("day.run.tsv")).unwrap();
        index_progress(&mut store, &dir).unwrap();
        assert!(store.of_kind(EVENT_KIND).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
