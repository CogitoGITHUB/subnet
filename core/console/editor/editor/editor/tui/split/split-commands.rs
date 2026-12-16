//! Pane commands: split, focus, close, swap, resize, flip, turn and equalise
//! the panes of the editor's split view.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// The answer of a command: whether it handled the command, and the message
/// shown for it.
pub type Reply = (bool, String);

/// A command handler, taking the session and the words typed after the
/// command's name.
pub type Command = fn(&mut Session, &[String]) -> Reply;

/// The parts of a session a pane command acts on.
#[derive(Debug, Default)]
pub struct Session {
    file: PathBuf,
    layer: Option<String>,
}

impl Session {
    /// A session editing `file`.
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self {
            file: file.into(),
            layer: None,
        }
    }

    /// The file the session is editing.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The layer that currently has the keyboard.
    pub fn layer(&self) -> Option<&str> {
        self.layer.as_deref()
    }

    /// Gives the keyboard to `layer`.
    pub fn set_layer(&mut self, layer: &str) {
        self.layer = Some(layer.to_owned());
    }
}

/// The tab state shared by the editor's commands.
#[derive(Debug, Default)]
pub struct Tabs {
    current: Option<PathBuf>,
    switch: Option<PathBuf>,
}

impl Tabs {
    /// Shows `file` now and makes it the tab to switch to.
    pub fn show(&mut self, file: PathBuf) {
        self.switch = Some(file.clone());
        self.current = Some(file);
    }

    /// The tab shown now.
    pub fn current(&self) -> Option<&Path> {
        self.current.as_deref()
    }

    /// The tab to switch to next.
    pub fn switch(&self) -> Option<&Path> {
        self.switch.as_deref()
    }
}

fn tabs() -> MutexGuard<'static, Tabs> {
    static TABS: OnceLock<Mutex<Tabs>> = OnceLock::new();
    TABS.get_or_init(|| Mutex::new(Tabs::default()))
        .lock()
        .expect("the tab state is never poisoned")
}

/// A direction for splitting, focusing or moving a pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    /// The axis the direction runs along.
    fn axis(self) -> Axis {
        match self {
            Direction::Left | Direction::Right => Axis::Horizontal,
            Direction::Up | Direction::Down => Axis::Vertical,
        }
    }

    /// Whether the second side of a split lies towards this direction.
    fn towards_second(self) -> bool {
        matches!(self, Direction::Right | Direction::Down)
    }
}

/// The axis a split lays its children out on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    /// Side by side.
    Horizontal,
    /// Stacked.
    Vertical,
}

/// Which side of a split a pane is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    First,
    Second,
}

impl Side {
    fn opposite(self) -> Self {
        match self {
            Side::First => Side::Second,
            Side::Second => Side::First,
        }
    }
}

/// One pane of the split view.
#[derive(Debug, Clone, Default)]
struct Pane {
    file: Option<PathBuf>,
}

/// A node of the split tree: a pane, or a split with two children.
#[derive(Debug, Clone)]
enum Node {
    Leaf(Pane),
    Split {
        axis: Axis,
        ratio: f32,
        first: Box<Node>,
        second: Box<Node>,
    },
}

/// The split view's tree and the path to the focused pane.
#[derive(Debug, Clone)]
pub struct SplitState {
    root: Node,
    focus: Vec<Side>,
}

impl Default for SplitState {
    fn default() -> Self {
        Self::new()
    }
}

impl SplitState {
    /// A split view with a single, empty pane.
    pub fn new() -> Self {
        Self {
            root: Node::Leaf(Pane::default()),
            focus: Vec::new(),
        }
    }

    /// The file of the focused pane, if it shows one.
    pub fn focused_file(&self) -> Option<PathBuf> {
        match node_at(&self.root, &self.focus) {
            Node::Leaf(pane) => pane.file.clone(),
            Node::Split { .. } => None,
        }
    }

    /// Splits the focused pane and focuses the new one.
    pub fn split(&mut self, direction: Direction) -> bool {
        let existing = match node_at_mut(&mut self.root, &self.focus) {
            Node::Leaf(pane) => pane.clone(),
            Node::Split { .. } => return false,
        };
        let fresh = existing.clone();
        let (first, second) = if direction.towards_second() {
            (existing, fresh)
        } else {
            (fresh, existing)
        };
        *node_at_mut(&mut self.root, &self.focus) = Node::Split {
            axis: direction.axis(),
            ratio: 0.5,
            first: Box::new(Node::Leaf(first)),
            second: Box::new(Node::Leaf(second)),
        };
        self.focus.push(if direction.towards_second() {
            Side::Second
        } else {
            Side::First
        });
        true
    }

