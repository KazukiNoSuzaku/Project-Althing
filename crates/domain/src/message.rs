//! Direct-message value types and rules.

use crate::validation::ValidationError;

/// Most people in a group conversation, its creator included.
pub const MAX_GROUP_MEMBERS: usize = 32;

/// Reactions a message can get: one per person, from this set.
pub const REACTIONS: [&str; 6] = ["❤️", "😂", "😮", "😢", "🔥", "👍"];

/// The text of a message: 1 to 2,000 characters, surrounding whitespace
/// trimmed. Line breaks inside are kept as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageBody(String);

impl MessageBody {
    pub const MAX_CHARS: usize = 2000;

    pub fn parse(input: &str) -> Result<Self, ValidationError> {
        let value = input.trim();
        if value.is_empty() {
            return Err(ValidationError::new("body", "Write a message."));
        }
        if value.chars().count() > Self::MAX_CHARS {
            return Err(ValidationError::new(
                "body",
                format!("Messages can be at most {} characters.", Self::MAX_CHARS),
            ));
        }
        Ok(Self(value.to_owned()))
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

/// A group's name: at most 50 characters on one line. Empty means unnamed
/// (the members' names are shown instead).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GroupTitle(String);

impl GroupTitle {
    pub const MAX_CHARS: usize = 50;

    pub fn parse(input: &str) -> Result<Self, ValidationError> {
        let value = input.split_whitespace().collect::<Vec<_>>().join(" ");
        if value.chars().count() > Self::MAX_CHARS {
            return Err(ValidationError::new(
                "title",
                format!("Group names can be at most {} characters.", Self::MAX_CHARS),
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

/// A reaction from [`REACTIONS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reaction(&'static str);

impl Reaction {
    pub fn parse(input: &str) -> Result<Self, ValidationError> {
        REACTIONS
            .iter()
            .find(|&&r| r == input)
            .map(|&r| Self(r))
            .ok_or_else(|| ValidationError::new("emoji", "That reaction isn't available."))
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        self.0
    }
}

/// The key that makes a one-to-one conversation unique: both IDs, sorted.
#[must_use]
pub fn direct_key(a: &str, b: &str) -> String {
    if a <= b {
        format!("{a}:{b}")
    } else {
        format!("{b}:{a}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_body_is_trimmed_and_bounded() {
        assert_eq!(
            MessageBody::parse("  hi\nthere \n").unwrap().as_str(),
            "hi\nthere"
        );
        assert!(MessageBody::parse(" \n ").is_err());
        assert!(MessageBody::parse(&"a".repeat(2000)).is_ok());
        assert!(MessageBody::parse(&"a".repeat(2001)).is_err());
    }

    #[test]
    fn group_title_is_one_line() {
        assert_eq!(
            GroupTitle::parse("  Book\n club ").unwrap().as_str(),
            "Book club"
        );
        assert_eq!(GroupTitle::parse("").unwrap().as_str(), "");
        assert!(GroupTitle::parse(&"x".repeat(51)).is_err());
    }

    #[test]
    fn only_listed_reactions() {
        assert_eq!(Reaction::parse("🔥").unwrap().as_str(), "🔥");
        assert!(Reaction::parse("lol").is_err());
        assert!(Reaction::parse("").is_err());
    }

    #[test]
    fn direct_key_ignores_order() {
        assert_eq!(direct_key("b", "a"), direct_key("a", "b"));
        assert_eq!(direct_key("a", "b"), "a:b");
    }
}
