//! Shared local chat-name search data: the names a chat is found by. The
//! displayed title is [`crate::app::App::chat_title`]; the names here only
//! widen what a search matches.

/// Longest name kept, in characters.
pub const NAME_LIMIT: usize = 80;
/// Most other names kept for one chat.
pub const OTHER_NAMES_LIMIT: usize = 20;

/// One line of searchable text per name, the first being `title`.
pub fn terms(title: &str, members: impl IntoIterator<Item = String>) -> String {
    let mut text = title.to_owned();
    for name in members {
        if !name.trim().is_empty() {
            text.push('\n');
            text.push_str(&name);
        }
    }
    text
}

/// A typed name as it is kept: trimmed, on one line, at most
/// [`NAME_LIMIT`] characters; `None` when nothing is left.
pub fn clean(name: &str) -> Option<String> {
    let name: String = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(NAME_LIMIT)
        .collect();
    (!name.is_empty()).then_some(name)
}

/// Adds `name` to `names` unless the same name, in any case or accent, is
/// there already or the list is full. Returns whether it was added.
pub fn add(names: &mut Vec<String>, name: String) -> bool {
    let key = crate::util::search_key(&name);
    if names.len() >= OTHER_NAMES_LIMIT
        || names
            .iter()
            .any(|kept| crate::util::search_key(kept) == key)
    {
        return false;
    }
    names.push(name);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_group_matches_full_member_names_not_just_its_subject() {
        let searchable = terms(
            "Weekend plans",
            ["Hanna Mäkinen".into(), "Lauri Ojanen".into()],
        );
        assert!(searchable.contains("Hanna Mäkinen"));
        assert!(searchable.contains("Lauri Ojanen"));
        assert!(searchable.starts_with("Weekend plans"));
    }

    #[test]
    fn a_name_is_trimmed_to_one_line_and_blank_is_none() {
        assert_eq!(clean("  vikis \n ").as_deref(), Some("vikis"));
        assert_eq!(clean("turva\ttila").as_deref(), Some("turva tila"));
        assert_eq!(clean(" \n\t "), None);
        assert_eq!(clean(&"x".repeat(200)).unwrap().chars().count(), NAME_LIMIT);
    }

    #[test]
    fn the_same_name_in_another_case_or_accent_is_added_once() {
        let mut names = Vec::new();
        assert!(add(&mut names, "Häiriötilanne".into()));
        assert!(!add(&mut names, "HÄIRIÖTILANNE".into()));
        assert!(!add(&mut names, "Ha\u{308}irio\u{308}tilanne".into()));
        assert!(add(&mut names, "Crème".into()));
        assert!(!add(&mut names, "CRÉME".into()));
        // Without its dots it is another word, so it is another name.
        assert!(add(&mut names, "HAIRIOTILANNE".into()));
        assert_eq!(names, ["Häiriötilanne", "Crème", "HAIRIOTILANNE"]);
    }
}
