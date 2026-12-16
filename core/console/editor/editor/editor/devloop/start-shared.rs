//! Rust translation of `start-shared.rkt`.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Instant;

// Rust counterparts of the Racket modules required by `start-shared.rkt`.
use crate::machine::directories_shared::state_dir;
use crate::narration::print_console_shared::print_line;

/// The instant at which this module was initialized.
pub static STARTED_AT: LazyLock<Instant> = LazyLock::new(Instant::now);

/// Path to the baked keymap module.
pub static BAKED_FILE: LazyLock<PathBuf> =
    LazyLock::new(|| state_dir().join("baked").join("keymaps.rkt"));

/// Milliseconds elapsed since [`STARTED_AT`], rounded like Racket's `round`.
pub fn start_ms() -> u128 {
    (STARTED_AT.elapsed().as_secs_f64() * 1000.0).round() as u128
}

/// The configured mode: `"baked"` only when `CONSOLE_EDITOR_MODE` says so.
pub fn mode() -> &'static str {
    match env::var("CONSOLE_EDITOR_MODE") {
        Ok(value) if value == "baked" => "baked",
        _ => "work",
    }
}

/// A datum read from the baked keymap module.
///
/// This is the Rust counterpart of the s-expression values `dynamic-require`
/// would hand back from `BAKED_FILE`: a small, self-contained reader turns the
/// module's text into these data, and `baked-tables` picks the definition out.
#[derive(Debug, Clone, PartialEq)]
pub enum Sexp {
    /// A parenthesized form, possibly empty.
    List(Vec<Sexp>),
    /// A symbol or other bare token.
    Symbol(String),
    /// A double-quoted string.
    Str(String),
    /// An integer or real literal.
    Number(f64),
    /// `#t` or `#f`.
    Bool(bool),
}

/// The baked keymap tables, when they can be loaded.
///
/// The Racket version `dynamic-require`d the baked module; here the module
/// text is read and parsed with [`Sexp`], then the value bound to
/// `baked-tables` is returned. Any read or parse failure yields `None`, like
/// the `exn:fail?` handler that returned `#f`.
pub fn baked_tables() -> Option<Sexp> {
    if !BAKED_FILE.exists() {
        return None;
    }

    let text = fs::read_to_string(&*BAKED_FILE).ok()?;
    let forms = parse_forms(&text).ok()?;
    find_definition(&forms, "baked-tables").cloned()
}

/// A description of where the current configuration comes from.
pub fn config_source() -> String {
    if mode() == "baked" {
        BAKED_FILE.to_string_lossy().into_owned()
    } else {
        "the source tree".to_owned()
    }
}

/// Print the startup line for the current mode and configuration source.
pub fn print_start() {
    print_line(&format!(
        "started in {} ms, {} mode, the config from {}",
        start_ms(),
        mode(),
        config_source()
    ));
}

/// Find the value of `(define <name> <value>)` among top-level forms.
fn find_definition<'a>(forms: &'a [Sexp], name: &str) -> Option<&'a Sexp> {
    forms.iter().find_map(|form| match form {
        Sexp::List(items)
            if items.len() >= 3 && is_symbol(&items[0], "define") && is_symbol(&items[1], name) =>
        {
            Some(&items[2])
        }
        _ => None,
    })
}

fn is_symbol(value: &Sexp, name: &str) -> bool {
    matches!(value, Sexp::Symbol(symbol) if symbol == name)
}

/// Parse every top-level datum in `text`.
fn parse_forms(text: &str) -> Result<Vec<Sexp>, String> {
    let mut parser = Parser { text, pos: 0 };
    let mut forms = Vec::new();
    parser.skip_ignored();
    while parser.pos < text.len() {
        forms.push(parser.parse_form()?);
        parser.skip_ignored();
    }
    Ok(forms)
}

/// A minimal s-expression reader: lists, symbols, strings, numbers and
/// booleans, with line comments and nested block comments skipped.
struct Parser<'a> {
    text: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let next = self.peek()?;
        self.pos += next.len_utf8();
        Some(next)
    }

    fn skip_ignored(&mut self) {
        loop {
            match self.peek() {
                Some(next) if next.is_whitespace() => {
                    self.bump();
                }
                Some(';') => {
                    while let Some(next) = self.bump() {
                        if next == '\n' {
                            break;
                        }
                    }
                }
                Some('#') if self.rest().starts_with("#|") => {
                    self.pos += 2;
                    let mut depth = 1usize;
                    while depth > 0 {
                        if self.rest().starts_with("#|") {
                            self.pos += 2;
                            depth += 1;
                        } else if self.rest().starts_with("|#") {
                            self.pos += 2;
                            depth -= 1;
                        } else if self.bump().is_none() {
                            return;
                        }
                    }
                }
                _ => return,
            }
        }
    }

    fn parse_form(&mut self) -> Result<Sexp, String> {
        match self.peek() {
            Some('(') => {
                self.bump();
                let mut items = Vec::new();
                loop {
                    self.skip_ignored();
                    match self.peek() {
                        Some(')') => {
                            self.bump();
                            return Ok(Sexp::List(items));
                        }
                        None => return Err("unclosed list".to_owned()),
                        _ => items.push(self.parse_form()?),
                    }
                }
            }
            Some(')') => Err("unexpected `)`".to_owned()),
            Some('"') => self.parse_string(),
            Some('\'') => {
                self.bump();
                Ok(Sexp::List(vec![
                    Sexp::Symbol("quote".to_owned()),
                    self.parse_form()?,
                ]))
            }
            Some(_) => Ok(atom(self.parse_atom())),
            None => Err("unexpected end of input".to_owned()),
        }
    }

    fn parse_string(&mut self) -> Result<Sexp, String> {
        self.bump();
        let mut value = String::new();
        loop {
            match self.bump() {
                Some('"') => return Ok(Sexp::Str(value)),
                Some('\\') => match self.bump() {
                    Some('n') => value.push('\n'),
                    Some('t') => value.push('\t'),
                    Some('r') => value.push('\r'),
                    Some(other) => value.push(other),
                    None => return Err("unclosed string".to_owned()),
                },
                Some(other) => value.push(other),
                None => return Err("unclosed string".to_owned()),
            }
        }
    }

    fn parse_atom(&mut self) -> String {
        let mut atom = String::new();
        while let Some(next) = self.peek() {
            if next.is_whitespace() || matches!(next, '(' | ')' | '"' | '\'' | ';') {
                break;
            }
            atom.push(next);
            self.bump();
        }
        atom
    }
}

fn atom(token: String) -> Sexp {
    match token.as_str() {
        "#t" | "#true" => Sexp::Bool(true),
        "#f" | "#false" => Sexp::Bool(false),
        _ => match token.parse::<f64>() {
            Ok(number) => Sexp::Number(number),
            Err(_) => Sexp::Symbol(token),
        },
    }
}
