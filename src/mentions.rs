//! Mentioning everyone in a group.
//!
//! The message body keeps the visible token `@all`. A localized word, such
//! as `@todos`, is only a way to type it: the composer rewrites that word to
//! `@all` when the sender is allowed to mention everyone. Bit 1 of
//! `ContextInfo.non_jid_mentions` is what notifies the group. The stored
//! mention id is [`ALL_ID`], which is not a JID.

use crate::i18n::{self, Locale};
use crate::model::MentionRef;

/// Visible token, without the `@`. Case-sensitive on the wire.
pub const ALL_USER: &str = "all";
/// Stored mention id. It has no `@`, so it is never parsed as a chat.
pub const ALL_ID: &str = "mention-all";
/// At this size and below, every member who can post may mention everyone.
pub const OPEN_LIMIT: usize = 32;

/// The mention row stored for `@all`.
pub fn everyone_ref() -> MentionRef {
    MentionRef {
        user: ALL_USER.to_owned(),
        id: ALL_ID.to_owned(),
    }
}

/// Recognizes a stored everyone mention by its reserved id.
pub fn is_everyone(mention: &MentionRef) -> bool {
    mention.id == ALL_ID
}

/// Whether a stored mention names us, under any id we go by (`ours`: the
/// phone number and the privacy id), or everyone.
pub fn names_us(mention: &MentionRef, ours: &[&str]) -> bool {
    is_everyone(mention)
        || ours.contains(&mention.id.as_str())
        || ours
            .iter()
            .any(|id| id.split('@').next() == Some(mention.user.as_str()))
}

/// Where a mention link of a Beeper message points, up to the person's id.
const LINK: &str = "https://matrix.to/#/";

/// `text` as Beeper takes it: each `@name` of `mentions` becomes a Markdown
/// link to the person, which Beeper turns into a mention. Code stays as typed.
pub fn with_links(text: &str, mentions: &[MentionRef]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(next) = text[at..].chars().next() {
        if next == '`' {
            let end = code_end(text, at);
            out.push_str(&text[at..end]);
            at = end;
            continue;
        }
        let named = (next == '@' && boundary_before(text, at))
            .then(|| {
                mentions
                    .iter()
                    .filter(|mention| linkable(&mention.id) && !mention.user.is_empty())
                    .filter(|mention| {
                        text[at + 1..].starts_with(&mention.user)
                            && boundary_after(text, at + 1 + mention.user.len())
                    })
                    .max_by_key(|mention| mention.user.len())
            })
            .flatten();
        if let Some(mention) = named {
            out.push('[');
            for character in mention.user.chars() {
                if character.is_ascii_punctuation() {
                    out.push('\\');
                }
                out.push(character);
            }
            out.push_str("](");
            out.push_str(LINK);
            out.push_str(&mention.id);
            out.push(')');
            at += 1 + mention.user.len();
        } else {
            out.push(next);
            at += next.len_utf8();
        }
    }
    out
}

/// The other way round: a text made by [`with_links`] as its writer saw it,
/// and the people it mentions.
pub fn without_links(text: &str) -> (String, Vec<MentionRef>) {
    let mut out = String::with_capacity(text.len());
    let mut mentions: Vec<MentionRef> = Vec::new();
    let mut at = 0;
    while let Some(next) = text[at..].chars().next() {
        if next == '`' {
            let end = code_end(text, at);
            out.push_str(&text[at..end]);
            at = end;
        } else if next == '['
            && let Some((mention, end)) = link_at(text, at)
        {
            out.push('@');
            out.push_str(&mention.user);
            if !mentions.contains(&mention) {
                mentions.push(mention);
            }
            at = end;
        } else {
            out.push(next);
            at += next.len_utf8();
        }
    }
    (out, mentions)
}

/// The mention link whose `[` is at `at`, and where it ends.
fn link_at(text: &str, at: usize) -> Option<(MentionRef, usize)> {
    let mut user = String::new();
    let mut characters = text[at + 1..].char_indices();
    let label_end = loop {
        match characters.next()? {
            (_, '\\') => user.push(characters.next()?.1),
            (end, ']') => break at + 1 + end,
            (_, '[' | '\n') => return None,
            (_, character) => user.push(character),
        }
    };
    let id = text[label_end + 1..]
        .strip_prefix('(')?
        .strip_prefix(LINK)?;
    let id = &id[..id.find(')')?];
    let end = label_end + 2 + LINK.len() + id.len() + 1;
    let id = id.to_owned();
    linkable(&id).then_some((MentionRef { user, id }, end))
}

/// Whether an id can stand in a link as it is. Beeper's ids can.
fn linkable(id: &str) -> bool {
    id.len() > 1
        && id.starts_with('@')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "@:._=-/+".contains(c))
}

/// Where the code that opens with the backticks at `at` ends, or where they
/// end when nothing closes them.
fn code_end(text: &str, at: usize) -> usize {
    let run = |from: usize| text[from..].bytes().take_while(|b| *b == b'`').count();
    let ticks = run(at);
    let mut from = at + ticks;
    while let Some(next) = text[from..].find('`') {
        let found = run(from + next);
        from += next + found;
        if found == ticks {
            return from;
        }
    }
    at + ticks
}

