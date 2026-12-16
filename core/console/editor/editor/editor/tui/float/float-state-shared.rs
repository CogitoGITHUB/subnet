// One job: the pure part of the float state - the presets, the shares, the
// rectangle and the tab text. The Racket side keeps the shared boxes, the
// local date and the files it creates (tui/float/float-state-shared.rkt) and
// asks the hot path for these answers; the two keep the same numbers.

pub const FLOAT_NAMES: &[&str] = &["todo", "journal", "notes"];
pub const FLOAT_PRESET_NAMES: &[&str] = &["small", "medium", "large", "full"];
pub const FLOAT_PRESET_SHARES: &[i64] = &[40, 60, 80, 100];

pub fn next_preset(preset: i64) -> i64 {
    (preset + 1) % FLOAT_PRESET_SHARES.len() as i64
}

pub fn pane_id_of(index: i64) -> i64 {
    -1 - index
}

pub fn next_share(share: i64) -> i64 {
    FLOAT_PRESET_SHARES
        .iter()
        .find(|&&s| s > share)
        .copied()
        .unwrap_or(FLOAT_PRESET_SHARES[0])
}

pub fn grow_share(share: i64) -> i64 {
    (share + 10).min(100)
}

pub fn shrink_share(share: i64) -> i64 {
    (share - 10).max(30)
}

pub fn rect(preset: i64, columns: i64, rows: i64) -> (i64, i64, i64, i64) {
    let share = preset;
    let narrow = columns < 100;
    let width = columns.min(12).max(if share == 100 {
        columns
    } else if narrow {
        columns - 2
    } else {
        columns * share / 100
    });
    let height = rows.min(5).max(rows * share / 100);
    ((columns - width) / 2, (rows - height) / 2, width, height)
}

pub fn tabs_text(active: i64) -> String {
    FLOAT_NAMES
        .iter()
        .enumerate()
        .map(|(i, name)| {
            if i as i64 == active {
                format!("[{name}]")
            } else {
                name.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn two_digits(n: i64) -> String {
    if n < 10 {
        format!("0{n}")
    } else {
        n.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_presets_cycle_and_the_shares_step() {
        assert_eq!(next_preset(3), 0);
        assert_eq!(next_share(40), 60);
        assert_eq!(next_share(100), 40);
        assert_eq!(grow_share(95), 100);
        assert_eq!(shrink_share(35), 30);
    }

    #[test]
    fn the_rect_fills_a_full_preset_and_is_centred() {
        assert_eq!(rect(100, 120, 40), (0, 0, 120, 40));
        let (x, y, w, h) = rect(40, 120, 40);
        assert_eq!((x, y, w, h), (36, 12, 48, 16));
        let (x, _y, w, _h) = rect(40, 80, 40);
        assert_eq!((x, w), (1, 78));
    }

    #[test]
    fn the_tabs_mark_only_the_active_one() {
        assert_eq!(tabs_text(1), "todo [journal] notes");
    }

    #[test]
    fn two_digits_pads_below_ten() {
        assert_eq!(two_digits(3), "03");
        assert_eq!(two_digits(12), "12");
    }
}
