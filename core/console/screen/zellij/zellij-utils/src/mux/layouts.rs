//! Dynamic pane layouts: binary space partition, master/stack and scrolling.
//!
//! A [`Layout`] owns an ordered list of panes, a [`LayoutKind`] that says how
//! they are arranged, and a [`FocusSet`] holding every pane the user is
//! focused on at once. The geometry is pure: [`Layout::compute`] turns a
//! [`Rect`] into one disjoint rectangle per pane whose union is exactly that
//! rect, so a caller can place panes without knowing which arrangement is on.
//!
//! The arrangements follow the tiling models of tuios: the BSP tree splits the
//! last focused leaf in alternating directions, master/stack keeps the first
//! panes in one column and the rest in another, and scrolling gives every pane
//! its own full-height column, like a strip running off the screen edge.

use crate::mux::mux_box::{char_len, Row, RowRole};

/// Identifies a pane inside a layout.
pub type PaneId = u32;

/// The smallest share of the area a master column may take.
pub const MASTER_RATIO_MIN: f64 = 0.1;

/// The largest share of the area a master column may take.
pub const MASTER_RATIO_MAX: f64 = 0.9;

/// The share of the area the master column takes before anyone resizes it.
pub const MASTER_RATIO_DEFAULT: f64 = 0.6;

/// A rectangle of terminal cells.
///
/// Coordinates are unsigned cell positions with the origin at the top left,
/// and the rectangle covers `x..x + width` by `y..y + height`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    /// The left column.
    pub x: usize,
    /// The top row.
    pub y: usize,
    /// The number of columns.
    pub width: usize,
    /// The number of rows.
    pub height: usize,
}

impl Rect {
    /// A rectangle at `x`, `y`, `width` columns wide and `height` rows tall.
    pub const fn new(x: usize, y: usize, width: usize, height: usize) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    /// The column just past the right edge.
    pub const fn right(&self) -> usize {
        self.x + self.width
    }

    /// The row just past the bottom edge.
    pub const fn bottom(&self) -> usize {
        self.y + self.height
    }

    /// The number of cells the rectangle covers.
    pub const fn area(&self) -> usize {
        self.width * self.height
    }

    /// Whether the rectangle covers no cell at all.
    pub const fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// Whether the cell at `x`, `y` is inside the rectangle.
    pub const fn contains(&self, x: usize, y: usize) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// Whether the two rectangles share at least one cell.
    pub fn intersects(&self, other: &Rect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }
}

/// How a [`Layout`] arranges its panes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayoutKind {
    /// A binary space partition: every new pane splits the focused one.
    #[default]
    Bsp,
    /// A master column and a stack column beside it.
    Master,
    /// One full-height column per pane, laid out left to right.
    Scrolling,
}

impl LayoutKind {
    /// Every kind, in the order [`LayoutKind::next`] steps through them.
    pub const ALL: [LayoutKind; 3] = [LayoutKind::Bsp, LayoutKind::Master, LayoutKind::Scrolling];

    /// The kind's name, as a key or a config file spells it.
    pub const fn label(self) -> &'static str {
        match self {
            LayoutKind::Bsp => "bsp",
            LayoutKind::Master => "master",
            LayoutKind::Scrolling => "scrolling",
        }
    }

    /// The kind after this one in [`LayoutKind::ALL`], wrapping around.
    pub const fn next(self) -> LayoutKind {
        match self {
            LayoutKind::Bsp => LayoutKind::Master,
            LayoutKind::Master => LayoutKind::Scrolling,
            LayoutKind::Scrolling => LayoutKind::Bsp,
        }
    }
}

/// The panes a user is focused on at once.
///
/// The set keeps its members in the order they were added. One member is the
/// primary target, the pane a key goes to first and the pane marked focused in
/// a preview; [`FocusSet::cycle`] steps the primary through the members
/// without changing the set. An empty set has no primary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FocusSet {
    members: Vec<PaneId>,
    primary: usize,
}

impl FocusSet {
    /// An empty focus set.
    pub fn new() -> FocusSet {
        FocusSet::default()
    }

    /// The panes in the set, in the order they were added.
    pub fn members(&self) -> &[PaneId] {
        &self.members
    }

    /// How many panes are in the set.
    pub fn len(&self) -> usize {
        self.members.len()
    }

    /// Whether the set holds no pane.
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    /// Whether `pane` is in the set.
    pub fn contains(&self, pane: PaneId) -> bool {
        self.members.contains(&pane)
    }

    /// The pane keys go to first, or `None` when the set is empty.
    pub fn primary(&self) -> Option<PaneId> {
        self.members.get(self.primary).copied()
    }

    /// Adds `pane` to the set. Reports whether it was added: a pane already in
    /// the set is left where it is.
    pub fn add(&mut self, pane: PaneId) -> bool {
        if self.contains(pane) {
            return false;
        }
        self.members.push(pane);
        true
    }

