//! Multi-cursor state shared by the multi-boxes commands.
//!
//! The Racket module keeps its state in module-level boxes. A box is just a
//! mutable cell, so each one becomes a `Cell` (plain values) or a `RefCell`
//! (values that are borrowed, such as the list of extra cursors and the hooks),
//! all gathered in [`MultiBoxes`]. [`MULTI_BOXES`] is the single instance the
//! commands share, one per thread as in Racket.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// A cursor and, when set, the selection attached to it.
pub type CursorPair = (usize, Option<usize>);

/// The raw text of the multi-cursor view.
pub type RawView = String;

/// Arguments of the lit hook: the text it got, its ranges and the point.
pub struct LitArgs<'a> {
    pub got: &'a str,
    pub ranges: &'a [Range<usize>],
    pub point: usize,
}

/// Arguments of the text hook.
pub struct TextArgs<'a> {
    pub raw: &'a str,
    pub top: usize,
    pub visible: usize,
    pub offset: usize,
    pub left: usize,
    pub width: usize,
    pub layer: usize,
    pub point: usize,
}

/// Hook that highlights the ranges of a multi-cursor edit.
pub type LitHook = Box<dyn FnMut(&LitArgs) -> Vec<Range<usize>>>;

/// Hook that renders the text of a multi-cursor edit.
pub type TextHook = Box<dyn FnMut(&TextArgs) -> String>;

/// Hook run after an edit. It starts unset, as `#f` in Racket.
pub type EditHook = Box<dyn FnMut()>;

/// The module's boxes.
pub struct MultiBoxes {
    /// Extra cursors of the multi-cursor edit.
    pub extra_cursors: RefCell<Vec<CursorPair>>,
    /// Anchor of the main selection, if any.
    pub main_anchor: Cell<Option<usize>>,
    /// Raw view shown while a multi-cursor edit is live, if any.
    pub multi_raw_view: RefCell<Option<RawView>>,
    /// File the multi-cursor state belongs to, if any.
    pub multi_file: RefCell<Option<PathBuf>>,
    /// Hook that highlights the ranges of the multi-cursor edit.
    pub multi_lit_hook: RefCell<LitHook>,
    /// Hook that renders the text of the multi-cursor edit.
    pub multi_text_hook: RefCell<TextHook>,
    /// Hook run after an edit, when set.
    pub multi_edit_hook: RefCell<Option<EditHook>>, // stays in Racket: the edit hook is a Racket procedure whose arguments this file never shows
}

impl MultiBoxes {
    /// The boxes as the Racket module initialises them: empty, with no hooks.
    pub fn new() -> Self {
        Self {
            extra_cursors: RefCell::new(Vec::new()),
            main_anchor: Cell::new(None),
            multi_raw_view: RefCell::new(None),
            multi_file: RefCell::new(None),
            multi_lit_hook: RefCell::new(Box::new(|_args: &LitArgs| Vec::new())),
            multi_text_hook: RefCell::new(Box::new(|_args: &TextArgs| String::new())),
            multi_edit_hook: RefCell::new(None),
        }
    }

    /// `multi-live?`: the boxes belong to the session's file and hold a
    /// multi-cursor edit.
    pub fn multi_live(&self, session_file: Option<&Path>) -> bool {
        self.multi_file.borrow().as_deref() == session_file
            && (!self.extra_cursors.borrow().is_empty()
                || self.main_anchor.get().is_some()
                || self.multi_raw_view.borrow().is_some())
    }

    /// `multi-raw?`: the session's file is the one showing the raw view.
    pub fn multi_raw(&self, session_file: Option<&Path>) -> bool {
        self.multi_raw_view.borrow().is_some()
            && self.multi_file.borrow().as_deref() == session_file
    }

    /// `multi-clear!`: forget the extra cursors, the anchor and the raw view.
    pub fn multi_clear(&self) {
        self.extra_cursors.borrow_mut().clear();
        self.main_anchor.set(None);
        *self.multi_raw_view.borrow_mut() = None;
    }

    /// `multi-drop-selections!`: keep the extra cursors but forget their
    /// selections, the anchor and the raw view.
    pub fn multi_drop_selections(&self) {
        self.main_anchor.set(None);
        for cursor in self.extra_cursors.borrow_mut().iter_mut() {
            cursor.1 = None;
        }
        *self.multi_raw_view.borrow_mut() = None;
    }
}

impl Default for MultiBoxes {
    fn default() -> Self {
        Self::new()
    }
}

thread_local! {
    // The boxes the commands share; the editor runs on one thread, as Racket does.
    pub static MULTI_BOXES: MultiBoxes = MultiBoxes::new();
}
