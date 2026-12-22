//! Small text helpers used when turning source descriptions into safe JSON.
//!
//! The catalog stores plain text only: HTML tags are stripped, common entities
//! decoded, whitespace collapsed, and descriptions truncated on a character
//! boundary.

/// Maximum number of characters kept in a catalog description.
pub const DESCRIPTION_MAX_CHARS: usize = 360;

/// Strips HTML tags, decodes common entities, and collapses whitespace.
#[must_use]
pub fn strip_markup(input: &str) -> String {
    let mut without_breaks = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = find_ascii_case_insensitive(rest, "<br") {
        without_breaks.push_str(&rest[..start]);
        let after = &rest[start..];
        if let Some(end) = after.find('>') {
            without_breaks.push(' ');
            rest = &after[end + 1..];
        } else {
            rest = after;
            break;
        }
    }
    without_breaks.push_str(rest);

    let mut stripped = String::with_capacity(without_breaks.len());
    let mut in_tag = false;
    for ch in without_breaks.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => stripped.push(ch),
            _ => {}
        }
    }
    let decoded = decoded_entities(&stripped);
    decoded
        .chars()
        .filter(|ch| !matches!(ch, '<' | '>'))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn find_ascii_case_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    let haystack_bytes = haystack.as_bytes();
    let needle_bytes = needle.as_bytes();
    if needle_bytes.is_empty() || haystack_bytes.len() < needle_bytes.len() {
        return None;
    }
    (0..=haystack_bytes.len() - needle_bytes.len()).find(|&idx| {
        haystack_bytes[idx..idx + needle_bytes.len()].eq_ignore_ascii_case(needle_bytes)
    })
}

fn decoded_entities(input: &str) -> String {
    input
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

/// Truncates a string to at most `max_chars` characters, appending `...`.
#[must_use]
pub fn truncate_chars(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        return input.to_owned();
    }
    if max_chars <= 3 {
        return input.chars().take(max_chars).collect();
    }
    let mut output: String = input.chars().take(max_chars - 3).collect();
    output.push_str("...");
    output
}

/// Converts an optional source description to bounded plain text.
#[must_use]
pub fn plain_description(input: Option<&str>) -> Option<String> {
    let raw = input?;
    let cleaned = strip_markup(raw);
    if cleaned.is_empty() {
        return None;
    }
    Some(truncate_chars(&cleaned, DESCRIPTION_MAX_CHARS))
}

#[cfg(test)]
mod tests {
    use super::{plain_description, strip_markup, truncate_chars};

    #[test]
    fn strips_tags_breaks_and_entities() {
        let raw =
            "<span style='color:#fff'>Bold</span><br/><br/>Second &amp; line&nbsp;here <i>ok</i>";
        assert_eq!(strip_markup(raw), "Bold Second & line here ok");
    }

    #[test]
    fn strips_unclosed_tags_to_safe_plain_text() {
        assert_eq!(strip_markup("hello <b>world"), "hello world");
        assert_eq!(strip_markup("hello <b"), "hello");
        assert_eq!(
            strip_markup("<i>> Attempting</i> &lt;ok&gt;"),
            "Attempting ok"
        );
    }

    #[test]
    fn truncates_on_character_boundaries() {
        let input = "abcdefghij";
        assert_eq!(truncate_chars(input, 10), input);
        assert_eq!(truncate_chars(input, 5), "ab...");
        assert_eq!(truncate_chars("żółćżółć", 4), "ż...");
        assert_eq!(truncate_chars("abcdef", 2), "ab");
    }

    #[test]
    fn plain_description_drops_empty_values() {
        assert_eq!(plain_description(None), None);
        assert_eq!(plain_description(Some("<br/>  ")), None);
        let long = "word ".repeat(200);
        let bounded = plain_description(Some(&long)).unwrap();
        assert_eq!(bounded.chars().count(), super::DESCRIPTION_MAX_CHARS);
        assert!(bounded.ends_with("..."));
    }
}