    /// Removes `pane` from the set. Reports whether it was there. When the
    /// primary leaves, the next member becomes primary, or the last one when
    /// there is no next.
    pub fn remove(&mut self, pane: PaneId) -> bool {
        let Some(at) = self.members.iter().position(|p| *p == pane) else {
            return false;
        };
        self.members.remove(at);
        if self.members.is_empty() {
            self.primary = 0;
        } else if at < self.primary {
            self.primary -= 1;
        } else if self.primary >= self.members.len() {
            self.primary = self.members.len() - 1;
        }
        true
    }

    /// Adds `pane` when it is out and removes it when it is in. Reports the
    /// membership afterwards.
    pub fn toggle(&mut self, pane: PaneId) -> bool {
        if self.remove(pane) {
            false
        } else {
            self.add(pane);
            true
        }
    }

    /// Makes `pane` the primary target, adding it to the set when it is out.
    pub fn select(&mut self, pane: PaneId) {
        if !self.contains(pane) {
            self.members.push(pane);
        }
        self.primary = self
            .members
            .iter()
            .position(|p| *p == pane)
            .unwrap_or(self.primary);
    }

    /// Steps the primary target to the next member, wrapping around, and
    /// returns it. `None` when the set is empty.
    pub fn cycle(&mut self) -> Option<PaneId> {
        if self.members.is_empty() {
            return None;
        }
        self.primary = (self.primary + 1) % self.members.len();
        self.primary()
    }

    /// Steps the primary target to the previous member, wrapping around, and
    /// returns it. `None` when the set is empty.
    pub fn cycle_back(&mut self) -> Option<PaneId> {
        if self.members.is_empty() {
            return None;
        }
        self.primary = (self.primary + self.members.len() - 1) % self.members.len();
        self.primary()
    }

    /// Empties the set.
    pub fn clear(&mut self) {
        self.members.clear();
        self.primary = 0;
    }

    /// Keeps only the members `keep` answers true for, fixing up the primary.
    fn retain(&mut self, mut keep: impl FnMut(PaneId) -> bool) {
        let primary = self.primary();
        self.members.retain(|pane| keep(*pane));
        self.primary = primary
            .and_then(|pane| self.members.iter().position(|p| *p == pane))
            .unwrap_or(0);
    }
}

/// One node of the BSP tree: a pane, or a split along one axis.
#[derive(Clone, Debug, PartialEq)]
enum BspNode {
    Leaf(PaneId),
    Split {
        vertical: bool,
        ratio: f64,
        first: Box<BspNode>,
        second: Box<BspNode>,
    },
}

impl BspNode {
    /// The panes under the node, left to right and top to bottom.
    fn leaves(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        self.collect_leaves(&mut out);
        out
    }

    fn collect_leaves(&self, out: &mut Vec<PaneId>) {
        match self {
            BspNode::Leaf(pane) => out.push(*pane),
            BspNode::Split { first, second, .. } => {
                first.collect_leaves(out);
                second.collect_leaves(out);
            },
        }
    }

    /// Whether `pane` has a leaf under the node.
    fn contains(&self, pane: PaneId) -> bool {
        match self {
            BspNode::Leaf(p) => *p == pane,
            BspNode::Split { first, second, .. } => first.contains(pane) || second.contains(pane),
        }
    }

    /// The last pane in the node's traversal order.
    fn last_leaf(&self) -> PaneId {
        match self {
            BspNode::Leaf(pane) => *pane,
            BspNode::Split { second, .. } => second.last_leaf(),
        }
    }
}

/// The tree of `panes` in order: a right-leaning chain that alternates its
/// split direction, so a freshly converted layout has a spiral shape.
fn bsp_from_order(panes: &[PaneId]) -> Option<Box<BspNode>> {
    let mut iter = panes.iter().rev();
    let mut node = Box::new(BspNode::Leaf(*iter.next()?));
    let mut vertical = true;
    for pane in iter {
        node = Box::new(BspNode::Split {
            vertical,
            ratio: 0.5,
            first: Box::new(BspNode::Leaf(*pane)),
            second: node,
        });
        vertical = !vertical;
    }
    Some(node)
}

/// Splits the leaf holding `target` in two, putting `new` on the `before` side.
///
/// The split axis alternates with the leaf's depth, the way a spiral does, so
/// repeated inserts keep making both columns and rows. Reports whether the
/// target was found; a target that is not under `node` changes nothing.
fn insert_at(node: &mut BspNode, target: PaneId, new: PaneId, depth: usize, before: bool) -> bool {
    match node {
        BspNode::Leaf(pane) if *pane == target => {
            let old = BspNode::Leaf(target);
            let fresh = BspNode::Leaf(new);
            let (first, second) = if before { (fresh, old) } else { (old, fresh) };
            *node = BspNode::Split {
                vertical: depth % 2 == 0,
                ratio: 0.5,
                first: Box::new(first),
                second: Box::new(second),
            };
            true
        },
        BspNode::Leaf(_) => false,
        BspNode::Split { first, second, .. } => {
            insert_at(first, target, new, depth + 1, before)
                || insert_at(second, target, new, depth + 1, before)
        },
    }
}

