//! filetypes.rs -- finds and loads every file type in the filetypes/types/ folder.
//! Adding a file type means adding one module to filetypes/types/, with no edit here
//! or in the engine.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Extension of a file type module that lives directly in the types folder.
pub const MODULE_EXTENSION: &str = "rs";

/// Module file that a type subfolder uses to define its type.
pub const TYPE_MODULE: &str = "type.rs";

/// Extension of a contract data file.
pub const CONTRACT_EXTENSION: &str = "contract";

/// The interface every file type module exposes.
pub trait FileType: Send + Sync {
    /// The type's name, used as its key in the loaded table.
    fn name(&self) -> &str;

    /// Section titles this type demands, if it declares any.
    fn sections(&self) -> Option<&[String]> {
        None
    }

    /// A one-line description of what a page of this type holds.
    fn description(&self) -> &str {
        ""
    }

    /// The block names a page of this type may use, or `None` for any block.
    fn allowed_blocks(&self) -> Option<&[String]> {
        None
    }
}

/// The name of a file type.
pub fn file_type_name(file_type: &dyn FileType) -> &str {
    file_type.name()
}

/// A small file type implementation for modules that only need a name and sections.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SimpleFileType {
    pub name: String,
    pub sections: Vec<String>,
}

impl SimpleFileType {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            sections: Vec::new(),
        }
    }

    pub fn with_sections<N, S, I>(name: N, sections: I) -> Self
    where
        N: Into<String>,
        S: Into<String>,
        I: IntoIterator<Item = S>,
    {
        Self {
            name: name.into(),
            sections: sections.into_iter().map(Into::into).collect(),
        }
    }
}

impl FileType for SimpleFileType {
    fn name(&self) -> &str {
        &self.name
    }

    fn sections(&self) -> Option<&[String]> {
        if self.sections.is_empty() {
            None
        } else {
            Some(self.sections.as_slice())
        }
    }
}

struct RegisteredType {
    path: PathBuf,
    file_type: Arc<dyn FileType>,
}

static REGISTRY: OnceLock<Mutex<Vec<RegisteredType>>> = OnceLock::new();

/// Registers the file type a module path provides.
///
/// A translated type module calls this once with the same path that
/// [`entry_module`] reports for it.
pub fn register_type_module(path: impl AsRef<Path>, file_type: Arc<dyn FileType>) {
    let path = simplify_path(&complete_path(path.as_ref()));
    let registry = REGISTRY.get_or_init(|| Mutex::new(Vec::new()));
    let mut entries = registry.lock().expect("file type registry poisoned");

    if let Some(entry) = entries.iter_mut().find(|entry| entry.path == path) {
        entry.file_type = file_type;
    } else {
        entries.push(RegisteredType { path, file_type });
    }
}

static HERE: OnceLock<PathBuf> = OnceLock::new();

/// The folder holding this module.
pub fn here() -> PathBuf {
    HERE.get_or_init(|| {
        let source = Path::new(file!());
        let directory = source.parent().unwrap_or_else(|| Path::new("."));
        simplify_path(&complete_path(directory))
    })
    .clone()
}

/// The folder that holds one module per file type.
pub fn types_dir() -> PathBuf {
    here().join("types")
}

/// The module that defines the type at one entry of the folder.
///
/// A `.rs` file is the type itself, and a subfolder holds it in `type.rs` beside
/// its own modules. Anything else, and any name starting with an underscore, is
/// not a type: the answer is `None`.
pub fn entry_module(entry: &Path) -> Option<PathBuf> {
    let path = types_dir().join(entry);
    let name = entry.to_string_lossy();

    if name.starts_with('_') {
        None
    } else if path.is_dir() {
        let main = path.join(TYPE_MODULE);
        if main.is_file() {
            Some(main)
        } else {
            None
        }
    } else if name.ends_with(&format!(".{MODULE_EXTENSION}")) {
        Some(path)
    } else {
        None
    }
}

/// The block names that make a page a conversation when they open it.
pub const AI_BLOCKS: &[&str] = &["prompt", "answer", "thought", "tool", "permission"];

