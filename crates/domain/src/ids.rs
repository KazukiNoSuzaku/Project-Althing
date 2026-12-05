//! Strongly-typed identifiers.
//!
//! Every entity gets its own ID newtype wrapping a [`Ulid`], so passing a
//! `UserId` where a `PostId` is expected is a compile error. ULIDs sort by
//! creation time, which lets IDs double as keyset-pagination cursors.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use ulid::Ulid;

macro_rules! define_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Ulid);

        impl $name {
            /// Generates a new, time-ordered identifier.
            #[must_use]
            pub fn new() -> Self {
                Self(Ulid::new())
            }

            #[must_use]
            pub const fn from_ulid(ulid: Ulid) -> Self {
                Self(ulid)
            }

            #[must_use]
            pub const fn as_ulid(self) -> Ulid {
                self.0
            }

            /// Milliseconds since the Unix epoch at which this ID was generated.
            #[must_use]
            pub fn timestamp_ms(self) -> u64 {
                self.0.timestamp_ms()
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, f)
            }
        }

        impl FromStr for $name {
            type Err = ulid::DecodeError;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Ulid::from_string(s).map(Self)
            }
        }
    };
}

define_id!(
    /// A user account.
    UserId
);
define_id!(
    /// A post, reply, repost or quote.
    PostId
);
define_id!(
    /// An uploaded media file (image).
    MediaId
);
define_id!(
    /// A story that expires after 24 hours.
    StoryId
);
define_id!(
    /// A direct-message conversation (one-to-one or group).
    ConversationId
);
define_id!(
    /// A message within a conversation.
    MessageId
);
define_id!(
    /// A notification delivered to a user.
    NotificationId
);
define_id!(
    /// A domain event stored in the outbox.
    EventId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_string() {
        let id = UserId::new();
        let parsed: UserId = id.to_string().parse().expect("valid ULID");
        assert_eq!(id, parsed);
    }

    #[test]
    fn rejects_garbage() {
        assert!("not-a-ulid".parse::<PostId>().is_err());
    }

    #[test]
    fn ids_sort_by_creation_time() {
        let first = PostId::new();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let second = PostId::new();
        assert!(first < second);
    }

    #[test]
    fn serializes_as_plain_string() {
        let id = UserId::new();
        let json = serde_json::to_string(&id).expect("serialize");
        assert_eq!(json, format!("\"{id}\""));
    }
}