/// Removes the leaf holding `pane`, its sibling taking over the parent's space.
/// Returns the node that replaces `node`, or `None` when nothing is left.
fn remove_node(node: BspNode, pane: PaneId) -> Option<BspNode> {
    match node {
        BspNode::Leaf(p) if p == pane => None,
        BspNode::Leaf(p) => Some(BspNode::Leaf(p)),
        BspNode::Split {
            vertical,
            ratio,
            first,
            second,
        } => match (remove_node(*first, pane), remove_node(*second, pane)) {
            (None, None) => None,
            (Some(only), None) | (None, Some(only)) => Some(only),
            (Some(first), Some(second)) => Some(BspNode::Split {
                vertical,
                ratio,
                first: Box::new(first),
                second: Box::new(second),
            }),
        },
    }
}

/// A dynamic tiling of panes with multifocus.
///
/// Panes are kept in an ordered list. For [`LayoutKind::Bsp`] the list is the
/// traversal order of the tree, so it says where each pane sits; for the other
/// kinds it is the order the arrangement places them in. Every mutating method
/// keeps the focus set in step: a removed pane leaves the set, and an inserted
/// pane becomes the primary target.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    kind: LayoutKind,
    panes: Vec<PaneId>,
    focus: FocusSet,
    root: Option<Box<BspNode>>,
    master_count: usize,
    master_ratio: f64,
}

impl Default for Layout {
    fn default() -> Layout {
        Layout::new(LayoutKind::Bsp)
    }
}

impl Layout {
    /// An empty layout of `kind`.
    pub fn new(kind: LayoutKind) -> Layout {
        Layout {
            kind,
            panes: Vec::new(),
            focus: FocusSet::new(),
            root: None,
            master_count: 1,
            master_ratio: MASTER_RATIO_DEFAULT,
        }
    }

    /// A layout of `kind` holding `panes` in order, the first one focused.
    ///
    /// A pane named twice is kept once.
    pub fn from_panes(kind: LayoutKind, panes: impl IntoIterator<Item = PaneId>) -> Layout {
        let mut layout = Layout::new(kind);
        for pane in panes {
            layout.insert(pane);
        }
        if let Some(first) = layout.panes.first().copied() {
            layout.focus.select(first);
        }
        layout
    }

    /// How the panes are arranged.
    pub fn kind(&self) -> LayoutKind {
        self.kind
    }

    /// Switches the arrangement, keeping every pane and its order. Reports
    /// whether the kind changed.
    ///
    /// Going to [`LayoutKind::Bsp`] rebuilds the tree from the current order;
    /// leaving it drops the tree, and coming back starts from equal halves.
    pub fn set_kind(&mut self, kind: LayoutKind) -> bool {
        if self.kind == kind {
            return false;
        }
        self.kind = kind;
        self.root = match kind {
            LayoutKind::Bsp => bsp_from_order(&self.panes),
            LayoutKind::Master | LayoutKind::Scrolling => None,
        };
        true
    }

    /// The panes, in the order the arrangement places them.
    pub fn panes(&self) -> &[PaneId] {
        &self.panes
    }

    /// How many panes the layout holds.
    pub fn len(&self) -> usize {
        self.panes.len()
    }

    /// Whether the layout holds no pane.
    pub fn is_empty(&self) -> bool {
        self.panes.is_empty()
    }

    /// Whether `pane` is in the layout.
    pub fn contains(&self, pane: PaneId) -> bool {
        self.panes.contains(&pane)
    }

    /// The focus set.
    pub fn focus(&self) -> &FocusSet {
        &self.focus
    }

    /// The focus set, for callers that drive it directly.
    ///
    /// [`Layout::remove`] prunes it, but nothing stops a caller from naming a
    /// pane the layout does not hold; such a member is ignored by the preview.
    pub fn focus_mut(&mut self) -> &mut FocusSet {
        &mut self.focus
    }

    /// The primary focus target, or `None` when nothing is focused.
    pub fn focused(&self) -> Option<PaneId> {
        self.focus.primary()
    }

    /// Adds `pane` to the focus set. Reports whether it was added.
    pub fn focus_add(&mut self, pane: PaneId) -> bool {
        self.focus.add(pane)
    }

    /// Removes `pane` from the focus set. Reports whether it was there.
    pub fn focus_remove(&mut self, pane: PaneId) -> bool {
        self.focus.remove(pane)
    }