/// The file type a page reads as, from its own text.
///
/// The `kind:` declaration of the first block wins when it has one, so a page
/// says what it is. Otherwise a page that opens with an AI block is `ai`: a
/// saved conversation needs no declaration to be read as one. `None` when the
/// page does not say, and the default type applies.
pub fn detect_type(text: &str) -> Option<String> {
    let (name, body) = first_block(text)?;
    for line in body {
        if let Some(value) = line.strip_prefix("kind:") {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    if AI_BLOCKS.contains(&name.as_str()) {
        Some("ai".to_string())
    } else {
        None
    }
}

/// The name of the first block of a page and the lines of its body up to its
/// own end line. Blank lines and `#` comments before it are skipped, and the
/// body stops at the first child block, so a `kind:` inside a child is never
/// taken for the page's.
fn first_block(text: &str) -> Option<(String, Vec<&str>)> {
    let mut lines = text.lines();
    let name = loop {
        let line = lines.next()?.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let name = line.strip_suffix(" start")?.trim();
        if name.is_empty() {
            return None;
        }
        break name.to_string();
    };
    let closing = format!("{name} end");
    let mut body = Vec::new();
    for line in lines {
        let line = line.trim();
        if line == closing.as_str() || line.ends_with(" start") {
            break;
        }
        body.push(line);
    }
    Some((name, body))
}

/// Every file type, as a map from its name to its file type.
pub fn load_file_types() -> io::Result<HashMap<String, Arc<dyn FileType>>> {
    let mut file_types = HashMap::new();

    for entry in directory_list(&types_dir(), false)? {
        if let Some(module) = entry_module(&entry) {
            let found = require_type_module(&module)?;
            file_types.insert(file_type_name(found.as_ref()).to_string(), found);
        }
    }

    Ok(file_types)
}

/// One file type by name, or `None` when there is no such type.
pub fn file_type_named(name: &str) -> io::Result<Option<Arc<dyn FileType>>> {
    Ok(load_file_types()?.get(name).cloned())
}

/// The module path of every file type, in folder order.
pub fn type_modules() -> io::Result<Vec<PathBuf>> {
    let mut modules = Vec::new();

    for entry in directory_list(&types_dir(), false)? {
        if let Some(module) = entry_module(&entry) {
            modules.push(module);
        }
    }

    Ok(modules)
}

/// The section titles a file type demands, in order.
///
/// A type declares them through [`FileType::sections`]; a type without that
/// declaration demands none.
pub fn required_sections_of(name: &str) -> io::Result<Vec<String>> {
    for entry in directory_list(&types_dir(), false)? {
        if let Some(module) = entry_module(&entry) {
            let found = require_type_module(&module)?;
            if file_type_name(found.as_ref()) == name {
                return Ok(found
                    .sections()
                    .map(|sections| sections.to_vec())
                    .unwrap_or_default());
            }
        }
    }

    Ok(Vec::new())
}

/// A value read from a contract file.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Number(String),
    String(String),
    Symbol(String),
    Char(char),
    List(Vec<Value>),
    Vector(Vec<Value>),
}

/// Reads the first value in a contract file.
pub fn file_to_value(path: &Path) -> io::Result<Value> {
    let text = fs::read_to_string(path)?;
    let mut reader = Reader::new(&text);
    reader.read_value()
}

/// Finds the `.runfile/<name>` folder at or above `start`.
pub fn contract_folder(start: &Path, name: &str) -> Option<PathBuf> {
    let mut dir = simplify_path(&complete_path(start));

    loop {
        let folder = dir.join(".runfile").join(name);
        if folder.is_dir() {
            return Some(folder);
        }

        match dir.parent() {
            Some(parent) => dir = parent.to_path_buf(),
            None => return None,
        }
    }
}

/// Every contract value in `folder`, in file order.
pub fn contracts_in(folder: &Path) -> io::Result<Vec<Value>> {
    let mut contracts = Vec::new();

    for file in directory_list(folder, true)? {
        if file
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension == CONTRACT_EXTENSION)
        {
            contracts.push(file_to_value(&file)?);
        }
    }

    Ok(contracts)
}

