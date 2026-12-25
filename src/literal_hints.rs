/// Remove only bridge literal-marker hints, preserving native separators.
/// Borrow ordinary text so unhinted search keeps its allocation-free path.
pub fn without_literal_hints(text: &str) -> std::borrow::Cow<'_, str> {
    if !["*\u{2063}", "_\u{2063}", "~\u{2063}", "`\u{2063}"]
        .iter()
        .any(|pair| text.contains(pair))
    {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        out.push(ch);
        if matches!(ch, '*' | '_' | '~' | '`') && chars.peek() == Some(&'\u{2063}') {
            chars.next();
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Bare fences close a block. A single language token is opening metadata,
/// never code content. Do not consume WhatsApp's inline ```text``` form.
pub fn opens_fence(line: &str) -> bool {
    let Some(info) = line.trim().strip_prefix("```") else {
        return false;
    };
    info.is_empty()
        || info
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '#' | '.'))
}

/// The content after a line's quote marker, or None for an unquoted line.
fn quoted(line: &str) -> Option<&str> {
    line.strip_prefix("> ").or_else(|| line.strip_prefix('>'))
}

/// Quote lines as they should read, for the bridge mapper and the
/// renderer alike. Blank quote lines at a quote's edges carry nothing and
/// go; a run of blank lines inside a quote, or right before or after one,
/// becomes one, and none stays between a quote and either end of the
/// text. Fenced code is never touched. Text with nothing left after
/// tidying stays as it was.
pub fn tidy_quotes(text: &str) -> std::borrow::Cow<'_, str> {
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Other,
        Blank,
        Quote { empty: bool },
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let mut in_block = false;
    let kinds: Vec<Kind> = lines
        .iter()
        .map(|line| {
            let trimmed = line.trim_end();
            if trimmed.trim() == "```" || (!in_block && opens_fence(trimmed)) {
                in_block = !in_block;
                return Kind::Other;
            }
            if in_block {
                Kind::Other
            } else if let Some(rest) = quoted(line) {
                Kind::Quote {
                    empty: rest.trim().is_empty(),
                }
            } else if line.trim().is_empty() {
                Kind::Blank
            } else {
                Kind::Other
            }
        })
        .collect();
    if !kinds.iter().any(|kind| matches!(kind, Kind::Quote { .. })) {
        return std::borrow::Cow::Borrowed(text);
    }
    let filled = |index: usize| kinds.get(index) == Some(&Kind::Quote { empty: false });
    let mut keep = vec![true; lines.len()];
    let mut start = 0;
    while start < lines.len() {
        let kind = kinds[start];
        let mut end = start + 1;
        while end < lines.len()
            && (kinds[end] == kind
                || (matches!(kind, Kind::Quote { .. }) && matches!(kinds[end], Kind::Quote { .. })))
        {
            end += 1;
        }
        match kind {
            Kind::Quote { .. } => {
                let first = (start..end).find(|&index| filled(index));
                let last = (start..end).rev().find(|&index| filled(index));
                for index in start..end {
                    if kinds[index] == (Kind::Quote { empty: true }) {
                        keep[index] = match (first, last) {
                            (Some(first), Some(last)) => {
                                first < index && index < last && filled(index - 1)
                            }
                            _ => false,
                        };
                    }
                }
            }
            Kind::Blank => {
                let touches = |index: Option<usize>| {
                    index.is_some_and(|index| matches!(kinds[index], Kind::Quote { .. }))
                };
                let before = start.checked_sub(1);
                let after = (end < lines.len()).then_some(end);
                if touches(before) || touches(after) {
                    // One break between a quote and other text; none
                    // between a quote and either end of the message.
                    let edge = before.is_none() || after.is_none();
                    let from = if edge { start } else { start + 1 };
                    for slot in &mut keep[from..end] {
                        *slot = false;
                    }
                }
            }
            Kind::Other => {}
        }
        start = end;
    }
    let mut out = String::with_capacity(text.len());
    let mut wrote = false;
    for (index, line) in lines.iter().enumerate() {
        if !keep[index] {
            continue;
        }
        if wrote {
            out.push('\n');
        }
        wrote = true;
        out.push_str(line);
    }
    if out.trim().is_empty() {
        return std::borrow::Cow::Borrowed(text);
    }
    std::borrow::Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_separator_that_protects_a_marker_is_removed() {
        assert_eq!(
            without_literal_hints("run_\u{2063}widths *\u{2063}literal*\u{2063}"),
            "run_widths *literal*"
        );
        assert_eq!(without_literal_hints("a\u{2063}b"), "a\u{2063}b");
        assert_eq!(
            without_literal_hints("a\u{2063}b *\u{2063}c"),
            "a\u{2063}b *c"
        );
    }
}