    /// Steps the primary focus target to the next focus member and returns it.
    pub fn focus_cycle(&mut self) -> Option<PaneId> {
        self.focus.cycle()
    }

    /// How many panes share the master column.
    pub fn master_count(&self) -> usize {
        self.master_count
    }

    /// Sets how many panes are masters, clamped to at least one. It has no
    /// effect outside [`LayoutKind::Master`] until that kind is chosen.
    pub fn set_master_count(&mut self, count: usize) {
        self.master_count = count.max(1);
    }

    /// The master column's share of the area.
    pub fn master_ratio(&self) -> f64 {
        self.master_ratio
    }

    /// Sets the master column's share, clamped to
    /// [`MASTER_RATIO_MIN`]..=[`MASTER_RATIO_MAX`].
    pub fn set_master_ratio(&mut self, ratio: f64) {
        self.master_ratio = if ratio.is_finite() {
            ratio.clamp(MASTER_RATIO_MIN, MASTER_RATIO_MAX)
        } else {
            MASTER_RATIO_DEFAULT
        };
    }

    /// Adds `pane` to the layout and makes it the primary focus target.
    /// Reports whether it was added; a pane already in the layout is left
    /// where it is and only focused.
    ///
    /// In [`LayoutKind::Bsp`] it splits the focused leaf (or the last leaf when
    /// the focused pane is not in the tree); the other kinds append it.
    pub fn insert(&mut self, pane: PaneId) -> bool {
        if self.contains(pane) {
            self.focus.select(pane);
            return false;
        }
        match self.kind {
            LayoutKind::Bsp => {
                let target = self
                    .focused()
                    .filter(|p| self.root.as_ref().is_some_and(|root| root.contains(*p)))
                    .or_else(|| self.root.as_ref().map(|root| root.last_leaf()));
                if self.root.is_none() {
                    self.root = Some(Box::new(BspNode::Leaf(pane)));
                } else if let Some(root) = &mut self.root {
                    if let Some(target) = target {
                        insert_at(root, target, pane, 0, false);
                    }
                }
                self.sync_panes();
            },
            LayoutKind::Master | LayoutKind::Scrolling => self.panes.push(pane),
        }
        self.focus.select(pane);
        true
    }

    /// Removes `pane` from the layout and from the focus set. Reports whether
    /// it was there.
    ///
    /// In [`LayoutKind::Bsp`] the pane's sibling takes over the space the two
    /// shared, so the remaining panes keep the rest of the tree.
    pub fn remove(&mut self, pane: PaneId) -> bool {
        if !self.contains(pane) {
            return false;
        }
        match self.kind {
            LayoutKind::Bsp => {
                if let Some(root) = self.root.take() {
                    self.root = remove_node(*root, pane).map(Box::new);
                }
                self.sync_panes();
            },
            LayoutKind::Master | LayoutKind::Scrolling => self.panes.retain(|p| *p != pane),
        }
        self.focus.retain(|p| p != pane);
        true
    }

    /// Moves `pane` into the slot just before `target`. Reports whether it
    /// moved; moving a pane onto itself or naming a pane that is not in the
    /// layout changes nothing.
    ///
    /// In [`LayoutKind::Bsp`] the pane leaves the tree, its sibling closing the
    /// gap, and splits the target's slot as its first half, so it lands right
    /// before the target. The other kinds reorder the pane list.
    pub fn move_before(&mut self, pane: PaneId, target: PaneId) -> bool {
        if pane == target || !self.contains(pane) || !self.contains(target) {
            return false;
        }
        match self.kind {
            LayoutKind::Bsp => {
                let Some(root) = self.root.take() else {
                    return false;
                };
                let Some(mut root) = remove_node(*root, pane) else {
                    self.root = None;
                    return false;
                };
                let moved = insert_at(&mut root, target, pane, 0, true);
                self.root = Some(Box::new(root));
                self.sync_panes();
                moved
            },
            LayoutKind::Master | LayoutKind::Scrolling => {
                self.panes.retain(|p| *p != pane);
                let at = self
                    .panes
                    .iter()
                    .position(|p| *p == target)
                    .unwrap_or(self.panes.len());
                self.panes.insert(at, pane);
                true
            },
        }
    }

    /// Rebuilds the pane list from the BSP tree after a tree change.
    fn sync_panes(&mut self) {
        match &self.root {
            Some(root) => self.panes = root.leaves(),
            None => self.panes.clear(),
        }
    }