/// Appends the everyone mention once.
pub fn push_everyone(mentions: &mut Vec<MentionRef>) {
    if !mentions.iter().any(is_everyone) {
        mentions.push(everyone_ref());
    }
}

/// One-word alias for the interface language. English is `all`.
///
/// A translation with a space, or an empty one, is ignored: the composer
/// would otherwise rewrite ordinary words.
pub fn everyone_alias(locale: Locale) -> String {
    // Translators: one word, no spaces. The word after @ that mentions everyone.
    let alias = i18n::pgettext(locale, "mention", "all");
    let alias = alias.trim();
    if alias.is_empty() || alias.chars().any(char::is_whitespace) {
        ALL_USER.to_owned()
    } else {
        alias.to_owned()
    }
}

/// Whether `text` contains the wire token `@all` on its own.
pub fn has_everyone_token(text: &str) -> bool {
    text.char_indices()
        .any(|(at, character)| character == '@' && everyone_token_end(text, at).is_some())
}

/// End byte of an `@all` token whose `@` is at `at`.
pub fn everyone_token_end(text: &str, at: usize) -> Option<usize> {
    token_end(text, at, ALL_USER, false)
}

/// Rewrites each bounded localized alias to `@all`.
///
/// The alias match ignores case (`@Todos` becomes `@all`). The English alias
/// does not rewrite `@ALL`: only the exact wire token counts. Returns whether
/// a real `@all` token is present afterwards.
pub fn rewrite_alias(text: &mut String, alias: &str) -> bool {
    let alias = alias.trim();
    if !alias.is_empty()
        && !alias.eq_ignore_ascii_case(ALL_USER)
        && !alias.chars().any(char::is_whitespace)
    {
        let mut out = String::with_capacity(text.len());
        let mut skip_until = 0;
        for (at, character) in text.char_indices() {
            if at < skip_until {
                continue;
            }
            if character == '@'
                && let Some(end) = token_end(text, at, alias, true)
            {
                out.push_str("@all");
                skip_until = end;
                continue;
            }
            out.push(character);
        }
        *text = out;
    }
    has_everyone_token(text)
}

/// Whether the composer query should offer everyone.
///
/// An empty query matches, and so does a prefix of `all` or of `alias`.
pub fn everyone_query_matches(query: &str, alias: &str) -> bool {
    let typed = query.trim().trim_start_matches('@');
    let query = crate::util::search_needle(typed);
    query.is_empty()
        || ALL_USER.starts_with(&query)
        || crate::util::search_key(alias).starts_with(&query)
}

fn token_end(text: &str, at: usize, token: &str, ignore_case: bool) -> Option<usize> {
    if !text.get(at..)?.starts_with('@') || !boundary_before(text, at) {
        return None;
    }
    let rest = text.get(at + 1..)?;
    let len = if ignore_case {
        starts_with_ignore_case(rest, token)?
    } else if rest.starts_with(token) {
        token.len()
    } else {
        return None;
    };
    let end = at + 1 + len;
    boundary_after(text, end).then_some(end)
}

/// Characters that keep an `@` from starting a mention, matching the wire
/// rule: ASCII letters and digits, plus `_ @ . + -`.
fn boundary_before(text: &str, at: usize) -> bool {
    text[..at].chars().next_back().is_none_or(|prev| {
        !prev.is_ascii_alphanumeric() && !matches!(prev, '_' | '@' | '.' | '+' | '-')
    })
}

/// A following letter, digit, or `_` continues the token, so `@alligator`
/// and `@all_more` stay ordinary text. Other scripts count too, which keeps
/// a localized word from swallowing the next character.
fn boundary_after(text: &str, end: usize) -> bool {
    text[end..]
        .chars()
        .next()
        .is_none_or(|next| next != '_' && !next.is_alphanumeric())
}

fn starts_with_ignore_case(text: &str, alias: &str) -> Option<usize> {
    let mut chars = text.chars();
    let mut bytes = 0;
    for expected in alias.chars() {
        let found = chars.next()?;
        if !same_letter(expected, found) {
            return None;
        }
        bytes += found.len_utf8();
    }
    Some(bytes)
}

