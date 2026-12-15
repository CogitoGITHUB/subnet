//! The Racket side of the selection seam. A region keeps the anchor (where a
//! selection started) and the point (where it is now); growing and shrinking
//! move only the point, and `region_from` orders the two ends. The hot path
//! keeps the same region in Rust (`buffer/selection.rs`) for its own use.
//!
//! The selected text is not read here: `region_text` hands the ordered ends to
//! `ask`, the request the meaning side answers, so this side never needs the
//! buffer. A region's ends are numbers, and they cross the wire as their text,
//! like every other number on it.

use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    anchor: usize,
    point: usize,
}

impl Region {
    pub fn new(anchor: usize, point: usize) -> Self {
        Self { anchor, point }
    }

    pub fn anchor(&self) -> usize {
        self.anchor
    }

    pub fn point(&self) -> usize {
        self.point
    }
}

pub fn start_region(at: usize) -> Region {
    Region::new(at, at)
}

pub fn grow_region(the_region: Region, at: usize) -> Region {
    Region::new(the_region.anchor(), at)
}

pub fn shrink_region(the_region: Region, at: usize) -> Region {
    Region::new(the_region.anchor(), at)
}

pub fn region_from(a: usize, b: usize) -> Region {
    if a <= b {
        Region::new(a, b)
    } else {
        Region::new(b, a)
    }
}

pub fn region_text(
    ask: &dyn Fn(&str, &HashMap<&str, String>) -> String,
    the_region: Option<Region>,
) -> String {
    match the_region {
        None => String::new(),
        Some(the_region) => {
            let ends = region_from(the_region.anchor(), the_region.point());
            let mut params = HashMap::new();
            params.insert("from", ends.anchor().to_string());
            params.insert("to", ends.point().to_string());
            ask("select", &params)
        }
    }
}

pub fn region_line(the_region: Option<Region>) -> String {
    match the_region {
        None => String::from("no selection"),
        Some(the_region) => format!(
            "selection: {} to {}",
            the_region.anchor(),
            the_region.point()
        ),
    }
}
