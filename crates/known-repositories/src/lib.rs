//! One list of the repositories that Open Runner knows of, from several places, each once.

use std::collections::BTreeMap;

/// An owner's or a repository's name, as the projects' rules take it.
fn part(text: &str) -> bool {
    !text.is_empty()
        && text != "."
        && text != ".."
        && text.trim() == text
        && text.chars().count() <= 100
        && !text.contains('/')
        && !text.chars().any(char::is_control)
}

/// All that are "owner/name", each once however it is written, in the order of their names without case. The first way
/// one is written is the one kept, so the place that knows the spelling best comes first.
pub fn merge<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut found = BTreeMap::new();
    for name in names {
        if name.split_once('/').is_some_and(|(o, n)| part(o) && part(n)) {
            found.entry(name.to_lowercase()).or_insert(name);
        }
    }
    found.into_values().map(String::from).collect()
}
