//! Safety controls: muted words, who can reply, reports.

use crate::validation::ValidationError;

/// Most muted words and phrases one account can have.
pub const MAX_MUTED_WORDS: i64 = 200;

/// A muted word or phrase: trimmed, lowercased, inner whitespace collapsed,
/// a leading `#` dropped (muting `rust` also hides `#rust`), 1–60 characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutedWord(String);

impl MutedWord {
    pub const MAX_CHARS: usize = 60;

    pub fn parse(input: &str) -> Result<Self, ValidationError> {
        let collapsed = input.split_whitespace().collect::<Vec<_>>().join(" ");
        let value = collapsed.trim_start_matches('#').trim().to_lowercase();
        if value.is_empty() {
            return Err(ValidationError::new(
                "word",
                "Enter a word or phrase to mute.",
            ));
        }
        if value.chars().count() > Self::MAX_CHARS {
            return Err(ValidationError::new(
                "word",
                format!("Muted words can be at most {} characters.", Self::MAX_CHARS),
            ));
        }
        if !value.chars().any(char::is_alphanumeric) {
            return Err(ValidationError::new(
                "word",
                "Mute a word, not just punctuation.",
            ));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Matches muted words against text, as whole words: muting `rust` hides
/// "Rust!" and "#rust" but not "trust" or "rusty". Phrases match across
/// any run of whitespace.
#[derive(Debug, Clone, Default)]
pub struct WordFilter {
    /// Each muted word, lowercase, split into its words.
    words: Vec<Vec<String>>,
}

impl WordFilter {
    /// `words` as stored (already normalized by [`MutedWord::parse`]).
    #[must_use]
    pub fn new<S: AsRef<str>>(words: &[S]) -> Self {
        Self {
            // Tokenized like the text they're matched against.
            words: words
                .iter()
                .map(|w| tokens(w.as_ref()))
                .filter(|parts| !parts.is_empty())
                .collect(),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// The first muted word `text` contains, if any.
    #[must_use]
    pub fn find(&self, text: &str) -> Option<String> {
        if self.words.is_empty() {
            return None;
        }
        let tokens = tokens(text);
        self.words
            .iter()
            .find(|phrase| {
                tokens
                    .windows(phrase.len())
                    .any(|window| window == phrase.as_slice())
            })
            .map(|phrase| phrase.join(" "))
    }
}

/// Lowercase runs of letters, digits and `_` (`'` inside a word counts as
/// part of it: "don't"). A trailing `++` or `#` stays on its word when no
/// letter follows, so "C++" and "C#" are words of their own rather than
/// "c" (muting `c++` shouldn't hide every "C", nor muting `c` "C++").
fn tokens(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        let inner_apostrophe = (c == '\'' || c == '’')
            && !current.is_empty()
            && next.is_some_and(char::is_alphanumeric);
        if inner_apostrophe {
            current.push('\'');
        } else if c.is_alphanumeric() || c == '_' {
            current.extend(c.to_lowercase());
        } else if (c == '+' || c == '#') && !current.is_empty() {
            let run = chars[i..]
                .iter()
                .take_while(|&&c| c == '+' || c == '#')
                .count();
            let suffix: String = chars[i..i + run].iter().collect();
            let after = chars.get(i + run).copied();
            if (suffix == "++" || suffix == "#")
                && !after.is_some_and(|a| a.is_alphanumeric() || a == '_')
            {
                current.extend(&chars[i..i + run]);
                i += run - 1;
            }
            tokens.push(std::mem::take(&mut current));
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
        i += 1;
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Who may reply to a conversation (set on its first post).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReplyPolicy {
    #[default]
    Everyone,
    /// Accounts the author follows.
    Following,
    /// Accounts @mentioned in the first post.
    Mentioned,
}

impl ReplyPolicy {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Everyone => "everyone",
            Self::Following => "following",
            Self::Mentioned => "mentioned",
        }
    }

    #[must_use]
    pub fn from_db(value: &str) -> Self {
        match value {
            "following" => Self::Following,
            "mentioned" => Self::Mentioned,
            _ => Self::Everyone,
        }
    }
}

/// Why something was reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportReason {
    Spam,
    Harassment,
    Hate,
    Violence,
    SelfHarm,
    Impersonation,
    Other,
}

impl ReportReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Spam => "spam",
            Self::Harassment => "harassment",
            Self::Hate => "hate",
            Self::Violence => "violence",
            Self::SelfHarm => "self_harm",
            Self::Impersonation => "impersonation",
            Self::Other => "other",
        }
    }
}

/// Optional explanation with a report: trimmed, up to 500 characters.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReportDetails(String);

impl ReportDetails {
    pub const MAX_CHARS: usize = 500;

