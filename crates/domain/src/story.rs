//! Stories: full-screen photos that disappear after a day.

use crate::validation::ValidationError;

/// How long a story is visible.
pub const STORY_LIFETIME_MS: i64 = 24 * 60 * 60 * 1000;

/// Most stories one person can have up at once.
pub const MAX_ACTIVE_STORIES: i64 = 30;

/// Optional text over a story: up to 200 characters, trimmed. Empty means
/// no caption.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoryCaption(String);

impl StoryCaption {
    pub const MAX_CHARS: usize = 200;

    pub fn parse(input: &str) -> Result<Self, ValidationError> {
        let value = input.trim();
        if value.chars().count() > Self::MAX_CHARS {
            return Err(ValidationError::new(
                "caption",
                format!("Captions can be at most {} characters.", Self::MAX_CHARS),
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
    fn captions_are_trimmed_and_limited() {
        assert_eq!(StoryCaption::parse("  hi  ").expect("ok").as_str(), "hi");
        assert_eq!(StoryCaption::parse("").expect("ok").as_str(), "");
        assert!(StoryCaption::parse(&"x".repeat(201)).is_err());
    }
}
