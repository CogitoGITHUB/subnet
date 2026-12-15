//! One job: the face of the editor, the only writer of the terminal.
//!
//! The meaning side composes a frame as a grid of cells and sends it here as
//! one JSON line on stdin:
//!
//!   {"w":80,"h":24,"cx":10,"cy":4,"shown":true,
//!    "rows":[[[ "text", "1;38;2;255;0;0" ], ...], ...]}
//!
//! Each row is a list of runs; a run is its text and the SGR parameters that
//! style it, in order (the same numbers a terminal would read between ESC [
//! and m). This program turns the runs into ratatui cells and lets ratatui
//! diff them against the previous frame, so nothing here writes cursor moves
//! or decides which cells changed.
//!
//! The meaning side still owns the terminal modes (raw mode, the alternate
//! screen): this program only draws and places the cursor.

use std::io::{self, BufRead};

use ratatui::backend::{Backend, CrosstermBackend};
use ratatui::layout::Position;
use ratatui::style::{Color, Modifier, Style};
use ratatui::Terminal;
use serde_json::Value;

/// One run of a row: its text and the SGR parameters that style it.
struct Run {
    text: String,
    params: String,
}

/// One frame: the grid size, the cursor, and the rows of runs.
struct Frame {
    w: u16,
    h: u16,
    cx: u16,
    cy: u16,
    shown: bool,
    rows: Vec<Vec<Run>>,
}

fn number(v: &Value, key: &str) -> u16 {
    v.get(key).and_then(|n| n.as_u64()).unwrap_or(0) as u16
}

fn parse_frame(v: &Value) -> Option<Frame> {
    let rows = v.get("rows")?.as_array()?;
    let mut out: Vec<Vec<Run>> = Vec::with_capacity(rows.len());
    for row in rows {
        let mut runs: Vec<Run> = Vec::new();
        for run in row.as_array()? {
            let parts = run.as_array()?;
            let text = parts.first()?.as_str()?.to_string();
            let params = parts
                .get(1)
                .and_then(|p| p.as_str())
                .unwrap_or("")
                .to_string();
            runs.push(Run { text, params });
        }
        out.push(runs);
    }
    Some(Frame {
        w: number(&v, "w"),
        h: number(&v, "h"),
        cx: number(&v, "cx"),
        cy: number(&v, "cy"),        shown: v.get("shown").and_then(|b| b.as_bool()).unwrap_or(false),
        rows: out,
    })
}

/// One ANSI colour number (30..=37, 90..=97 and their background) as a colour.
fn ansi_colour(n: u8, bright: bool) -> Color {
    match (n, bright) {
        (0, false) => Color::Black,
        (1, false) => Color::Red,
        (2, false) => Color::Green,
        (3, false) => Color::Yellow,
        (4, false) => Color::Blue,
        (5, false) => Color::Magenta,
        (6, false) => Color::Cyan,
        (7, false) => Color::Gray,
        (0, true) => Color::DarkGray,
        (1, true) => Color::LightRed,
        (2, true) => Color::LightGreen,
        (3, true) => Color::LightYellow,
        (4, true) => Color::LightBlue,
        (5, true) => Color::LightMagenta,
        (6, true) => Color::LightCyan,
        (7, true) => Color::White,
        _ => Color::Reset,
    }
}

/// Apply SGR parameters in order, the way a terminal would.
fn parse_sgr(params: &str) -> Style {
    let nums: Vec<i64> = params
        .split(';')
        .map(|p| if p.is_empty() { 0 } else { p.parse().unwrap_or(0) })
        .collect();
    let mut fg: Option<Color> = None;
    let mut bg: Option<Color> = None;
    let mut mods = Modifier::empty();
    let mut i = 0;
    while i < nums.len() {
        let n = nums[i];
        match n {
            0 => {
                fg = None;
                bg = None;
                mods = Modifier::empty();
            }
            1 => mods.insert(Modifier::BOLD),
            2 => mods.insert(Modifier::DIM),
            3 => mods.insert(Modifier::ITALIC),
            4 => mods.insert(Modifier::UNDERLINED),
            5 => mods.insert(Modifier::SLOW_BLINK),
            7 => mods.insert(Modifier::REVERSED),
            8 => mods.insert(Modifier::HIDDEN),
            9 => mods.insert(Modifier::CROSSED_OUT),
            22 => mods.remove(Modifier::BOLD | Modifier::DIM),
            23 => mods.remove(Modifier::ITALIC),
            24 => mods.remove(Modifier::UNDERLINED),
            25 => mods.remove(Modifier::SLOW_BLINK),
            27 => mods.remove(Modifier::REVERSED),
            28 => mods.remove(Modifier::HIDDEN),
            29 => mods.remove(Modifier::CROSSED_OUT),
            30..=37 => fg = Some(ansi_colour((n - 30) as u8, false)),
            39 => fg = None,
            40..=47 => bg = Some(ansi_colour((n - 40) as u8, false)),
            49 => bg = None,
            90..=97 => fg = Some(ansi_colour((n - 90) as u8, true)),
            100..=107 => bg = Some(ansi_colour((n - 100) as u8, true)),
            38 | 48 => {
                let foreground = n == 38;
                let kind = nums.get(i + 1).copied();
                if kind == Some(2) && i + 4 < nums.len() {
                    let c = Color::Rgb(
                        nums[i + 2] as u8,
                        nums[i + 3] as u8,
                        nums[i + 4] as u8,
                    );
                    if foreground { fg = Some(c) } else { bg = Some(c) }
                    i += 4;
                } else if kind == Some(5) && i + 2 < nums.len() {
                    let c = Color::Indexed(nums[i + 2] as u8);
                    if foreground { fg = Some(c) } else { bg = Some(c) }
                    i += 2;
                }
            }
            _ => {}
        }
        i += 1;
    }
    Style {
        fg,
        bg,
        underline_color: None,
        add_modifier: mods,
        sub_modifier: Modifier::empty(),
    }
}

