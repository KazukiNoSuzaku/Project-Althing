//! Account and profile value types.
//!
//! Each type can only be constructed through `parse`, which validates and
//! normalizes the input ("parse, don't validate"). Code that receives a
//! `Username` never has to re-check it.

use std::fmt;

use serde::Serialize;

use crate::validation::ValidationError;

/// Paths the frontend uses at the top level. Profiles live at `/{username}`,
/// so these names can never be registered.
const RESERVED_USERNAMES: &[&str] = &[
    "about",
    "admin",
    "api",
    "auth",
    "bookmarks",
    "compose",
    "explore",
    "help",
    "home",
    "login",
    "logout",
    "me",
    "media",
    "messages",
    "notifications",
    "privacy",
    "search",
    "settings",
    "signup",
    "static",
    "support",
    "terms",
    "althing",
];

macro_rules! string_newtype {
    ($name:ident) => {
        impl $name {
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }

            #[must_use]
            pub fn into_inner(self) -> String {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }
    };
}

/// 3–20 characters: letters, digits and underscores. Case is preserved for
/// display, but uniqueness is case-insensitive (enforced by the database).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct Username(String);
string_newtype!(Username);

impl Username {
    pub const MIN_LEN: usize = 3;
    pub const MAX_LEN: usize = 20;

    pub fn parse(input: &str) -> Result<Self, ValidationError> {
        let value = input.trim().trim_start_matches('@');
        let err = |message: &str| Err(ValidationError::new("username", message));

        if value.len() < Self::MIN_LEN {
            return err("Username must be at least 3 characters.");
        }
        if value.len() > Self::MAX_LEN {
            return err("Username can be at most 20 characters.");
        }
        if !value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return err("Username can only contain letters, numbers and underscores.");
        }
        if RESERVED_USERNAMES.contains(&value.to_ascii_lowercase().as_str()) {
            return err("That username isn't available.");
        }
        Ok(Self(value.to_owned()))
    }
}

/// A syntactically plausible email address, normalized to lowercase.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct Email(String);
string_newtype!(Email);

impl Email {
    pub fn parse(input: &str) -> Result<Self, ValidationError> {
        let value = input.trim().to_lowercase();
        let invalid = || {
            Err(ValidationError::new(
                "email",
                "Enter a valid email address.",
            ))
        };

        if value.len() > 254 || value.chars().any(char::is_whitespace) {
            return invalid();
        }
        let Some((local, domain)) = value.split_once('@') else {
            return invalid();
        };
        let domain_ok = domain.contains('.')
            && !domain.starts_with('.')
            && !domain.ends_with('.')
            && !domain.contains('@');
        if local.is_empty() || !domain_ok {
            return invalid();
        }
        Ok(Self(value))
    }
}

/// The name shown on a profile: 1–50 characters, surrounding whitespace removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct DisplayName(String);
string_newtype!(DisplayName);

impl DisplayName {
    pub const MAX_CHARS: usize = 50;

    pub fn parse(input: &str) -> Result<Self, ValidationError> {
        let value = collapse_whitespace(input);
        if value.is_empty() {
            return Err(ValidationError::new("display_name", "Name can't be empty."));
        }
        if value.chars().count() > Self::MAX_CHARS {
            return Err(ValidationError::new(
                "display_name",
                "Name can be at most 50 characters.",
            ));
        }
        Ok(Self(value))
    }
}

/// Profile bio: up to 160 characters. Line breaks are kept (max 4 lines).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Bio(String);
string_newtype!(Bio);

impl Bio {
    pub const MAX_CHARS: usize = 160;

    pub fn parse(input: &str) -> Result<Self, ValidationError> {
        let value = input.trim();
        if value.chars().count() > Self::MAX_CHARS {
            return Err(ValidationError::new(
                "bio",
                "Bio can be at most 160 characters.",
            ));
        }
        if value.lines().count() > 4 {
            return Err(ValidationError::new("bio", "Bio can be at most 4 lines."));
        }
        Ok(Self(value.to_owned()))
    }
}

/// Free-text location: up to 30 characters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Location(String);
string_newtype!(Location);

impl Location {
    pub const MAX_CHARS: usize = 30;

    pub fn parse(input: &str) -> Result<Self, ValidationError> {
        let value = collapse_whitespace(input);
        if value.chars().count() > Self::MAX_CHARS {
            return Err(ValidationError::new(
                "location",
                "Location can be at most 30 characters.",
            ));
        }
        Ok(Self(value))
    }
}