    /// Closes the focused pane and focuses its neighbour; the last pane
    /// always stays.
    pub fn close(&mut self) -> bool {
        let Some((&side, parent_path)) = self.focus.split_last() else {
            return false;
        };
        let parent_path = parent_path.to_vec();

        let sibling = match node_at_mut(&mut self.root, &parent_path) {
            Node::Split { first, second, .. } => match side {
                Side::First => std::mem::replace(second, Box::new(Node::Leaf(Pane::default()))),
                Side::Second => std::mem::replace(first, Box::new(Node::Leaf(Pane::default()))),
            },
            Node::Leaf(_) => return false,
        };

        let tail = match side {
            Side::First => first_leaf_path(&sibling),
            Side::Second => last_leaf_path(&sibling),
        };
        *node_at_mut(&mut self.root, &parent_path) = *sibling;

        let mut focus = parent_path;
        focus.extend(tail);
        self.focus = focus;
        true
    }

    /// Focuses the neighbouring pane in `direction`.
    pub fn focus(&mut self, direction: Direction) -> bool {
        match self.neighbor(direction) {
            Some(path) => {
                self.focus = path;
                true
            }
            None => false,
        }
    }

    /// Moves the focused pane in `direction`, focusing it where it lands.
    pub fn swap(&mut self, direction: Direction) -> bool {
        let Some(target) = self.neighbor(direction) else {
            return false;
        };
        let origin = self.focus.clone();
        swap_panes(&mut self.root, &origin, &target);
        self.focus = target;
        true
    }

    /// Resizes the nearest split along `dimension` by `delta` percent.
    pub fn resize(&mut self, dimension: &str, delta: i32) -> bool {
        let axis = match dimension {
            "width" => Axis::Horizontal,
            "height" => Axis::Vertical,
            _ => return false,
        };
        let delta = delta as f32 / 100.0;
        for depth in (0..self.focus.len()).rev() {
            let node = node_at_mut(&mut self.root, &self.focus[..depth]);
            if let Node::Split {
                axis: split_axis,
                ratio,
                ..
            } = node
            {
                if *split_axis == axis {
                    let resized = (*ratio + delta).clamp(0.1, 0.9);
                    if (resized - *ratio).abs() < f32::EPSILON {
                        return false;
                    }
                    *ratio = resized;
                    return true;
                }
            }
        }
        false
    }

    /// Mirrors the panes left to right.
    pub fn flip(&mut self) -> bool {
        let mut axes = Vec::with_capacity(self.focus.len());
        let mut node = &self.root;
        for side in &self.focus {
            let Node::Split {
                axis, first, second, ..
            } = node
            else {
                break;
            };
            axes.push(*axis);
            node = match side {
                Side::First => first.as_ref(),
                Side::Second => second.as_ref(),
            };
        }

        fn mirror(node: &mut Node) {
            match node {
                Node::Leaf(_) => {}
                Node::Split {
                    axis, first, second, ..
                } => {
                    if *axis == Axis::Horizontal {
                        std::mem::swap(&mut **first, &mut **second);
                    }
                    mirror(&mut *first);
                    mirror(&mut *second);
                }
            }
        }

        mirror(&mut self.root);
        for (side, axis) in self.focus.iter_mut().zip(axes) {
            if axis == Axis::Horizontal {
                *side = (*side).opposite();
            }
        }
        true
    }

    /// Turns every split a quarter turn.
    pub fn turn(&mut self) -> bool {
        fn rotate(node: &mut Node) {
            if let Node::Split {
                axis, first, second, ..
            } = node
            {
                *axis = match *axis {
                    Axis::Horizontal => Axis::Vertical,
                    Axis::Vertical => Axis::Horizontal,
                };
                rotate(first);
                rotate(second);
            }
        }

        rotate(&mut self.root);
        true
    }

    /// Makes every split give its children equal room.
    pub fn equalise(&mut self) -> bool {
        fn equalise(node: &mut Node) {
            if let Node::Split {
                ratio, first, second, ..
            } = node
            {
                *ratio = 0.5;
                equalise(first);
                equalise(second);
            }
        }

        equalise(&mut self.root);
        true
    }

