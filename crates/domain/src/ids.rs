//! Strongly-typed identifiers.
//!
//! Every entity gets its own ID newtype wrapping a [`Ulid`], so passing a
//! `UserId` where a `PostId` is expected is a compile error. ULIDs sort by
//! creation time, which lets IDs double as keyset-pagination cursors.

use std::{
    fmt,
    str::FromStr,
    sync::{Mutex, PoisonError},
};

use serde::{Deserialize, Serialize};
use ulid::Ulid;

/// One generator for the whole process: IDs created within the same
/// millisecond still sort in creation order (the random part is incremented
/// instead of re-rolled), so "newest first" is always exact.
static GENERATOR: Mutex<ulid::Generator> = Mutex::new(ulid::Generator::new());

fn next_ulid() -> Ulid {
    GENERATOR
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .generate()
        // Only fails after 2^80 IDs in one millisecond.
        .unwrap_or_else(|_| Ulid::new())
}

/// The smallest ULID string of millisecond `ms`: every ID created at or
/// after that moment sorts at or above it. For time-bounded range scans
/// over ID-ordered indexes ("posts from the last two days").
#[must_use]
pub fn ulid_floor(ms: i64) -> String {
    Ulid::from_parts(u64::try_from(ms).unwrap_or(0), 0).to_string()
}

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
                Self(next_ulid())
            }

            /// `count` new identifiers that sort in the order returned.
            #[must_use]
            pub fn sequence(count: usize) -> Vec<Self> {
                (0..count).map(|_| Self::new()).collect()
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
define_id!(
    /// A report of a post or account.
    ReportId
);
define_id!(
    /// A like, repost or bookmark (its sort key in "newest first" lists).
    ReactionId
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
    fn ids_sort_by_creation_time_even_within_a_millisecond() {
        let ids: Vec<PostId> = (0..1000).map(|_| PostId::new()).collect();
        assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn sequences_are_strictly_ordered() {
        let ids = PostId::sequence(100);
        assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn serializes_as_plain_string() {
        let id = UserId::new();
        let json = serde_json::to_string(&id).expect("serialize");
        assert_eq!(json, format!("\"{id}\""));
    }
}