/// The contracts of one file type.
///
/// `from` is the folder to start searching from; when it is `None`, the search
/// starts at this module's folder.
pub fn contracts_of(name: &str, from: Option<&Path>) -> io::Result<Vec<Value>> {
    let folder = match from {
        Some(from) => contract_folder(from, name),
        None => contract_folder(&here(), name),
    };

    match folder {
        Some(folder) => contracts_in(&folder),
        None => Ok(Vec::new()),
    }
}

fn lookup_type_module(path: &Path) -> Option<Arc<dyn FileType>> {
    let registry = REGISTRY.get()?;
    let entries = registry.lock().expect("file type registry poisoned");

    entries
        .iter()
        .find(|entry| entry.path.as_path() == path)
        .map(|entry| Arc::clone(&entry.file_type))
}

fn require_type_module(path: &Path) -> io::Result<Arc<dyn FileType>> {
    lookup_type_module(path).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("no file type registered for module {}", path.display()),
        )
    })
}

fn directory_list(directory: &Path, build: bool) -> io::Result<Vec<PathBuf>> {
    let mut entries = Vec::new();

    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        entries.push(if build {
            entry.path()
        } else {
            PathBuf::from(entry.file_name())
        });
    }

    entries.sort();
    Ok(entries)
}

fn complete_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}

fn simplify_path(path: &Path) -> PathBuf {
    let mut simplified = PathBuf::new();

    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                simplified.pop();
            }
            other => simplified.push(other.as_os_str()),
        }
    }

    simplified
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

struct Reader<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
}

