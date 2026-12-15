//! One job: the bibliography of the index, and the citation of one entry.
//!
//! A reference block names a source. The bibliography numbers every entry in
//! the order it appears, and a citation in the text asks for that number by
//! name, so a name is the one handle and the number is computed.

use crate::database_store::Store;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub number: usize,
    pub name: String,
    pub target: String,
    pub caption: String,
    pub source: String,
    pub line: usize,
}

/// Every reference in the index, numbered in the order they appear.
pub fn bibliography(store: &Store) -> Vec<Entry> {
    let mut rows: Vec<(String, usize, String, String, String)> = Vec::new();
    for record in store.of_kind("reference") {
        let line = record.field("line").and_then(|s| s.parse().ok()).unwrap_or(0);
        rows.push((
            record.source.clone(),
            line,
            record.field("name").unwrap_or("").to_string(),
            record.field("target").unwrap_or("").to_string(),
            record.field("caption").unwrap_or("").to_string(),
        ));
    }
    rows.sort();
    rows.dedup();
    rows.into_iter()
        .enumerate()
        .map(|(i, (source, line, name, target, caption))| Entry {
            number: i + 1,
            name,
            target,
            caption,
            source,
            line,
        })
        .collect()
}

/// The number of a named reference, for a citation.
pub fn number_of(entries: &[Entry], name: &str) -> Option<usize> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    entries
        .iter()
        .find(|e| e.name == name || e.target == name)
        .map(|e| e.number)
}

/// One citation word: [3], or [3] Title when a title is asked for.
pub fn cite(entries: &[Entry], name: &str, with_title: bool) -> Option<String> {
    let number = number_of(entries, name)?;
    if !with_title {
        return Some(format!("[{}]", number));
    }
    let entry = entries.iter().find(|e| e.number == number)?;
    let title = if entry.caption.is_empty() {
        entry.target.clone()
    } else {
        entry.caption.clone()
    };
    Some(format!("[{}] {}", number, title))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database_index_references::index_references;
    use crate::database_record::Record;

    fn store() -> Store {
        let mut store = Store::new();
        index_references(
            &mut store,
            "a.run",
            "reference start\nname: guide\ntarget: https://example.org\ncaption: The Guide\nreference end\n",
        )
        .unwrap();
        index_references(
            &mut store,
            "b.run",
            "reference start\nname: paper\ntarget: https://example.net\nreference end\n",
        )
        .unwrap();
        store
    }

    #[test]
    fn the_bibliography_numbers_in_order() {
        let entries = bibliography(&store());
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].number, 1);
        assert_eq!(entries[0].name, "guide");
        assert_eq!(entries[1].number, 2);
        assert_eq!(entries[1].source, "b.run");
    }

    #[test]
    fn a_name_or_a_target_finds_its_number() {
        let entries = bibliography(&store());
        assert_eq!(number_of(&entries, "guide"), Some(1));
        assert_eq!(number_of(&entries, "https://example.net"), Some(2));
        assert_eq!(number_of(&entries, "nothing"), None);
    }

    #[test]
    fn a_citation_can_carry_the_title() {
        let entries = bibliography(&store());
        assert_eq!(cite(&entries, "guide", false), Some(String::from("[1]")));
        assert_eq!(cite(&entries, "guide", true), Some(String::from("[1] The Guide")));
        assert_eq!(cite(&entries, "paper", true), Some(String::from("[2] https://example.net")));
    }

    #[test]
    fn an_entry_without_a_name_is_still_numbered() {
        let mut store = Store::new();
        store
            .replace_source(
                "c.run",
                "reference",
                vec![Record::new("reference", "c.run:3", "c.run")
                    .with_field("target", "a source")
                    .with_field("line", "3")],
            )
            .unwrap();
        let entries = bibliography(&store);
        assert_eq!(entries[0].number, 1);
        assert_eq!(number_of(&entries, "a source"), Some(1));
    }
}
