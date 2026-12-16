use std::collections::BTreeMap;

use crate::buffer::Buffer;
use crate::database_record::Record;
use crate::database_store::Store;
use crate::parser::{parse, Node};

const KIND: &str = "name";

fn collect_names(nodes: &[Node], source: &str, out: &mut Vec<Record>) {
    for node in nodes {
        if let Node::Block(block) = node {
            for declaration in &block.declarations {
                if declaration.keyword == "name" {
                    let value = declaration.value.trim();
                    if !value.is_empty() {
                        let key = format!("{}:{}", source, block.line);
                        out.push(
                            Record::new(KIND, &key, source)
                                .with_field("name", value)
                                .with_field("block", &block.name)
                                .with_field("line", &block.line.to_string()),
                        );
                    }
                    break;
                }
            }
            collect_names(&block.children, source, out);
        }
    }
}

pub fn name_records(source: &str, text: &str) -> Vec<Record> {
    let buffer = Buffer::from_text(text);
    let tree = parse(&buffer);
    let mut out: Vec<Record> = Vec::new();
    collect_names(&tree.nodes, source, &mut out);
    out
}

pub fn index_names(store: &mut Store, source: &str, text: &str) -> Result<(), String> {
    store.replace_source(source, KIND, name_records(source, text))
}

pub fn forget_names(store: &mut Store, source: &str) -> Result<(), String> {
    store.replace_source(source, KIND, Vec::new())
}

pub fn duplicate_names(store: &Store) -> Vec<(String, Vec<String>)> {
    let mut places: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for record in store.of_kind(KIND) {
        let name = record.field("name").unwrap_or("").to_string();
        places.entry(name).or_default().push(record.key.clone());
    }
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for (name, mut where_found) in places {
        if where_found.len() > 1 {
            where_found.sort();
            out.push((name, where_found));
        }
    }
    out
}

const DUP_KIND: &str = "name-duplicate";

/// Store one record per duplicate name, with every place, so a check
/// reads it from the database and not only from a stderr line.
pub fn index_duplicates(store: &mut Store) -> Result<Vec<(String, Vec<String>)>, String> {
    let dups = duplicate_names(store);
    let records: Vec<Record> = dups
        .iter()
        .map(|(name, places)| {
            Record::new(DUP_KIND, name, "index")
                .with_field("name", name)
                .with_field("count", &places.len().to_string())
                .with_field("places", &places.join(", "))
        })
        .collect();
    store.replace_source("index", DUP_KIND, records)?;
    Ok(dups)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_used_twice_becomes_one_record_with_its_places() {
        let mut store = Store::new();
        index_names(&mut store, "one.run", "paragraph start\nname: shared\nparagraph end\n").unwrap();
        index_names(&mut store, "two.run", "paragraph start\nname: shared\nparagraph end\n").unwrap();
        let dups = index_duplicates(&mut store).unwrap();
        assert_eq!(dups.len(), 1);
        assert_eq!(dups[0].0, "shared");
        assert_eq!(dups[0].1.len(), 2);
        let records = store.of_kind("name-duplicate");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].field("count"), Some("2"));
        assert!(records[0].field("places").unwrap().contains("one.run"));
        assert!(records[0].field("places").unwrap().contains("two.run"));
    }

    #[test]
    fn no_duplicate_no_record() {
        let mut store = Store::new();
        index_names(&mut store, "one.run", "paragraph start\nname: alone\nparagraph end\n").unwrap();
        assert!(index_duplicates(&mut store).unwrap().is_empty());
        assert!(store.of_kind("name-duplicate").is_empty());
    }
}