    /// The path of the pane next to the focused one in `direction`.
    fn neighbor(&self, direction: Direction) -> Option<Vec<Side>> {
        for depth in (0..self.focus.len()).rev() {
            let ancestor = node_at(&self.root, &self.focus[..depth]);
            let Node::Split { axis, .. } = ancestor else {
                continue;
            };
            let side = self.focus[depth];
            let matching = match direction {
                Direction::Left => *axis == Axis::Horizontal && side == Side::Second,
                Direction::Right => *axis == Axis::Horizontal && side == Side::First,
                Direction::Up => *axis == Axis::Vertical && side == Side::Second,
                Direction::Down => *axis == Axis::Vertical && side == Side::First,
            };
            if !matching {
                continue;
            }

            let mut path = self.focus[..depth].to_vec();
            path.push(if direction.towards_second() {
                Side::Second
            } else {
                Side::First
            });
            let subtree = node_at(&self.root, &path);
            path.extend(if direction.towards_second() {
                first_leaf_path(subtree)
            } else {
                last_leaf_path(subtree)
            });
            return Some(path);
        }
        None
    }
}

fn split_focus() -> MutexGuard<'static, SplitState> {
    static SPLIT_FOCUS: OnceLock<Mutex<SplitState>> = OnceLock::new();
    SPLIT_FOCUS
        .get_or_init(|| Mutex::new(SplitState::new()))
        .lock()
        .expect("the split state is never poisoned")
}

/// The node at `path`, or the deepest node the path reaches.
fn node_at<'a>(mut node: &'a Node, path: &[Side]) -> &'a Node {
    for side in path {
        node = match node {
            Node::Split { first, second, .. } => match side {
                Side::First => first.as_ref(),
                Side::Second => second.as_ref(),
            },
            Node::Leaf(_) => return node,
        };
    }
    node
}

/// The node at `path`; the path must not run past a pane.
fn node_at_mut<'a>(node: &'a mut Node, path: &[Side]) -> &'a mut Node {
    match path.split_first() {
        None => node,
        Some((side, rest)) => match node {
            Node::Split { first, second, .. } => match side {
                Side::First => node_at_mut(first, rest),
                Side::Second => node_at_mut(second, rest),
            },
            Node::Leaf(_) => unreachable!("a split path never runs past a pane"),
        },
    }
}

/// The pane at `path`.
fn leaf_at_mut<'a>(node: &'a mut Node, path: &[Side]) -> &'a mut Pane {
    match node_at_mut(node, path) {
        Node::Leaf(pane) => pane,
        Node::Split { .. } => unreachable!("a focus path always ends in a pane"),
    }
}

/// The path of the first pane under `node`.
fn first_leaf_path(node: &Node) -> Vec<Side> {
    match node {
        Node::Leaf(_) => Vec::new(),
        Node::Split { first, .. } => {
            let mut path = vec![Side::First];
            path.extend(first_leaf_path(first));
            path
        }
    }
}

/// The path of the last pane under `node`.
fn last_leaf_path(node: &Node) -> Vec<Side> {
    match node {
        Node::Leaf(_) => Vec::new(),
        Node::Split { second, .. } => {
            let mut path = vec![Side::Second];
            path.extend(last_leaf_path(second));
            path
        }
    }
}

/// Swaps the panes at `a` and `b`.
fn swap_panes(root: &mut Node, a: &[Side], b: &[Side]) {
    let from_a = std::mem::take(leaf_at_mut(root, a));
    let from_b = std::mem::replace(leaf_at_mut(root, b), from_a);
    *leaf_at_mut(root, a) = from_b;
}

/// `path` made absolute against the current directory.
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The answer for a command that may need to move to the focused pane's file.
pub fn pane_focus_answer(session: &Session, done: bool, message: &str, refusal: &str) -> Reply {
    let file = split_focus().focused_file();
    let here = absolute(session.file());
    if !done {
        return (true, refusal.to_owned());
    }
    match file {
        Some(file) if file != here => {
            tabs().show(file);
            (false, String::new())
        }
        _ => (true, message.to_owned()),
    }
}

/// The answer for a command that only reports whether it worked.
pub fn pane_answer(done: bool, message: &str, refusal: &str) -> Reply {
    let message = if done { message } else { refusal };
    (true, message.to_owned())
}

