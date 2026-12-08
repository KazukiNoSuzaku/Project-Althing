//! Muted words, reports, and the filter that hides muted content from feeds.

use std::collections::HashSet;

use althing_domain::{
    ids::ReportId,
    safety::{MAX_MUTED_WORDS, MutedWord, ReportDetails, ReportReason, WordFilter},
    time::now_ms,
};

use crate::{Db, StorageError, posts::PostRecord};

/// What one account has muted, ready to test posts against.
#[derive(Debug, Clone, Default)]
pub struct ContentFilter {
    users: HashSet<String>,
    words: WordFilter,
}

impl ContentFilter {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.users.is_empty() && self.words.is_empty()
    }

    #[must_use]
    pub fn mutes_user(&self, user_id: &str) -> bool {
        self.users.contains(user_id)
    }

    /// The post is by a muted account, contains a muted word, or quotes a
    /// post that does.
    #[must_use]
    pub fn hides(&self, post: &PostRecord) -> bool {
        self.mutes_user(&post.author_id)
            || self.words.find(&post.body).is_some()
            || post.quote.as_deref().is_some_and(|quote| {
                self.mutes_user(&quote.author_id) || self.words.find(&quote.body).is_some()
            })
    }
}

/// A muted word as listed in settings.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MutedWordRecord {
    pub word: String,
    pub created_at: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum MuteWordError {
    #[error("too many muted words")]
    TooMany,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// What a report is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportSubject {
    Post,
    User,
}

impl ReportSubject {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Post => "post",
            Self::User => "user",
        }
    }
}

pub struct NewReport {
    pub reporter_id: String,
    pub subject: ReportSubject,
    pub subject_id: String,
    pub reason: ReportReason,
    pub details: ReportDetails,
}

/// Repository for mutes and reports. Obtain with [`Db::safety`].
pub struct Safety<'a> {
    db: &'a Db,
}

impl Db {
    #[must_use]
    pub fn safety(&self) -> Safety<'_> {
        Safety { db: self }
    }
}

impl Safety<'_> {
    /// Everything `viewer` mutes. Two small indexed reads; callers load it
    /// once per request.
    pub async fn filter(&self, viewer: &str) -> Result<ContentFilter, StorageError> {
        let users: Vec<String> =
            sqlx::query_scalar("SELECT muted_id FROM mutes WHERE muter_id = ?")
                .bind(viewer)
                .fetch_all(self.db.read())
                .await?;
        let words: Vec<String> =
            sqlx::query_scalar("SELECT word FROM muted_words WHERE user_id = ?")
                .bind(viewer)
                .fetch_all(self.db.read())
                .await?;
        Ok(ContentFilter {
            users: users.into_iter().collect(),
            words: WordFilter::new(&words),
        })
    }

    /// `user`'s muted words, newest first.
    pub async fn muted_words(&self, user: &str) -> Result<Vec<MutedWordRecord>, StorageError> {
        Ok(sqlx::query_as(
            "SELECT word, created_at FROM muted_words WHERE user_id = ? ORDER BY created_at DESC, word",
        )
        .bind(user)
        .fetch_all(self.db.read())
        .await?)
    }

    /// Mutes `word` (muting it again is a no-op).
    pub async fn mute_word(&self, user: &str, word: &MutedWord) -> Result<(), MuteWordError> {
        let (user, word) = (user.to_owned(), word.as_str().to_owned());
        self.db
            .writer()
            .try_transaction(move |conn| {
                Box::pin(async move {
                    let count: i64 =
                        sqlx::query_scalar("SELECT COUNT(*) FROM muted_words WHERE user_id = ?")
                            .bind(&user)
                            .fetch_one(&mut *conn)
                            .await
                            .map_err(StorageError::from)?;
                    if count >= MAX_MUTED_WORDS {
                        return Err(MuteWordError::TooMany);
                    }
                    sqlx::query(
                        "INSERT OR IGNORE INTO muted_words (user_id, word, created_at) VALUES (?, ?, ?)",
                    )
                    .bind(&user)
                    .bind(&word)
                    .bind(now_ms())
                    .execute(&mut *conn)
                    .await
                    .map_err(StorageError::from)?;
                    Ok(())
                })
            })
            .await
    }

    pub async fn unmute_word(&self, user: &str, word: &str) -> Result<(), StorageError> {
        let (user, word) = (user.to_owned(), word.to_owned());
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    sqlx::query("DELETE FROM muted_words WHERE user_id = ? AND word = ?")
                        .bind(&user)
                        .bind(&word)
                        .execute(&mut *conn)
                        .await?;
                    Ok(())
                })
            })
            .await
    }

    /// Files a report. Reporting the same thing again replaces the reason
    /// and reopens it.
    pub async fn report(&self, report: NewReport) -> Result<(), StorageError> {
        self.db
            .writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    sqlx::query(
                        "INSERT INTO reports (id, reporter_id, subject_kind, subject_id, reason, details, created_at) \
                         VALUES (?, ?, ?, ?, ?, ?, ?) \
                         ON CONFLICT (reporter_id, subject_kind, subject_id) DO UPDATE SET \
                             reason = excluded.reason, details = excluded.details, \
                             status = 'open', created_at = excluded.created_at",
                    )
                    .bind(ReportId::new().to_string())
                    .bind(&report.reporter_id)
                    .bind(report.subject.as_str())
                    .bind(&report.subject_id)
                    .bind(report.reason.as_str())
                    .bind(report.details.as_str())
                    .bind(now_ms())
                    .execute(&mut *conn)
                    .await?;
                    Ok(())
                })
            })
            .await
    }

    /// Open reports (for tests and a future moderation screen).
    pub async fn open_reports(&self) -> Result<i64, StorageError> {
        Ok(
            sqlx::query_scalar("SELECT COUNT(*) FROM reports WHERE status = 'open'")
                .fetch_one(self.db.read())
                .await?,
        )
    }
}