/// An http(s) link on a profile. `https://` is added if no scheme is given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Website(String);
string_newtype!(Website);

impl Website {
    pub const MAX_LEN: usize = 100;

    pub fn parse(input: &str) -> Result<Self, ValidationError> {
        let value = input.trim();
        if value.is_empty() {
            return Ok(Self(String::new()));
        }
        let invalid = || {
            Err(ValidationError::new(
                "website",
                "Enter a valid web address.",
            ))
        };

        let value = if value.starts_with("http://") || value.starts_with("https://") {
            value.to_owned()
        } else if value.contains("://") {
            return invalid(); // javascript:, ftp:, etc.
        } else {
            format!("https://{value}")
        };

        let host = value
            .split_once("://")
            .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or(""))
            .unwrap_or("");
        let host_ok = host.contains('.')
            && !host.starts_with('.')
            && !host.ends_with('.')
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));

        if value.len() > Self::MAX_LEN || !host_ok || value.chars().any(char::is_whitespace) {
            return invalid();
        }
        Ok(Self(value))
    }
}

/// A plaintext password, held only long enough to hash or verify it.
/// `Debug` is redacted so it can never leak into logs.
pub struct Password(String);

impl Password {
    pub const MIN_CHARS: usize = 8;
    pub const MAX_CHARS: usize = 128;

    /// Rules for choosing a new password (signup / password change).
    pub fn parse_new(input: String) -> Result<Self, ValidationError> {
        let chars = input.chars().count();
        if chars < Self::MIN_CHARS {
            return Err(ValidationError::new(
                "password",
                "Password must be at least 8 characters.",
            ));
        }
        if chars > Self::MAX_CHARS {
            return Err(ValidationError::new(
                "password",
                "Password can be at most 128 characters.",
            ));
        }
        if input
            .chars()
            .all(|c| c == input.chars().next().unwrap_or(' '))
        {
            return Err(ValidationError::new(
                "password",
                "Choose a less predictable password.",
            ));
        }
        Ok(Self(input))
    }

    /// A password typed at login: no strength rules, only a sanity length cap.
    #[must_use]
    pub fn for_login(input: String) -> Self {
        let capped: String = input.chars().take(Self::MAX_CHARS * 2).collect();
        Self(capped)
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(<redacted>)")
    }
}

fn collapse_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn username_accepts_valid_and_strips_at() {
        assert_eq!(Username::parse("@Ada_99").unwrap().as_str(), "Ada_99");
    }

    #[test]
    fn username_rejects_bad_input() {
        for bad in [
            "ab",
            "this_name_is_way_too_long",
            "has space",
            "émile",
            "Settings",
            "",
        ] {
            assert!(Username::parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn email_normalizes_and_validates() {
        assert_eq!(
            Email::parse(" Ada@Example.COM ").unwrap().as_str(),
            "ada@example.com"
        );
        for bad in [
            "ada",
            "ada@",
            "@example.com",
            "ada@example",
            "a b@example.com",
            "ada@.com",
        ] {
            assert!(Email::parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn display_name_collapses_whitespace() {
        assert_eq!(
            DisplayName::parse("  Ada   Lovelace ").unwrap().as_str(),
            "Ada Lovelace"
        );
        assert!(DisplayName::parse("   ").is_err());
        assert!(DisplayName::parse(&"x".repeat(51)).is_err());
    }

    #[test]
    fn bio_counts_characters_not_bytes() {
        assert!(Bio::parse(&"é".repeat(160)).is_ok());
        assert!(Bio::parse(&"é".repeat(161)).is_err());
        assert!(Bio::parse("1\n2\n3\n4\n5").is_err());
    }

    #[test]
    fn website_adds_scheme_and_rejects_dangerous_schemes() {
        assert_eq!(
            Website::parse("ada.dev").unwrap().as_str(),
            "https://ada.dev"
        );
        assert_eq!(Website::parse("").unwrap().as_str(), "");
        for bad in [
            "javascript://alert(1)",
            "not a url",
            "localhost",
            "https://.com",
        ] {
            assert!(Website::parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn password_rules_and_redaction() {
        assert!(Password::parse_new("short".into()).is_err());
        assert!(Password::parse_new("aaaaaaaaaa".into()).is_err());
        let pw = Password::parse_new("correct horse battery".into()).unwrap();
        assert_eq!(format!("{pw:?}"), "Password(<redacted>)");
    }
}
