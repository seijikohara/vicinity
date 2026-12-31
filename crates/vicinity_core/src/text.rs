//! Prepares the texts of other devices for the window.

/// Shortens a text of a device to `longest` characters, and removes characters
/// without a visible form. Returns `None` if the bytes were no text.
pub(crate) fn clean(text: &str, longest: usize) -> Option<String> {
    let is_harmful = |character: char| {
        matches!(character,
            // These characters reverse the order of the texts around them.
            '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let text: String = text
        .chars()
        .filter(|character| !is_harmful(*character))
        // A control character, such as a line break, separates two words.
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    let words: Vec<_> = text.split_whitespace().collect();
    let text = words.join(" ");
    let count = text.chars().count();
    let invalid = text.matches(char::REPLACEMENT_CHARACTER).count();
    if count == 0 || invalid * 4 > count {
        return None;
    }
    Some(if count > longest {
        let start: String = text.chars().take(longest - 1).collect();
        start + "…"
    } else {
        text
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_the_texts_of_a_device() {
        let clean = |text: &str| clean(text, 200);
        assert_eq!(
            clean("a\u{1b}[31m\u{202e}b\0\r\n c").as_deref(),
            Some("a [31mb c")
        );
        assert_eq!(clean(" \u{200b}\n"), None);
        let long = clean(&"é".repeat(500)).unwrap();
        assert_eq!(long.chars().count(), 200);
        assert!(long.ends_with('…'));
    }
}
