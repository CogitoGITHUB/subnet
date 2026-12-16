//! One job: the region of the buffer the editor has selected.
//!
//! A region keeps two ends, the anchor (where the selection started) and the
//! point (where it is now): growing and shrinking only move the point, so the
//! anchor stays put. A region with no direction still has an ordered pair of
//! ends, which region_from gives: the smaller end first, the larger second.
//!
//! The selected text is not read here: the caller hands in `ask`, the request
//! the meaning side answers with the text between two positions, so this side
//! never needs the buffer itself. The numbers cross as the text they are,
//! like every other number on the wire.

use std::fmt::Display;

/// One selection: the end it started at and the end it reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region<T> {
    pub anchor: T,
    pub point: T,
}

/// A selection that has just begun at one place: both ends together.
pub fn start_region<T: Copy>(at: T) -> Region<T> {
    Region {
        anchor: at,
        point: at,
    }
}

/// The selection reaches further: the point moves, the anchor stays.
pub fn grow_region<T: Copy>(the_region: Region<T>, at: T) -> Region<T> {
    Region {
        anchor: the_region.anchor,
        point: at,
    }
}

/// The selection pulls back: the point moves, the anchor stays.
pub fn shrink_region<T: Copy>(the_region: Region<T>, at: T) -> Region<T> {
    Region {
        anchor: the_region.anchor,
        point: at,
    }
}

/// The two ends in order: the smaller first, so a selection read backwards
/// and one read forwards name the same span.
pub fn region_from<T: Ord + Copy>(a: T, b: T) -> Region<T> {
    if a <= b {
        Region { anchor: a, point: b }
    } else {
        Region { anchor: b, point: a }
    }
}

/// The selected text, asked of the meaning side with the ordered ends.
///
/// No region is no selection, and no text: the meaning side is not asked.
pub fn region_text<T, F>(ask: F, the_region: Option<Region<T>>) -> String
where
    T: Ord + Copy + ToString,
    F: Fn(&str, &[(&str, &str)]) -> String,
{
    match the_region {
        None => String::new(),
        Some(the_region) => {
            let ends = region_from(the_region.anchor, the_region.point);
            let from = ends.anchor.to_string();
            let to = ends.point.to_string();
            ask("select", &[("from", from.as_str()), ("to", to.as_str())])
        }
    }
}

/// One line saying what is selected, or that nothing is.
pub fn region_line<T: Display>(the_region: Option<Region<T>>) -> String {
    match the_region {
        None => "no selection".to_string(),
        Some(the_region) => format!(
            "selection: {} to {}",
            the_region.anchor, the_region.point
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_region_has_both_ends_together() {
        assert_eq!(
            start_region(7usize),
            Region {
                anchor: 7,
                point: 7
            }
        );
    }

    #[test]
    fn growing_and_shrinking_move_only_the_point() {
        let begun = start_region(4usize);
        assert_eq!(
            grow_region(begun, 9),
            Region {
                anchor: 4,
                point: 9
            }
        );
        assert_eq!(
            shrink_region(grow_region(begun, 9), 6),
            Region {
                anchor: 4,
                point: 6
            }
        );
        // A selection dragged before its anchor keeps the anchor and the point.
        assert_eq!(
            shrink_region(begun, 1),
            Region {
                anchor: 4,
                point: 1
            }
        );
    }

    #[test]
    fn region_from_orders_the_ends() {
        assert_eq!(
            region_from(1, 5),
            Region {
                anchor: 1,
                point: 5
            }
        );
        assert_eq!(
            region_from(5, 1),
            Region {
                anchor: 1,
                point: 5
            }
        );
        assert_eq!(
            region_from(3, 3),
            Region {
                anchor: 3,
                point: 3
            }
        );
    }

    #[test]
    fn region_from_is_not_only_for_numbers() {
        assert_eq!(
            region_from("b", "a"),
            Region {
                anchor: "a",
                point: "b"
            }
        );
    }

    #[test]
    fn no_region_is_no_text_and_no_question() {
        let asked = std::cell::Cell::new(0);
        let text = region_text(
            |_, _| {
                asked.set(asked.get() + 1);
                "should not be read".to_string()
            },
            None::<Region<usize>>,
        );
        assert_eq!(text, "");
        assert_eq!(asked.get(), 0);
    }

    #[test]
    fn the_selected_text_is_asked_with_the_ordered_ends() {
        let asked = std::cell::RefCell::new(Vec::<(String, Vec<(String, String)>)>::new());
        let text = region_text(
            |op, args| {
                asked.borrow_mut().push((
                    op.to_string(),
                    args.iter()
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect(),
                ));
                "the text".to_string()
            },
            Some(Region {
                anchor: 9usize,
                point: 2,
            }),
        );
        assert_eq!(text, "the text");
        assert_eq!(
            asked.into_inner(),
            vec![(
                "select".to_string(),
                vec![
                    ("from".to_string(), "2".to_string()),
                    ("to".to_string(), "9".to_string())
                ]
            )]
        );
    }

    #[test]
    fn a_line_names_the_selection_or_its_absence() {
        assert_eq!(region_line(None::<Region<usize>>), "no selection");
        assert_eq!(
            region_line(Some(Region {
                anchor: 2usize,
                point: 8
            })),
            "selection: 2 to 8"
        );
    }
}
