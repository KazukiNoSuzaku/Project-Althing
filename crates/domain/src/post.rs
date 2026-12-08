//! Post value types and text rules.

use crate::validation::ValidationError;

/// Most images one post can carry.
pub const MAX_IMAGES_PER_POST: usize = 4;
/// Most posts one thread (a chain written in one go) can contain.
pub const MAX_POSTS_PER_THREAD: usize = 25;
/// Mentions beyond this many are kept as text but not linked or notified.
pub const MAX_MENTIONS_PER_POST: usize = 10;
/// Hashtags beyond this many are kept as text but not indexed.
pub const MAX_HASHTAGS_PER_POST: usize = 10;
/// The longest hashtag, in characters (after the `#`).
pub const MAX_HASHTAG_CHARS: usize = 64;

/// The text of a post: at most 300 characters and 25 lines, trimmed.
/// It may be empty, but only when the post has images (checked by
/// [`PostBody::parse`]'s caller through `has_media`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostBody(String);

impl PostBody {
    pub const MAX_CHARS: usize = 300;
    pub const MAX_LINES: usize = 25;

    pub fn parse(input: &str, has_media: bool) -> Result<Self, ValidationError> {
        let value = trim_post(input);
        if value.is_empty() && !has_media {
            return Err(ValidationError::new(
                "body",
                "Write something or add a photo.",
            ));
        }
        if value.chars().count() > Self::MAX_CHARS {
            return Err(ValidationError::new(
                "body",
                format!("Posts can be at most {} characters.", Self::MAX_CHARS),
            ));
        }
        if value.lines().count() > Self::MAX_LINES {
            return Err(ValidationError::new(
                "body",
                format!("Posts can be at most {} lines.", Self::MAX_LINES),
            ));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }
}

/// Trims surrounding whitespace and collapses runs of more than one blank
/// line, so a post can't be stretched with empty space.
fn trim_post(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut blank_run = 0;
    for line in input.trim().lines() {
        let line = line.trim_end();
        if line.is_empty() {
            blank_run += 1;
            if blank_run > 1 {
                continue;
            }
        } else {
            blank_run = 0;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
    }
    out
}

/// Image description for screen readers: at most 1,000 characters.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AltText(String);

impl AltText {
    pub const MAX_CHARS: usize = 1000;

    pub fn parse(input: &str) -> Result<Self, ValidationError> {
        let value = input.trim();
        if value.chars().count() > Self::MAX_CHARS {
            return Err(ValidationError::new(
                "alt",
                format!(
                    "Descriptions can be at most {} characters.",
                    Self::MAX_CHARS
                ),
            ));
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The usernames mentioned in `text` as `@name`, lowercased, deduplicated, in
/// order of first appearance, at most [`MAX_MENTIONS_PER_POST`].
///
/// A mention must start the text or follow a character that can't be part of
/// a username or email address, so `me@example.com` isn't a mention.
#[must_use]
pub fn extract_mentions(text: &str) -> Vec<String> {
    let is_name_char = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut found: Vec<String> = Vec::new();
    let mut previous: Option<char> = None;
    let mut chars = text.char_indices().peekable();

    while let Some((index, c)) = chars.next() {
        let starts_mention =
            c == '@' && previous.is_none_or(|p| !is_name_char(p) && p != '@' && p != '.');
        previous = Some(c);
        if !starts_mention {
            continue;
        }
        let start = index + 1;
        let mut end = start;
        while let Some(&(i, next)) = chars.peek() {
            if !is_name_char(next) {
                break;
            }
            end = i + next.len_utf8();
            previous = Some(next);
            chars.next();
        }
        let name = &text[start..end];
        if (3..=20).contains(&name.len()) {
            let name = name.to_ascii_lowercase();
            if !found.contains(&name) {
                found.push(name);
                if found.len() == MAX_MENTIONS_PER_POST {
                    break;
                }
            }
        }
    }
    found
}

/// The hashtags in `text` (`#rust`, `#café`, `#web_dev`), lowercased,
/// without the `#`, deduplicated, in order, at most [`MAX_HASHTAGS_PER_POST`].
///
/// Matches the frontend's rule: a tag starts the text or follows a character
/// that isn't a letter, digit, `_`, `#` or `&` (so `C#` and `&#39;` aren't
/// tags), runs over letters, digits and `_`, and isn't only digits (`#1`).
#[must_use]
pub fn extract_hashtags(text: &str) -> Vec<String> {
    let is_tag_char = |c: char| c.is_alphanumeric() || c == '_';
    let mut found: Vec<String> = Vec::new();
    let mut previous: Option<char> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let starts_tag =
            c == '#' && previous.is_none_or(|p| !is_tag_char(p) && p != '#' && p != '&');
        previous = Some(c);
        if !starts_tag {
            continue;
        }
        let mut tag = String::new();
        while let Some(&next) = chars.peek() {
            if !is_tag_char(next) {
                break;
            }
            tag.push(next);
            previous = Some(next);
            chars.next();
        }
        let length = tag.chars().count();
        if (1..=MAX_HASHTAG_CHARS).contains(&length) && !tag.chars().all(|c| c.is_ascii_digit()) {
            let tag = tag.to_lowercase();
            if !found.contains(&tag) {
                found.push(tag);
                if found.len() == MAX_HASHTAGS_PER_POST {
                    break;
                }
            }
        }
    }
    found
}

/// Longest link that gets a preview.
pub const MAX_LINK_CHARS: usize = 2048;

/// The first `http(s)://` link in `text`, as the frontend links it: up to
/// whitespace or `<`, without sentence punctuation stuck to its end.
#[must_use]
pub fn extract_first_link(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let start = match (lower.find("https://"), lower.find("http://")) {
        (Some(a), Some(b)) => a.min(b),
        (a, b) => a.or(b)?,
    };
    let rest = &text[start..];
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '<')
        .unwrap_or(rest.len());
    let link =
        rest[..end].trim_end_matches(['.', ',', '!', '?', ';', ':', '\'', '"', ')', ']', '>']);
    let scheme_only = link.ends_with("://");
    (!scheme_only && link.len() <= MAX_LINK_CHARS).then(|| link.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_is_trimmed_and_blank_lines_collapsed() {
        let body = PostBody::parse("  hello\n\n\n\nworld  \n", false).expect("valid");
        assert_eq!(body.as_str(), "hello\n\nworld");
    }

    #[test]
    fn empty_body_needs_media() {
        assert!(PostBody::parse("   ", false).is_err());
        assert_eq!(PostBody::parse("   ", true).expect("valid").as_str(), "");
    }

    #[test]
    fn body_limit_counts_characters_not_bytes() {
        assert!(PostBody::parse(&"é".repeat(300), false).is_ok());
        assert!(PostBody::parse(&"a".repeat(301), false).is_err());
    }

    #[test]
    fn finds_hashtags() {
        assert_eq!(
            extract_hashtags("Learning #Rust and #rust, #web_dev. #café!"),
            vec!["rust", "web_dev", "café"]
        );
    }

    #[test]
    fn ignores_things_that_arent_hashtags() {
        assert!(extract_hashtags("C# and a&#39;b and #1 and # alone and ##").is_empty());
        assert_eq!(extract_hashtags("(#sqlite)"), vec!["sqlite"]);
        assert_eq!(extract_hashtags("#2024goals"), vec!["2024goals"]);
        let many: String = (0..20).map(|i| format!("#tag{i} ")).collect();
        assert_eq!(extract_hashtags(&many).len(), MAX_HASHTAGS_PER_POST);
    }

    #[test]
    fn finds_mentions() {
        assert_eq!(
            extract_mentions("hi @Ada and @grace_h, also @ada again"),
            vec!["ada", "grace_h"]
        );
    }

    #[test]
    fn ignores_emails_and_short_names() {
        assert!(extract_mentions("mail me@example.com or @ab").is_empty());
        assert_eq!(extract_mentions("(@linus)"), vec!["linus"]);
    }

    #[test]
    fn caps_mentions() {
        let text: String = (0..15).map(|i| format!("@user{i:02} ")).collect();
        assert_eq!(extract_mentions(&text).len(), MAX_MENTIONS_PER_POST);
    }

    #[test]
    fn finds_the_first_link() {
        assert_eq!(
            extract_first_link("Read this: https://example.com/a?b=1. And http://two.example")
                .as_deref(),
            Some("https://example.com/a?b=1")
        );
        assert_eq!(
            extract_first_link("(see HTTP://Example.com/x)").as_deref(),
            Some("HTTP://Example.com/x")
        );
        assert_eq!(extract_first_link("nothing here, example.com"), None);
        assert_eq!(extract_first_link("just https://"), None);
        assert_eq!(
            extract_first_link("a <https://x.example/p>").as_deref(),
            Some("https://x.example/p")
        );
    }
}
