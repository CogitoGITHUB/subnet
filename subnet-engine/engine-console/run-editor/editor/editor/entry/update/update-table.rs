// One job: the update table's text. The Racket side captures the shell, reads
// the terminal width and the timings log (entry/update/update-table.rkt); this
// side wraps, fits and draws the table. The two keep the same lines, counted
// in characters.

/// The text cut every w characters.
pub fn wrap_line(s: &str, w: i64) -> Vec<String> {
    if w < 1 {
        return vec![s.to_string()];
    }
    let w = w as usize;
    let mut rest: Vec<char> = s.chars().collect();
    let mut out: Vec<String> = Vec::new();
    loop {
        if rest.len() <= w {
            out.push(rest.iter().collect());
            return out;
        }
        out.push(rest[..w].iter().collect());
        rest = rest[w..].to_vec();
    }
}

/// The text cut to w with an ellipsis, or padded to w.
pub fn fit(s: &str, w: i64) -> String {
    let len = s.chars().count() as i64;
    if len > w {
        let keep = (w - 1).max(0) as usize;
        let mut cut: String = s.chars().take(keep).collect();
        cut.push('…');
        cut
    } else {
        format!("{s}{}", " ".repeat((w - len).max(0) as usize))
    }
}

/// The text cut to w, padded on the left.
pub fn fit_right(s: &str, w: i64) -> String {
    let t: String = s.chars().take(w.max(0) as usize).collect();
    let len = t.chars().count() as i64;
    format!("{}{t}", " ".repeat((w - len).max(0) as usize))
}

/// The name padded to 24, with at least one space.
pub fn pad(s: &str) -> String {
    format!(
        "{s}{}",
        " ".repeat((24 - s.chars().count() as i64).max(1) as usize)
    )
}

/// One row of the table.
pub fn row_line(name: &str, status: &str, secs: &str, prev: &str, name_width: i64) -> String {
    format!(
        "│ {} │ {} │ {} │ {} │",
        fit(name, name_width),
        fit(status, 4),
        fit_right(secs, 7),
        fit_right(prev, 7)
    )
}

/// A border, with the column joins or a plain bar.
pub fn border(left: &str, mid: &str, right: &str, cols: bool, name_width: i64) -> String {
    let w = name_width;
    let bar = |n: i64| "─".repeat(n.max(0) as usize);
    let middle = if cols {
        format!(
            "{}{}{}{}{}{}{}",
            bar(w + 2),
            mid,
            bar(6),
            mid,
            bar(9),
            mid,
            bar(9)
        )
    } else {
        bar(w + 2 + 1 + 6 + 1 + 9 + 1 + 9)
    };
    format!("{left}{middle}{right}")
}

/// The table around the details: rows that start with │ are column rows, the
/// others are wrapped text rows, and the borders follow the state.
pub fn table_lines(details: &[String], name_width: i64) -> Vec<String> {
    let inner = name_width + 27;
    let mut out: Vec<String> = Vec::new();
    let mut state = "none";
    for d in details {
        if d.starts_with('│') {
            if state == "none" {
                out.push(border("╭", "┬", "╮", true, name_width));
                out.push(row_line("step", "stat", "secs", "prev", name_width));
                out.push(border("├", "┼", "┤", true, name_width));
            } else if state == "text" {
                out.push(border("├", "┬", "┤", true, name_width));
            }
            out.push(d.clone());
            state = "cols";
        } else {
            if state == "none" {
                out.push(border("╭", "─", "╮", false, name_width));
            } else if state == "cols" {
                out.push(border("├", "┴", "┤", true, name_width));
            }
            for l in wrap_line(d, inner) {
                out.push(format!("│ {} │", fit(&l, inner)));
            }
            state = "text";
        }
    }
    if state == "cols" {
        out.push(border("╰", "┴", "╯", true, name_width));
    } else if state == "text" {
        out.push(border("╰", "─", "╯", false, name_width));
    }
    out
}
