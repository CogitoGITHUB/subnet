use serde_json::Value;
use std::fs;

pub struct Entry {
    pub kind: String,
    pub depth: u64,
    pub what: String,
    pub why: String,
    pub how: String,
    pub result: String,
    pub ms: u64,
}

pub fn load() -> (String, Vec<Entry>) {
    let dir = crate::pkgs::data_home().join("state/events");
    let name = fs::read_to_string(dir.join("current")).unwrap_or_default();
    let name = name.trim().to_string();
    let text = fs::read_to_string(dir.join(format!("{name}.jsonl")))
        .unwrap_or_default();
    let mut out = Vec::new();
    for line in text.lines() {
        let v: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let s = |k: &str| {
            v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
        };
        let n = |k: &str| {
            v.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0) as u64
        };
        out.push(Entry {
            kind: s("kind"),
            depth: n("depth"),
            what: s("what"),
            why: s("why"),
            how: s("how"),
            result: s("result"),
            ms: n("duration-ms"),
        });
    }
    (name, out)
}

fn title(e: &Entry) -> String {
    let t = if e.what.is_empty() { &e.how } else { &e.what };
    t.replace('\n', " ")
}

pub fn visible(entries: &[Entry]) -> Vec<usize> {
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            e.kind != "WAIT" && e.kind != "WAIT-DONE" && !title(e).is_empty()
        })
        .map(|(i, _)| i)
        .collect()
}

pub fn line(e: &Entry) -> String {
    let pad = "  ".repeat((e.depth as usize).min(3));
    let secs = if e.ms >= 1000 {
        format!("  {}s", e.ms / 1000)
    } else {
        String::new()
    };
    format!("{:<5} {pad}{}{secs}", e.kind, title(e))
}

fn wrap(text: &str, w: usize, max: usize) -> Vec<String> {
    if w == 0 {
        return Vec::new();
    }
    let chars: Vec<char> = text.replace('\n', " ").chars().collect();
    chars
        .chunks(w)
        .take(max)
        .map(|c| c.iter().collect::<String>())
        .collect()
}

pub fn detail(e: &Entry, w: usize) -> Vec<String> {
    let mut out = Vec::new();
    for (k, v) in [("what", &e.what), ("why", &e.why), ("how", &e.how)] {
        if !v.is_empty() {
            out.extend(wrap(&format!("{k:<5} {v}"), w, 3));
        }
    }
    if e.kind == "FAIL" {
        for l in e.result.lines() {
            let t = l.trim();
            let key = t.starts_with("error")
                || t.starts_with("exit-code")
                || t.starts_with("step:")
                || t.starts_with("command:");
            if key {
                out.extend(wrap(t, w, 2));
            }
        }
    }
    out.truncate(10);
    out
}