    /// The rectangle of every pane in `area`, in pane order.
    ///
    /// The rectangles are disjoint and together cover `area` exactly, for any
    /// area size and any pane count. A pane too many for the area it shares
    /// gets an empty rectangle rather than a negative one.
    pub fn compute(&self, area: Rect) -> Vec<(PaneId, Rect)> {
        let mut out = Vec::with_capacity(self.panes.len());
        match self.kind {
            LayoutKind::Bsp => match &self.root {
                Some(root) => compute_bsp(root, area, &mut out),
                None => {
                    if let Some(root) = bsp_from_order(&self.panes) {
                        compute_bsp(&root, area, &mut out);
                    }
                },
            },
            LayoutKind::Master => {
                out = compute_master(&self.panes, area, self.master_count, self.master_ratio)
            },
            LayoutKind::Scrolling => out = compute_scrolling(&self.panes, area),
        }
        out
    }

    /// A preview of the layout as exactly `height` rows of exactly `width`
    /// characters: every pane drawn as a box carrying its id, closed at the
    /// bottom with `╰─…─╯`.
    ///
    /// A pane in the focus set is drawn thick (`┏━┓`, `┃`, `┗━┛`) and the rows
    /// it spans carry [`RowRole::Selected`]; every other box is thin (`╭─╮`,
    /// `│`, `╰─╯`) on [`RowRole::Border`].
    pub fn rows(&self, width: usize, height: usize) -> Vec<Row> {
        if height == 0 {
            return Vec::new();
        }
        let mut cells = vec![vec![' '; width]; height];
        let mut focused_rows = vec![false; height];
        for (pane, rect) in self.compute(Rect::new(0, 0, width, height)) {
            let focused = self.focus.contains(pane);
            paint_box(&mut cells, rect, pane, focused);
            if focused {
                for row in focused_rows
                    .iter_mut()
                    .take(rect.bottom().min(height))
                    .skip(rect.y.min(height))
                {
                    *row = true;
                }
            }
        }
        cells
            .into_iter()
            .zip(focused_rows)
            .map(|(cells, focused)| {
                let text: String = cells.into_iter().collect();
                debug_assert_eq!(
                    char_len(&text),
                    width,
                    "a preview row is exactly the width asked for"
                );
                if focused {
                    Row::selected(text)
                } else {
                    Row::border(text)
                }
            })
            .collect()
    }
}

/// Fills `area` with `count` rows stacked top to bottom, each as tall as the
/// others give or take the remainder.
fn rows_of(area: Rect, count: usize) -> Vec<Rect> {
    spans(area.height, count)
        .into_iter()
        .scan(area.y, |y, height| {
            let rect = Rect::new(area.x, *y, area.width, height);
            *y += height;
            Some(rect)
        })
        .collect()
}

/// Splits `len` into `count` sizes that add up to it exactly. The first
/// `len % count` sizes are one longer, so the leftover goes to the top or left.
fn spans(len: usize, count: usize) -> Vec<usize> {
    if count == 0 {
        return Vec::new();
    }
    let base = len / count;
    let extra = len % count;
    (0..count)
        .map(|i| if i < extra { base + 1 } else { base })
        .collect()
}

/// Where a split at `ratio` falls along a span of `len` cells.
///
/// The cut always leaves at least one cell on each side of a span longer than
/// one, so a split never hides a pane behind a zero-width half.
fn split_cut(len: usize, ratio: f64) -> usize {
    if len <= 1 {
        return len;
    }
    let ratio = ratio.clamp(0.05, 0.95);
    ((len as f64 * ratio).round() as usize).clamp(1, len - 1)
}

/// Splits `area` along one axis at `ratio`, leaving no cell behind.
fn split_rect(area: Rect, vertical: bool, ratio: f64) -> (Rect, Rect) {
    if vertical {
        let cut = split_cut(area.width, ratio);
        (
            Rect::new(area.x, area.y, cut, area.height),
            Rect::new(area.x + cut, area.y, area.width - cut, area.height),
        )
    } else {
        let cut = split_cut(area.height, ratio);
        (
            Rect::new(area.x, area.y, area.width, cut),
            Rect::new(area.x, area.y + cut, area.width, area.height - cut),
        )
    }
}

fn compute_bsp(node: &BspNode, area: Rect, out: &mut Vec<(PaneId, Rect)>) {
    match node {
        BspNode::Leaf(pane) => out.push((*pane, area)),
        BspNode::Split {
            vertical,
            ratio,
            first,
            second,
        } => {
            let (near, far) = split_rect(area, *vertical, *ratio);
            compute_bsp(first, near, out);
            compute_bsp(second, far, out);
        },
    }
}

