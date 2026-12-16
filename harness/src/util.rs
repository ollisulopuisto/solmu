//! Harness stub: the helpers the live modules use, bodies verbatim from
//! solmu src/util.rs. The real module also renders SVG icons via egui.
use crate::i18n::Locale;

pub fn duration(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

pub fn call_length(locale: Locale, seconds: u64) -> String {
    use crate::i18n::gettext;
    let (hours, minutes, seconds) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    let text = match (hours, minutes, seconds) {
        (0, 0, _) => gettext(locale, "{seconds} s"),
        (0, _, 0) => gettext(locale, "{minutes} min"),
        (0, _, _) => gettext(locale, "{minutes} min {seconds} s"),
        (_, 0, _) => gettext(locale, "{hours} h"),
        _ => gettext(locale, "{hours} h {minutes} min"),
    };
    text.replace("{hours}", &hours.to_string())
        .replace("{minutes}", &minutes.to_string())
        .replace("{seconds}", &seconds.to_string())
}
// ---- real bodies copied from solmu src/util.rs (verbatim) ----
pub fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}
pub fn phone(digits: &str) -> String {
    let digits: String = digits.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return String::new();
    }
    if let Some(formatted) = brazilian_phone(&digits).or_else(|| french_phone(&digits)) {
        return formatted;
    }
    let (country, national) = digits.split_at(country_code_len(&digits).min(digits.len()));
    let mut out = format!("+{country}");
    // Approximate national grouping: threes, with the last four together
    // rather than leaving a lone digit.
    let mut start = 0;
    while start < national.len() {
        let end = match national.len() - start {
            4 => national.len(),
            _ => (start + 3).min(national.len()),
        };
        out.push(' ');
        out.push_str(&national[start..end]);
        start = end;
    }
    out
}
fn country_code_len(digits: &str) -> usize {
    const TWO_DIGITS: [&str; 44] = [
        "20", "27", "30", "31", "32", "33", "34", "36", "39", "40", "41", "43", "44", "45", "46",
        "47", "48", "49", "51", "52", "53", "54", "55", "56", "57", "58", "60", "61", "62", "63",
        "64", "65", "66", "81", "82", "84", "86", "90", "91", "92", "93", "94", "95", "98",
    ];
    if digits.starts_with(['1', '7']) {
        1
    } else if TWO_DIGITS.iter().any(|code| digits.starts_with(code)) {
        2
    } else {
        3
    }
}
fn brazilian_phone(digits: &str) -> Option<String> {
    let national = digits.strip_prefix("55")?;
    let subscriber_len = match national.len() {
        10 | 11 => national.len() - 2,
        _ => return None,
    };
    let area = &national[..2];
    let subscriber = &national[2..2 + subscriber_len];
    let split = subscriber.len() - 4;
    Some(format!(
        "+55 ({area}) {}-{}",
        &subscriber[..split],
        &subscriber[split..]
    ))
}
fn french_phone(digits: &str) -> Option<String> {
    let (country, national) = ["33", "262", "590", "594", "596"]
        .into_iter()
        .find_map(|code| Some((code, digits.strip_prefix(code)?)))?;
    if national.len() != 9 {
        return None;
    }
    let lead = if country == "33" && !national.starts_with('8') {
        1
    } else {
        3
    };
    let mut out = format!("+{country} {}", &national[..lead]);
    for start in (lead..national.len()).step_by(2) {
        out.push(' ');
        out.push_str(&national[start..start + 2]);
    }
    Some(out)
}

/// Whether `letter` is a separate accent mark (a nonspacing mark), which
/// [`search_key`] folds away or, after a or o, reads as part of ä, ö or å.
pub fn is_accent_mark(letter: char) -> bool {
    use icu_properties::{CodePointMapDataBorrowed, props::GeneralCategory};
    use std::sync::OnceLock;

    // Nonspacing marks begin at U+0300, so ASCII never needs the table.
    // The table is cached instead of rebuilt on every call.
    static CATEGORIES: OnceLock<CodePointMapDataBorrowed<'static, GeneralCategory>> =
        OnceLock::new();
    !letter.is_ascii()
        && CATEGORIES
            .get_or_init(CodePointMapDataBorrowed::<GeneralCategory>::new)
            .get(letter)
            == GeneralCategory::NonspacingMark
}

/// The Finnish letter a decomposed `letter` and `mark` spell: a or o with a
/// diaeresis is ä or ö, a with a ring is å.
fn finnish_letter(letter: char, mark: char) -> Option<char> {
    match (letter, mark) {
        ('a' | 'A', '\u{308}') => Some('ä'),
        ('o' | 'O', '\u{308}') => Some('ö'),
        ('a' | 'A', '\u{30a}') => Some('å'),
        _ => None,
    }
}

/// Case- and accent-insensitive matching without changing displayed names.
/// Finnish ä, ö and å are letters of their own, not accented a and o: they
/// keep their identity and fold only their case, so "pää" does not match
/// "paa". Every other accent folds away: è, é, ê and ë all match e.
pub fn search_key(text: &str) -> String {
    use icu_normalizer::DecomposingNormalizerBorrowed;

    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    const NORMALIZER: DecomposingNormalizerBorrowed<'static> =
        DecomposingNormalizerBorrowed::new_nfd();

    let mut key = String::with_capacity(text.len());
    // Decomposed, every accent is a mark after its letter, whether the text
    // held ä as one character or as a and a combining diaeresis.
    let mut letters = NORMALIZER.normalize_iter(text.chars()).peekable();
    while let Some(letter) = letters.next() {
        if is_accent_mark(letter) {
            // A mark with no letter before it.
            continue;
        }
        // The marks on this letter: a diaeresis or ring on a or o makes a
        // Finnish letter (canonical order can put another mark first, as on
        // an a with a dot below), every other mark folds away.
        let mut kept = None;
        while let Some(&mark) = letters.peek() {
            if !is_accent_mark(mark) {
                break;
            }
            letters.next();
            kept = kept.or_else(|| finnish_letter(letter, mark));
        }
        // Letters decomposition leaves whole, folded as full case folding
        // does: ß becomes ss, so "Weiß" matches "WEISS" typed; the Turkish
        // dotless ı becomes i, as İ already does once its dot is stripped,
        // so "Aydın" matches "aydin" or "AYDIN" typed on any layout; and a
        // word-final ς becomes σ, so one sigma matches the other.
        match kept.unwrap_or(letter) {
            'ß' | 'ẞ' => key.push_str("ss"),
            'ı' | 'İ' => key.push('i'),
            'ς' | 'Σ' => key.push('σ'),
            letter => key.extend(letter.to_lowercase()),
        }
    }
    key
}

/// A search query folded as [`search_key`] folds the text it searches, so a
/// query typed with or without accents matches either spelling, and ä, ö
/// and å match only themselves. A lone accent folds to nothing; kept as
/// typed, it matches nothing rather than everything.
pub fn search_needle(query: &str) -> String {
    let query = query.trim();
    let key = search_key(query);
    if key.is_empty() && !query.is_empty() {
        query.to_lowercase()
    } else {
        key
    }
}