    pub fn parse(input: &str) -> Result<Self, ValidationError> {
        let value = input.trim();
        if value.chars().count() > Self::MAX_CHARS {
            return Err(ValidationError::new(
                "details",
                format!("Keep it under {} characters.", Self::MAX_CHARS),
            ));
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muted_words_are_normalized() {
        let parse = |s: &str| MutedWord::parse(s).map(|w| w.as_str().to_owned());
        assert_eq!(parse("  #Rust ").as_deref(), Ok("rust"));
        assert_eq!(parse("Flat \t White").as_deref(), Ok("flat white"));
        assert!(parse("   ").is_err());
        assert!(parse("#").is_err());
        assert!(parse("!!!").is_err());
        assert!(parse(&"x".repeat(61)).is_err());
    }

    #[test]
    fn matches_whole_words_and_phrases() {
        let filter = WordFilter::new(&["rust", "flat white", "don't"]);
        assert_eq!(filter.find("Loving Rust!").as_deref(), Some("rust"));
        assert_eq!(filter.find("#rust is great").as_deref(), Some("rust"));
        assert_eq!(filter.find("@rust hi").as_deref(), Some("rust"));
        assert_eq!(filter.find("RUST."), Some("rust".to_owned()));
        assert_eq!(filter.find("I trust it"), None);
        assert_eq!(filter.find("rusty nails"), None);
        assert_eq!(
            filter.find("a FLAT\n white please").as_deref(),
            Some("flat white")
        );
        assert_eq!(filter.find("flat whites"), None);
        assert_eq!(filter.find("Don’t do it").as_deref(), Some("don't"));
        assert_eq!(filter.find("don t"), None);
        assert_eq!(WordFilter::new::<&str>(&[]).find("anything"), None);
    }

    #[test]
    fn languages_with_symbols_are_words_of_their_own() {
        let filter = WordFilter::new(&["c++", "c#"]);
        assert_eq!(filter.find("Writing C++ today").as_deref(), Some("c++"));
        assert_eq!(filter.find("I like C#.").as_deref(), Some("c#"));
        assert_eq!(filter.find("Plan C, then"), None);
        assert_eq!(filter.find("c+d"), None);
        let c = WordFilter::new(&["c"]);
        assert_eq!(c.find("Writing C++ today"), None);
        assert_eq!(c.find("plan c!").as_deref(), Some("c"));
        // Not a suffix: "rust+go", "rust#1" still contain "rust".
        let rust = WordFilter::new(&["rust"]);
        assert_eq!(rust.find("rust+go").as_deref(), Some("rust"));
        assert_eq!(rust.find("rust#1").as_deref(), Some("rust"));
        assert_eq!(rust.find("rust+ more").as_deref(), Some("rust"));
    }

    #[test]
    fn matches_non_latin_text() {
        let filter = WordFilter::new(&["café", "東京"]);
        assert_eq!(filter.find("Le CAFÉ du coin").as_deref(), Some("café"));
        assert_eq!(filter.find("東京 tower").as_deref(), Some("東京"));
    }
}