fn same_letter(left: char, right: char) -> bool {
    left == right || left.to_lowercase().eq(right.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(user: &str, id: &str) -> MentionRef {
        MentionRef {
            user: user.into(),
            id: id.into(),
        }
    }

    #[test]
    fn a_named_person_is_a_link_and_back() {
        let ann = named("Ann", "@discord_1:synthetic");
        let anna = named("Anna B. [x]", "@signal_a-b=2f:local.synthetic");
        let people = [ann.clone(), anna.clone()];
        let text = "@Ann, *@Anna B. [x]* and @Ann";
        let sent = with_links(text, &people);
        assert_eq!(
            sent,
            "[Ann](https://matrix.to/#/@discord_1:synthetic), \
             *[Anna B\\. \\[x\\]](https://matrix.to/#/@signal_a-b=2f:local.synthetic)* and \
             [Ann](https://matrix.to/#/@discord_1:synthetic)"
        );
        assert_eq!(without_links(&sent), (text.to_owned(), vec![ann, anna]));
    }

    #[test]
    fn only_a_picked_name_on_its_own_is_a_link() {
        let ann = [named("Ann", "@discord_1:synthetic")];
        for text in [
            "@Anna and @Bob",
            "mail@Ann",
            "`@Ann` and ```\n@Ann\n```",
            "[Ann](https://example.org/)",
            "[a [b](",
            "``",
            "",
        ] {
            assert_eq!(with_links(text, &ann), text);
            assert_eq!(without_links(text), (text.to_owned(), vec![]));
        }
        assert_eq!(
            with_links("a ` tick, @Ann", &ann),
            "a ` tick, [Ann](https://matrix.to/#/@discord_1:synthetic)"
        );
        for id in ["3585@s.whatsapp.net", "@a) [b](https://example.org", "@"] {
            assert_eq!(with_links("@Ann", &[named("Ann", id)]), "@Ann");
        }
    }

    #[test]
    fn a_mention_names_us_by_number_by_privacy_id_or_as_everyone() {
        let mention = |user: &str, id: &str| MentionRef {
            user: user.into(),
            id: id.into(),
        };
        let ours = ["15550001111@s.whatsapp.net", "98765@lid"];
        assert!(names_us(&mention("x", "15550001111@s.whatsapp.net"), &ours));
        assert!(names_us(&mention("98765", "unresolved"), &ours));
        assert!(names_us(&everyone_ref(), &ours));
        assert!(names_us(&everyone_ref(), &[]));
        let other = mention("15550002222", "15550002222@s.whatsapp.net");
        assert!(!names_us(&other, &ours));
        assert!(!names_us(&mention("15550001111", ours[0]), &[]));
    }

    #[test]
    fn the_wire_token_is_a_whole_word() {
        assert!(has_everyone_token("Hello @all"));
        assert!(has_everyone_token("@all"));
        assert!(has_everyone_token("(@all)"));
        assert!(has_everyone_token("see @all."));
        assert!(!has_everyone_token("@alligator"));
        assert!(!has_everyone_token("mail@all.com"));
        assert!(!has_everyone_token("me@all.com"));
        assert!(!has_everyone_token("@all_"));
        assert!(!has_everyone_token("@all1"));
        assert!(!has_everyone_token(".@all"));
        assert!(!has_everyone_token("@ALL"));
        assert!(!has_everyone_token("@All"));
    }

    #[test]
    fn a_localized_alias_becomes_the_wire_token() {
        let mut text = "oi @todos e @Todos, nao mail@todos.com nem @todosX".to_owned();
        assert!(rewrite_alias(&mut text, "todos"));
        assert_eq!(text, "oi @all e @all, nao mail@todos.com nem @todosX");

        let mut english = "@ALL stays, and so does @todos".to_owned();
        assert!(!rewrite_alias(&mut english, "all"));
        assert_eq!(english, "@ALL stays, and so does @todos");

        let mut already = "ping @all".to_owned();
        assert!(rewrite_alias(&mut already, "todos"));
        assert_eq!(already, "ping @all");
    }

    #[test]
    fn the_picker_query_matches_either_word() {
        assert!(everyone_query_matches("", "todos"));
        assert!(everyone_query_matches("a", "todos"));
        assert!(everyone_query_matches("all", "todos"));
        assert!(everyone_query_matches("t", "todos"));
        assert!(everyone_query_matches("Todos", "todos"));
        assert!(everyone_query_matches("@to", "todos"));
        assert!(!everyone_query_matches("tom", "todos"));
        assert!(!everyone_query_matches("todosa", "todos"));
        assert!(everyone_query_matches("PÄI", "päivä"));
        assert!(!everyone_query_matches("pai", "päivä"));
        assert!(!everyone_query_matches("PÄI", "paiva"));
        assert!(everyone_query_matches("tôd", "todos"));
        assert!(everyone_query_matches("strass", "straße"));
        assert!(everyone_query_matches("所", "所有人"));
        assert!(!everyone_query_matches("人", "所有人"));
    }

    #[test]
    fn aliases_come_from_the_catalog() {
        assert_eq!(everyone_alias(Locale::English), "all");
        assert_eq!(everyone_alias(Locale::PortugueseBrazil), "todos");
        assert_eq!(everyone_alias(Locale::German), "alle");
        assert_eq!(everyone_alias(Locale::Spanish), "todos");
        assert_eq!(everyone_alias(Locale::Italian), "tutti");
        assert_eq!(everyone_alias(Locale::French), "tous");
        assert_eq!(everyone_alias(Locale::Russian), "все");
        assert_eq!(everyone_alias(Locale::ChineseSimplified), "所有人");
        assert_eq!(everyone_alias(Locale::ChineseTraditional), "所有人");
        assert_eq!(everyone_alias(Locale::Turkish), "herkes");
        assert_eq!(everyone_alias(Locale::Indonesian), "semua");
    }
}