fn compute_master(
    panes: &[PaneId],
    area: Rect,
    master_count: usize,
    ratio: f64,
) -> Vec<(PaneId, Rect)> {
    let n = panes.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![(panes[0], area)];
    }
    let masters = master_count.clamp(1, n);
    if masters == n {
        return panes.iter().copied().zip(rows_of(area, n)).collect();
    }
    let cut = split_cut(area.width, ratio);
    let master_area = Rect::new(area.x, area.y, cut, area.height);
    let stack_area = Rect::new(area.x + cut, area.y, area.width - cut, area.height);
    let mut out = Vec::with_capacity(n);
    out.extend(
        panes[..masters]
            .iter()
            .copied()
            .zip(rows_of(master_area, masters)),
    );
    out.extend(
        panes[masters..]
            .iter()
            .copied()
            .zip(rows_of(stack_area, n - masters)),
    );
    out
}

fn compute_scrolling(panes: &[PaneId], area: Rect) -> Vec<(PaneId, Rect)> {
    let mut x = area.x;
    panes
        .iter()
        .zip(spans(area.width, panes.len()))
        .map(|(pane, width)| {
            let rect = Rect::new(x, area.y, width, area.height);
            x += width;
            (*pane, rect)
        })
        .collect()
}

/// Draws one pane's box into the preview grid, clipped to it.
fn paint_box(cells: &mut [Vec<char>], rect: Rect, pane: PaneId, focused: bool) {
    let grid_height = cells.len();
    let grid_width = cells.first().map_or(0, |row| row.len());
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    let x0 = rect.x.min(grid_width);
    let x1 = rect.right().min(grid_width);
    let y0 = rect.y.min(grid_height);
    let y1 = rect.bottom().min(grid_height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let (top_left, top_right, bottom_left, bottom_right, horizontal, vertical) = if focused {
        ('┏', '┓', '┗', '┛', '━', '┃')
    } else {
        ('╭', '╮', '╰', '╯', '─', '│')
    };

    if y0 == rect.y {
        for cell in cells[y0].iter_mut().take(x1).skip(x0) {
            *cell = horizontal;
        }
        if x0 == rect.x {
            cells[y0][x0] = top_left;
        }
        if x1 == rect.right() {
            cells[y0][x1 - 1] = top_right;
        }
        if rect.width >= 4 {
            let mut x = x0 + 2;
            for digit in pane.to_string().chars() {
                if x >= x1.saturating_sub(1) {
                    break;
                }
                cells[y0][x] = digit;
                x += 1;
            }
        }
    }
    if y1 == rect.bottom() && y1 - 1 > y0 {
        let last = y1 - 1;
        for cell in cells[last].iter_mut().take(x1).skip(x0) {
            *cell = horizontal;
        }
        if x0 == rect.x {
            cells[last][x0] = bottom_left;
        }
        if x1 == rect.right() {
            cells[last][x1 - 1] = bottom_right;
        }
    }
    for row in cells.iter_mut().take(y1.saturating_sub(1)).skip(y0 + 1) {
        if x0 == rect.x {
            row[x0] = vertical;
        }
        if x1 == rect.right() {
            row[x1 - 1] = vertical;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asserts that the computed rectangles are disjoint and cover `area`.
    fn assert_tiles(layout: &Layout, area: Rect) {
        let rects = layout.compute(area);
        assert_eq!(rects.len(), layout.len(), "one rectangle per pane");
        let mut covered = vec![vec![false; area.width]; area.height];
        let mut total = 0;
        for (_, rect) in &rects {
            assert!(rect.x >= area.x && rect.right() <= area.right());
            assert!(rect.y >= area.y && rect.bottom() <= area.bottom());
            for y in rect.y..rect.bottom() {
                for x in rect.x..rect.right() {
                    let cell = &mut covered[y - area.y][x - area.x];
                    assert!(!*cell, "rectangle at ({x},{y}) overlaps another");
                    *cell = true;
                }
            }
            total += rect.area();
        }
        assert_eq!(total, area.area(), "the rectangles add up to the area");
        assert!(
            covered.iter().flatten().all(|cell| *cell),
            "no cell of the area is left out"
        );
    }

    fn ids(layout: &Layout) -> Vec<PaneId> {
        layout.panes().to_vec()
    }

    #[test]
    fn bsp_geometry_tiles_any_area() {
        for count in 1..=6 {
            let mut layout = Layout::new(LayoutKind::Bsp);
            for pane in 0..count as PaneId {
                assert!(layout.insert(pane));
            }
            for area in [
                Rect::new(0, 0, 80, 24),
                Rect::new(3, 2, 20, 10),
                Rect::new(5, 1, 1, 7),
                Rect::new(0, 4, 9, 1),
                Rect::new(0, 0, 0, 5),
            ] {
                assert_tiles(&layout, area);
            }
        }
    }

    #[test]
    fn bsp_insert_splits_the_focused_pane() {
        let mut layout = Layout::new(LayoutKind::Bsp);
        layout.insert(1);
        layout.insert(2);
        layout.insert(3);
        assert_eq!(ids(&layout), vec![1, 2, 3]);
        let rects = layout.compute(Rect::new(0, 0, 30, 10));
        let two = rects.iter().find(|(pane, _)| *pane == 2).unwrap().1;
        let three = rects.iter().find(|(pane, _)| *pane == 3).unwrap().1;
        assert_eq!(two.x, three.x, "3 split 2 along the other axis");
        assert_eq!(two.width, three.width);
        assert_eq!(two.bottom(), three.y, "3 is stacked right under 2");
        let one = rects.iter().find(|(pane, _)| *pane == 1).unwrap().1;
        assert!(!one.intersects(&two), "the panes are disjoint");
    }

    #[test]
    fn bsp_remove_closes_the_gap() {
        let mut layout = Layout::from_panes(LayoutKind::Bsp, [1, 2, 3, 4]);
        assert!(layout.remove(2));
        assert!(!layout.contains(2));
        assert_eq!(ids(&layout), vec![1, 3, 4]);
        assert_tiles(&layout, Rect::new(0, 0, 40, 12));
        assert!(!layout.remove(2), "removing twice changes nothing");
    }

    #[test]
    fn bsp_move_puts_the_pane_before_its_target() {
        let mut layout = Layout::from_panes(LayoutKind::Bsp, [1, 2, 3, 4]);
        assert!(layout.move_before(4, 1));
        let order = ids(&layout);
        let four = order.iter().position(|p| *p == 4).unwrap();
        let one = order.iter().position(|p| *p == 1).unwrap();
        assert_eq!(four + 1, one, "4 sits right before 1");
        assert_tiles(&layout, Rect::new(0, 0, 50, 20));
        assert!(
            !layout.move_before(4, 4),
            "a pane cannot move before itself"
        );
    }

    #[test]
    fn master_geometry_tiles_and_keeps_masters_together() {
        let mut layout = Layout::from_panes(LayoutKind::Master, [1, 2, 3, 4, 5]);
        layout.set_master_count(2);
        layout.set_master_ratio(0.5);
        assert_tiles(&layout, Rect::new(0, 0, 60, 18));
        let rects = layout.compute(Rect::new(0, 0, 60, 18));
        let master = rects[0].1;
        let second_master = rects[1].1;
        let stack = rects[2].1;
        assert_eq!(master.x, second_master.x, "masters share a column");
        assert_eq!(master.width, second_master.width);
        assert_eq!(stack.x, master.right(), "the stack starts after them");
        assert_eq!(master.height + second_master.height, 18);
    }

    #[test]
    fn master_geometry_handles_every_pane_as_master() {
        let mut layout = Layout::from_panes(LayoutKind::Master, [1, 2, 3]);
        layout.set_master_count(9);
        assert_tiles(&layout, Rect::new(0, 0, 30, 9));
        let rects = layout.compute(Rect::new(0, 0, 30, 9));
        assert!(rects.iter().all(|(_, rect)| rect.width == 30));
    }

    #[test]
    fn master_ratio_is_clamped() {
        let mut layout = Layout::new(LayoutKind::Master);
        layout.set_master_ratio(2.0);
        assert_eq!(layout.master_ratio(), MASTER_RATIO_MAX);
        layout.set_master_ratio(0.0);
        assert_eq!(layout.master_ratio(), MASTER_RATIO_MIN);
        layout.set_master_ratio(f64::NAN);
        assert_eq!(layout.master_ratio(), MASTER_RATIO_DEFAULT);
    }

    #[test]
    fn scrolling_geometry_is_a_strip_of_full_height_columns() {
        let layout = Layout::from_panes(LayoutKind::Scrolling, [7, 8, 9]);
        let area = Rect::new(2, 1, 30, 8);
        assert_tiles(&layout, area);
        let rects = layout.compute(area);
        for (_, rect) in &rects {
            assert_eq!(rect.y, area.y);
            assert_eq!(rect.height, area.height);
        }
        assert_eq!(rects[0].1.x, area.x);
        assert_eq!(rects[0].1.right(), rects[1].1.x);
        assert_eq!(rects[1].1.right(), rects[2].1.x);
        assert_eq!(rects[2].1.right(), area.right());
    }

    #[test]
    fn kinds_keep_the_panes_and_cycle() {
        let mut layout = Layout::from_panes(LayoutKind::Bsp, [3, 1, 2]);
        assert_eq!(ids(&layout), vec![3, 1, 2]);
        assert_eq!(LayoutKind::Bsp.next(), LayoutKind::Master);
        assert_eq!(LayoutKind::Master.next(), LayoutKind::Scrolling);
        assert_eq!(LayoutKind::Scrolling.next(), LayoutKind::Bsp);
        for kind in [LayoutKind::Master, LayoutKind::Scrolling, LayoutKind::Bsp] {
            assert!(layout.set_kind(kind));
            assert_eq!(layout.kind(), kind);
            assert_eq!(ids(&layout), vec![3, 1, 2], "the order survives the switch");
            assert_tiles(&layout, Rect::new(0, 0, 33, 11));
        }
        assert!(!layout.set_kind(LayoutKind::Bsp), "the kind is already Bsp");
    }

    #[test]
    fn insert_focuses_the_new_pane_and_remove_unfocuses() {
        let mut layout = Layout::new(LayoutKind::Master);
        layout.insert(1);
        layout.insert(2);
        assert_eq!(layout.focused(), Some(2));
        assert!(layout.focus().contains(1), "the earlier focus stays");
        assert!(layout.remove(2));
        assert!(!layout.focus().contains(2));
        assert_eq!(layout.focused(), Some(1));
        assert!(!layout.insert(1), "a pane already there is not added twice");
        assert_eq!(layout.len(), 1);
    }

    #[test]
    fn focus_set_add_remove_and_cycle() {
        let mut focus = FocusSet::new();
        assert_eq!(focus.cycle(), None);
        assert!(focus.add(5));
        assert!(focus.add(6));
        assert!(focus.add(7));
        assert!(!focus.add(6), "a member is added once");
        assert_eq!(focus.primary(), Some(5));
        assert_eq!(focus.cycle(), Some(6));
        assert_eq!(focus.cycle(), Some(7));
        assert_eq!(focus.cycle(), Some(5), "the cycle wraps");
        assert_eq!(focus.cycle_back(), Some(7));
        assert!(focus.remove(7));
        assert_eq!(focus.members(), &[5, 6]);
        assert_eq!(focus.primary(), Some(6), "the member before it takes over");
        assert!(!focus.toggle(5), "toggling a member removes it");
        assert_eq!(focus.members(), &[6]);
        assert!(focus.toggle(5));
        focus.clear();
        assert!(focus.is_empty());
        assert_eq!(focus.primary(), None);
    }

    #[test]
    fn focus_set_keeps_a_primary_when_members_leave() {
        let mut focus = FocusSet::new();
        for pane in [1, 2, 3] {
            focus.add(pane);
        }
        focus.cycle();
        focus.cycle();
        assert_eq!(focus.primary(), Some(3));
        focus.remove(3);
        assert_eq!(focus.primary(), Some(2), "the last member takes over");
        focus.remove(2);
        assert_eq!(focus.primary(), Some(1));
        focus.remove(1);
        assert_eq!(focus.primary(), None);
    }

    #[test]
    fn rows_are_exactly_the_box_asked_for() {
        let mut layout = Layout::from_panes(LayoutKind::Bsp, [1, 2, 3]);
        layout.focus_add(2);
        let rows = layout.rows(40, 10);
        assert_eq!(rows.len(), 10);
        for row in &rows {
            assert_eq!(char_len(&row.text), 40);
        }
        let joined = Row::joined(&rows, "\n");
        assert!(joined.contains('┏'), "a focused pane has a thick corner");
        assert!(joined.contains('╭'), "an unfocused pane has a thin one");
        let last = &rows[9].text;
        assert!(
            last.contains('╰') || last.contains('┗'),
            "the last row closes the boxes"
        );
        assert_eq!(
            rows[0].role,
            RowRole::Selected,
            "the focused box starts at the top"
        );
        assert_eq!(rows[9].role, RowRole::Border);
    }

    #[test]
    fn rows_survive_tiny_and_empty_boxes() {
        let layout = Layout::from_panes(LayoutKind::Scrolling, [1, 2, 3]);
        for (width, height) in [(1, 1), (0, 5), (5, 0), (2, 2), (7, 3)] {
            let rows = layout.rows(width, height);
            assert_eq!(rows.len(), height);
            for row in &rows {
                assert_eq!(char_len(&row.text), width);
            }
        }
        assert_eq!(Layout::new(LayoutKind::Bsp).rows(10, 4).len(), 4);
    }

    #[test]
    fn a_pane_is_drawn_with_its_id() {
        let layout = Layout::from_panes(LayoutKind::Master, [42]);
        let rows = layout.rows(12, 4);
        assert!(rows[0].text.contains("42"));
    }

    #[test]
    fn rect_helpers_agree_with_their_edges() {
        let rect = Rect::new(2, 3, 4, 5);
        assert_eq!(rect.right(), 6);
        assert_eq!(rect.bottom(), 8);
        assert_eq!(rect.area(), 20);
        assert!(!rect.is_empty());
        assert!(rect.contains(2, 3));
        assert!(rect.contains(5, 7));
        assert!(!rect.contains(6, 7));
        assert!(!rect.contains(5, 8));
        assert!(rect.intersects(&Rect::new(5, 7, 2, 2)));
        assert!(!rect.intersects(&Rect::new(6, 3, 2, 5)));
        assert!(Rect::new(0, 0, 0, 4).is_empty());
    }
}
