//! Sticker search: by emoji, and by words that name an emoji.
//!
//! Stickers carry the emojis they express in their metadata. Typing 😂 finds
//! stickers tagged 😂, and typing "laugh" finds them through the emoji's name.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;

/// The same emoji with or without its presentation selector compares equal.
fn plain(emoji: &str) -> String {
    emoji.chars().filter(|c| *c != '\u{fe0f}').collect()
}

/// An emoji with its matching fields ready: the name lowercased once, not
/// on every search keystroke.
struct NamedEmoji {
    name: String,
    shortcodes: Vec<&'static str>,
    plain: String,
}

/// Every known emoji, indexed once for the app's lifetime.
fn named_index() -> &'static [NamedEmoji] {
    static INDEX: OnceLock<Vec<NamedEmoji>> = OnceLock::new();
    INDEX.get_or_init(|| {
        emojis::iter()
            .map(|emoji| NamedEmoji {
                name: emoji.name().to_lowercase(),
                shortcodes: emoji.shortcodes().collect(),
                plain: plain(emoji.as_str()),
            })
            .collect()
    })
}

/// Emojis a search term names: the emoji itself, or every emoji whose name
/// or shortcode contains the word.
fn named_emojis(word: &str) -> HashSet<String> {
    let mut found = HashSet::new();
    if let Some(emoji) = emojis::get(word) {
        found.insert(plain(emoji.as_str()));
        return found;
    }
    let word = word.to_lowercase();
    if word.chars().count() < 2 {
        return found;
    }
    for emoji in named_index() {
        let named =
            emoji.name.contains(&word) || emoji.shortcodes.iter().any(|code| code.contains(&word));
        if named {
            found.insert(emoji.plain.clone());
        }
    }
    found
}

/// Where a search looks: the picker's lists and each sticker's emojis.
pub struct Library<'a> {
    pub recent: &'a [PathBuf],
    pub favorites: &'a [PathBuf],
    pub received: &'a [PathBuf],
    pub emojis: &'a HashMap<PathBuf, Vec<String>>,
}

/// Stickers matching `query`, favorites and recent ones first, received ones
/// last, each once.
pub fn search(library: &Library<'_>, query: &str) -> Vec<PathBuf> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    use unicode_segmentation::UnicodeSegmentation;
    // Every word or emoji in the query must be matched by the sticker.
    let terms: Vec<HashSet<String>> = query
        .split_whitespace()
        .flat_map(|word| {
            if emojis::get(word).is_some() || word.chars().all(|c| !c.is_alphanumeric()) {
                word.graphemes(true).map(named_emojis).collect::<Vec<_>>()
            } else {
                vec![named_emojis(word)]
            }
        })
        .collect();
    let tagged = |path: &PathBuf| {
        let emojis: HashSet<String> = library
            .emojis
            .get(path)
            .into_iter()
            .flatten()
            .map(|emoji| plain(emoji))
            .collect();
        !emojis.is_empty()
            && !terms.is_empty()
            && terms
                .iter()
                .all(|term| term.iter().any(|emoji| emojis.contains(emoji)))
    };
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let everything = library
        .favorites
        .iter()
        .chain(library.recent)
        .chain(library.received);
    for path in everything {
        if tagged(path) && seen.insert(path.clone()) {
            found.push(path.clone());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library_search(query: &str) -> Vec<String> {
        let emojis: HashMap<PathBuf, Vec<String>> = [
            ("/fav/laugh.webp", vec!["😂"]),
            ("/fav/love.webp", vec!["❤️", "😍"]),
            ("/received/duck.webp", vec!["🦆", "😂"]),
            ("/recent/frog.webp", vec!["🐸"]),
            ("/received/cat.webp", vec!["🐱"]),
            ("/received/poop.webp", vec!["💩"]),
        ]
        .into_iter()
        .map(|(path, emojis)| {
            (
                PathBuf::from(path),
                emojis.into_iter().map(str::to_owned).collect(),
            )
        })
        .collect();
        let favorites = [
            PathBuf::from("/fav/laugh.webp"),
            PathBuf::from("/fav/love.webp"),
        ];
        let recent = [
            PathBuf::from("/recent/frog.webp"),
            PathBuf::from("/fav/laugh.webp"),
        ];
        let received = [
            PathBuf::from("/received/cat.webp"),
            PathBuf::from("/received/poop.webp"),
            PathBuf::from("/received/duck.webp"),
        ];
        search(
            &Library {
                recent: &recent,
                favorites: &favorites,
                received: &received,
                emojis: &emojis,
            },
            query,
        )
        .into_iter()
        .map(|path| path.display().to_string())
        .collect()
    }

    #[test]
    fn an_emoji_finds_the_stickers_tagged_with_it_once() {
        assert_eq!(
            library_search("😂"),
            vec!["/fav/laugh.webp", "/received/duck.webp"]
        );
        // The heart matches with or without its presentation selector.
        assert_eq!(library_search("❤"), vec!["/fav/love.webp"]);
    }

    #[test]
    fn a_word_finds_stickers_through_the_emoji_it_names() {
        assert_eq!(library_search("frog"), vec!["/recent/frog.webp"]);
        assert_eq!(library_search("DUCK"), vec!["/received/duck.webp"]);
        assert!(library_search("   ").is_empty());
        assert!(library_search("zzzz").is_empty());
    }

    #[test]
    fn a_sticker_only_in_received_is_found() {
        assert_eq!(library_search("🐱"), vec!["/received/cat.webp"]);
    }

    /// "poop" is a shortcode for 💩 but absent from its name ("pile of
    /// poo"): the match has to come from the indexed shortcodes, not the
    /// lowercased name.
    #[test]
    fn a_shortcode_word_finds_the_emoji_it_abbreviates() {
        assert_eq!(library_search("poop"), vec!["/received/poop.webp"]);
    }
}