pub fn command_pane_mode(session: &mut Session, _words: &[String]) -> Reply {
    session.set_layer("pane");
    (true, "layer: pane".to_owned())
}

pub fn command_pane_split_right(_session: &mut Session, _words: &[String]) -> Reply {
    split_focus().split(Direction::Right);
    (true, "pane split right".to_owned())
}

pub fn command_pane_split_down(_session: &mut Session, _words: &[String]) -> Reply {
    split_focus().split(Direction::Down);
    (true, "pane split down".to_owned())
}

pub fn command_pane_close(session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().close();
    pane_focus_answer(session, done, "pane closed", "the last pane stays")
}

pub fn command_pane_focus_left(session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().focus(Direction::Left);
    pane_focus_answer(session, done, "pane left", "no pane on the left")
}

pub fn command_pane_focus_right(session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().focus(Direction::Right);
    pane_focus_answer(session, done, "pane right", "no pane on the right")
}

pub fn command_pane_focus_up(session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().focus(Direction::Up);
    pane_focus_answer(session, done, "pane up", "no pane above")
}

pub fn command_pane_focus_down(session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().focus(Direction::Down);
    pane_focus_answer(session, done, "pane down", "no pane below")
}

pub fn command_pane_swap_left(_session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().swap(Direction::Left);
    pane_answer(done, "pane moved left", "no pane on the left")
}

pub fn command_pane_swap_right(_session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().swap(Direction::Right);
    pane_answer(done, "pane moved right", "no pane on the right")
}

pub fn command_pane_swap_up(_session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().swap(Direction::Up);
    pane_answer(done, "pane moved up", "no pane above")
}

pub fn command_pane_swap_down(_session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().swap(Direction::Down);
    pane_answer(done, "pane moved down", "no pane below")
}

pub fn command_pane_grow_width(_session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().resize("width", 10);
    pane_answer(done, "pane wider", "the pane cannot get wider")
}

pub fn command_pane_shrink_width(_session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().resize("width", -10);
    pane_answer(done, "pane narrower", "the pane cannot get narrower")
}

pub fn command_pane_grow_height(_session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().resize("height", 10);
    pane_answer(done, "pane taller", "the pane cannot get taller")
}

pub fn command_pane_shrink_height(_session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().resize("height", -10);
    pane_answer(done, "pane shorter", "the pane cannot get shorter")
}

pub fn command_pane_flip(_session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().flip();
    pane_answer(done, "panes mirrored", "")
}

pub fn command_pane_turn(_session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().turn();
    pane_answer(done, "split turned", "")
}

pub fn command_pane_equalise(_session: &mut Session, _words: &[String]) -> Reply {
    let done = split_focus().equalise();
    pane_answer(done, "panes equal", "")
}

/// Adds the pane commands to `commands`, keyed by the name typed at the
/// command prompt.
pub fn register_commands(commands: &mut HashMap<&'static str, Command>) {
    commands.insert("pane-mode", command_pane_mode);
    commands.insert("pane-split-right", command_pane_split_right);
    commands.insert("pane-split-down", command_pane_split_down);
    commands.insert("pane-close", command_pane_close);
    commands.insert("pane-focus-left", command_pane_focus_left);
    commands.insert("pane-focus-right", command_pane_focus_right);
    commands.insert("pane-focus-up", command_pane_focus_up);
    commands.insert("pane-focus-down", command_pane_focus_down);
    commands.insert("pane-swap-left", command_pane_swap_left);
    commands.insert("pane-swap-right", command_pane_swap_right);
    commands.insert("pane-swap-up", command_pane_swap_up);
    commands.insert("pane-swap-down", command_pane_swap_down);
    commands.insert("pane-grow-width", command_pane_grow_width);
    commands.insert("pane-shrink-width", command_pane_shrink_width);
    commands.insert("pane-grow-height", command_pane_grow_height);
    commands.insert("pane-shrink-height", command_pane_shrink_height);
    commands.insert("pane-flip", command_pane_flip);
    commands.insert("pane-turn", command_pane_turn);
    commands.insert("pane-equalise", command_pane_equalise);
}

/// The pane commands.
pub fn commands() -> &'static HashMap<&'static str, Command> {
    static COMMANDS: OnceLock<HashMap<&'static str, Command>> = OnceLock::new();
    COMMANDS.get_or_init(|| {
        let mut commands = HashMap::new();
        register_commands(&mut commands);
        commands
    })
}