/// Draw one frame into the buffer of a terminal, then let ratatui write the
/// cells that changed and place the cursor.
fn draw_frame<B: Backend>(terminal: &mut Terminal<B>, frame: &Frame) -> Result<(), B::Error> {
    terminal.draw(|f| {
        let area = f.area();
        let width = area.width.min(frame.w.max(1));
        let buf = f.buffer_mut();
        for (y, runs) in frame.rows.iter().enumerate() {
            if y as u16 >= area.height || y as u16 >= frame.h.max(1) {
                break;
            }
            let mut x = 0u16;
            for run in runs {
                if x >= width {
                    break;
                }
                let style = parse_sgr(&run.params);
                let room = (width - x) as usize;
                let (next, _) = buf.set_stringn(x, y as u16, &run.text, room, style);
                x = next;
            }
        }
        if frame.shown {
            f.set_cursor_position(Position::new(frame.cx, frame.cy));
        }
    })?;
    Ok(())
}

/// One line from the meaning side: a frame to draw, or a reset after
/// something else wrote the screen (a picker, a shell command).
fn main() -> io::Result<()> {
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    let input: Box<dyn BufRead + Send> = match std::env::args().nth(1) {
        Some(path) => Box::new(io::BufReader::new(std::fs::File::open(path)?)),
        None => Box::new(io::BufReader::new(io::stdin())),
    };
    // Read ahead on a thread and draw only the latest message: when keys come
    // in a burst, the screen catches up instead of replaying every frame.
    let (send, receive) = std::sync::mpsc::channel::<Msg>();
    std::thread::spawn(move || {
        for line in input.lines().map_while(Result::ok) {
            if line.trim().is_empty() {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let msg = if v.get("reset").and_then(|b| b.as_bool()).unwrap_or(false) {
                Msg::Reset
            } else if let Some(frame) = parse_frame(&v) {
                Msg::Frame(frame)
            } else {
                continue;
            };
            if send.send(msg).is_err() {
                break;
            }
        }
    });
    while let Ok(first) = receive.recv() {
        let mut latest = first;
        while let Ok(next) = receive.try_recv() {
            latest = next;
        }
        match latest {
            Msg::Frame(frame) => draw_frame(&mut terminal, &frame)?,
            Msg::Reset => terminal.clear()?,
        }
    }
    terminal.show_cursor()?;
    Ok(())
}

/// One message from the meaning side.
enum Msg {
    Frame(Frame),
    Reset,
}
#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;

    fn draw(line: &str, w: u16, h: u16) -> Terminal<TestBackend> {
        let frame = parse_frame(&serde_json::from_str(line).unwrap()).expect("the frame parses");
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        draw_frame(&mut terminal, &frame).unwrap();
        terminal
    }

    #[test]
    fn a_frame_becomes_cells_with_their_styles() {
        let terminal = draw(
            r#"{"w":10,"h":2,"cx":3,"cy":1,"shown":true,"rows":[[["hi","1;31"],["!",""]],[]]}"#,
            10,
            2,
        );
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "h");
        assert_eq!(buffer[(0, 0)].style().fg, Some(Color::Red));
        assert_eq!(buffer[(0, 0)].style().add_modifier, Modifier::BOLD);
        assert_eq!(buffer[(2, 0)].symbol(), "!");
        // A cell keeps the terminal default as Reset, not as no colour.
        assert_eq!(buffer[(2, 0)].style().fg, Some(Color::Reset));
    }

    #[test]
    fn a_reset_clears_the_style_before_it() {
        let style = parse_sgr("1;38;2;220;40;40;0;32");
        assert_eq!(style.add_modifier, Modifier::empty());
        assert_eq!(style.fg, Some(Color::Green));
    }

    #[test]
    fn an_indexed_and_a_rgb_colour() {
        assert_eq!(parse_sgr("48;5;12").bg, Some(Color::Indexed(12)));
        assert_eq!(
            parse_sgr("38;2;1;2;3").fg,
            Some(Color::Rgb(1, 2, 3))
        );
    }

    #[test]
    fn a_wide_char_takes_two_cells() {
        let terminal = draw(
            r#"{"w":6,"h":1,"cx":0,"cy":0,"shown":false,"rows":[[["日x",""]]]}"#,
            6,
            1,
        );
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "日");
        assert_eq!(buffer[(2, 0)].symbol(), "x");
    }

    #[test]
    fn a_reset_forgets_the_cells_before_it() {
        let mut terminal = Terminal::new(TestBackend::new(6, 1)).unwrap();
        let frame = parse_frame(
            &serde_json::from_str(
                r#"{"w":6,"h":1,"cx":0,"cy":0,"shown":false,"rows":[[["abc",""]]]}"#,
            )
            .unwrap(),
        )
        .unwrap();
        draw_frame(&mut terminal, &frame).unwrap();
        assert_eq!(terminal.backend().buffer()[(0, 0)].symbol(), "a");
        terminal.clear().unwrap();
        assert_eq!(terminal.backend().buffer()[(0, 0)].symbol(), " ");
    }
}