impl<'a> Reader<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            chars: text.chars().peekable(),
        }
    }

    fn read_value(&mut self) -> io::Result<Value> {
        self.skip_space()?;

        let first = self
            .chars
            .next()
            .ok_or_else(|| invalid("unexpected end of file"))?;

        match first {
            '(' => self.read_list(')'),
            '[' => self.read_list(']'),
            '{' => self.read_list('}'),
            ')' | ']' | '}' => Err(invalid("unexpected closing delimiter")),
            '"' => self.read_string(),
            '\'' => {
                let value = self.read_value()?;
                Ok(Value::List(vec![Value::Symbol("quote".into()), value]))
            }
            '`' => {
                let value = self.read_value()?;
                Ok(Value::List(vec![Value::Symbol("quasiquote".into()), value]))
            }
            ',' => {
                let name = if self.chars.peek() == Some(&'@') {
                    self.chars.next();
                    "unquote-splicing"
                } else {
                    "unquote"
                };
                let value = self.read_value()?;
                Ok(Value::List(vec![Value::Symbol(name.into()), value]))
            }
            '#' => self.read_hash(),
            other => self.read_atom(other),
        }
    }

    fn read_list(&mut self, close: char) -> io::Result<Value> {
        let mut items = Vec::new();

        loop {
            self.skip_space()?;

            match self.chars.peek() {
                Some(&c) if c == close => {
                    self.chars.next();
                    break;
                }
                Some(_) => items.push(self.read_value()?),
                None => return Err(invalid("unterminated list")),
            }
        }

        Ok(Value::List(items))
    }

    fn read_string(&mut self) -> io::Result<Value> {
        let mut text = String::new();

        loop {
            match self.chars.next() {
                Some('"') => break,
                Some('\\') => match self.chars.next() {
                    Some('n') => text.push('\n'),
                    Some('t') => text.push('\t'),
                    Some('r') => text.push('\r'),
                    Some('0') => text.push('\0'),
                    Some('\\') => text.push('\\'),
                    Some('"') => text.push('"'),
                    Some(other) => text.push(other),
                    None => return Err(invalid("unterminated string escape")),
                },
                Some(other) => text.push(other),
                None => return Err(invalid("unterminated string")),
            }
        }

        Ok(Value::String(text))
    }

    fn read_hash(&mut self) -> io::Result<Value> {
        match self.chars.peek() {
            Some(&'t') | Some(&'T') => {
                self.chars.next();
                Ok(Value::Bool(true))
            }
            Some(&'f') | Some(&'F') => {
                self.chars.next();
                Ok(Value::Bool(false))
            }
            Some(&'(') => {
                self.chars.next();
                match self.read_list(')')? {
                    Value::List(items) => Ok(Value::Vector(items)),
                    _ => unreachable!(),
                }
            }
            Some(&'\\') => {
                self.chars.next();
                let mut name = String::new();

                while let Some(&c) = self.chars.peek() {
                    if c.is_whitespace()
                        || matches!(
                            c,
                            '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | '`' | ',' | ';'
                        )
                    {
                        break;
                    }
                    name.push(c);
                    self.chars.next();
                }

                let character = match name.as_str() {
                    "space" => ' ',
                    "newline" => '\n',
                    "tab" => '\t',
                    "return" => '\r',
                    "nul" => '\0',
                    _ => name
                        .chars()
                        .next()
                        .ok_or_else(|| invalid("empty character literal"))?,
                };

                Ok(Value::Char(character))
            }
            Some(&';') => {
                self.chars.next();
                let _ = self.read_value()?;
                self.read_value()
            }
            Some(&'|') => {
                self.chars.next();
                self.skip_block_comment()?;
                self.read_value()
            }
            _ => self.read_atom('#'),
        }
    }

    fn read_atom(&mut self, first: char) -> io::Result<Value> {
        let mut atom = String::new();
        atom.push(first);

        while let Some(&c) = self.chars.peek() {
            if c.is_whitespace()
                || matches!(
                    c,
                    '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | '`' | ',' | ';'
                )
            {
                break;
            }
            atom.push(c);
            self.chars.next();
        }

        if atom.parse::<i64>().is_ok() || atom.parse::<f64>().is_ok() {
            Ok(Value::Number(atom))
        } else {
            Ok(Value::Symbol(atom))
        }
    }

    fn skip_space(&mut self) -> io::Result<()> {
        loop {
            while matches!(self.chars.peek(), Some(&c) if c.is_whitespace()) {
                self.chars.next();
            }

            match self.chars.peek() {
                Some(&';') => {
                    while let Some(c) = self.chars.next() {
                        if c == '\n' {
                            break;
                        }
                    }
                }
                Some(&'#') => {
                    let mut lookahead = self.chars.clone();
                    lookahead.next();

                    if lookahead.peek() == Some(&'|') {
                        self.chars.next();
                        self.chars.next();
                        self.skip_block_comment()?;
                    } else {
                        break;
                    }
                }
                _ => break,
            }
        }

        Ok(())
    }

    fn skip_block_comment(&mut self) -> io::Result<()> {
        let mut depth = 1usize;

        while depth > 0 {
            match self.chars.next() {
                Some('#') if self.chars.peek() == Some(&'|') => {
                    self.chars.next();
                    depth += 1;
                }
                Some('|') if self.chars.peek() == Some(&'#') => {
                    self.chars.next();
                    depth -= 1;
                }
                Some(_) => {}
                None => return Err(invalid("unterminated block comment")),
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_opens_with_an_ai_block_is_ai() {
        for name in AI_BLOCKS {
            let page = format!("{name} start\nsome text\n{name} end\n");
            assert_eq!(detect_type(&page), Some("ai".to_string()), "opening with {name}");
        }
    }

    #[test]
    fn a_kind_declaration_wins() {
        let page = "title start\nkind: plan\nA plan\ntitle end\n\nchapter start\nx\nchapter end\n";
        assert_eq!(detect_type(page), Some("plan".to_string()));
    }

    #[test]
    fn a_blank_line_or_comment_before_the_first_block_is_skipped() {
        let page = "\n# a note\n\nprompt start\nhello\nprompt end\n";
        assert_eq!(detect_type(page), Some("ai".to_string()));
    }

    #[test]
    fn a_page_without_a_kind_or_ai_block_is_not_typed() {
        assert_eq!(detect_type("paragraph start\nhello\nparagraph end\n"), None);
        assert_eq!(detect_type(""), None);
        assert_eq!(detect_type("just text"), None);
        assert_eq!(detect_type("prompt without a start line"), None);
    }

    #[test]
    fn a_childs_kind_is_not_the_pages() {
        let page = "title start\nA title\nchapter start\nkind: plan\nchapter end\ntitle end\n";
        assert_eq!(detect_type(page), None);
    }
}
