//! Full-text search for Althing, on Tantivy.
//!
//! Two indexes live side by side: posts and people. SQLite stays the source
//! of truth; the indexes are derived from it and can be thrown away and
//! rebuilt at any time. They're kept current by following the outbox log
//! (see `althing-api`'s indexer): every commit records the log position it
//! covers in the commit payload, so after a restart indexing resumes where
//! it stopped, and an index that is missing or from an older schema
//! reports `None` and gets rebuilt.
//!
//! Queries are built for a search box, not a query language:
//!
//! * every word must match (in any of the searched fields);
//! * a word matches exactly (scored highest), with a typo or two
//!   (Levenshtein distance 1 from 4 letters, 2 from 8), or, for the word
//!   being typed, as a prefix, so results appear while typing;
//! * `#tag` also matches the post's hashtags.
//!
//! "Top" ranks posts by BM25 relevance with a recency decay; "Latest" by
//! time. People rank by relevance weighted by their follower count, and an
//! exact username wins outright.
//!
//! Searches return IDs: callers load the rows from SQLite, which applies
//! blocks and deletions that happened after indexing.

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};
use tantivy::{
    DocAddress, DocId, Index, IndexReader, IndexWriter, Order, ReloadPolicy, Score, SegmentReader,
    TantivyDocument, Term,
    collector::TopDocs,
    doc,
    query::{BooleanQuery, BoostQuery, FuzzyTermQuery, Occur, Query, TermQuery},
    schema::{
        FAST, Field, INDEXED, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing,
        TextOptions, Value,
    },
};

/// Bump when the schema or the way documents are built changes: indexes
/// written by another version are rebuilt.
const SCHEMA_VERSION: u32 = 1;

/// How deep anyone can page into results.
pub const MAX_DEPTH: usize = 500;

/// Writer memory per index. Tantivy flushes a segment when it's used up.
const WRITER_HEAP: usize = 32_000_000;

/// The most words of a query that are used (the rest are ignored).
const MAX_QUERY_TERMS: usize = 8;

#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error(transparent)]
    Tantivy(#[from] tantivy::TantivyError),
    #[error("search index I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("the search index lock was poisoned")]
    Poisoned,
}

/// A post, as indexed.
#[derive(Debug, Clone)]
pub struct IndexedPost {
    pub id: String,
    pub author_id: String,
    pub body: String,
    /// Lowercase, without '#'.
    pub hashtags: Vec<String>,
    /// Milliseconds since the Unix epoch.
    pub created_at: i64,
    pub is_reply: bool,
}

/// An account, as indexed.
#[derive(Debug, Clone)]
pub struct IndexedUser {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub bio: String,
    pub followers: i64,
}

/// How post results are ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostOrder {
    /// Relevance, with newer posts favoured.
    Top,
    /// Newest first.
    Latest,
}

/// A page of result IDs.
#[derive(Debug, Clone, Default)]
pub struct Hits {
    pub ids: Vec<String>,
    /// Whether there are more results after this page (within [`MAX_DEPTH`]).
    pub more: bool,
}

/// What a commit records: the outbox position it covers.
#[derive(Debug, Serialize, Deserialize)]
struct Payload {
    version: u32,
    seq: i64,
}

struct PostFields {
    id: Field,
    author_id: Field,
    body: Field,
    tags: Field,
    created_at: Field,
    is_reply: Field,
}

struct UserFields {
    id: Field,
    /// The whole username, for exact matches.
    username_exact: Field,
    username: Field,
    display_name: Field,
    bio: Field,
    followers: Field,
}

/// One Tantivy index with its writer and reader.
struct Part {
    index: Index,
    reader: IndexReader,
    writer: Mutex<IndexWriter>,
}

impl Part {
    /// Opens the index in `dir`, or creates it (wiping whatever is there)
    /// if it's missing, unreadable or from another schema version. Returns
    /// the log position its last commit covers, if it was opened.
    fn open(dir: &Path, schema: Schema) -> Result<(Self, Option<i64>), SearchError> {
        let opened = Index::open_in_dir(dir).ok().and_then(|index| {
            let payload: Payload = serde_json::from_str(&index.load_metas().ok()?.payload?).ok()?;
            (payload.version == SCHEMA_VERSION && index.schema() == schema)
                .then_some((index, payload.seq))
        });
        let (index, seq) = match opened {
            Some((index, seq)) => (index, Some(seq)),
            None => {
                if dir.exists() {
                    std::fs::remove_dir_all(dir)?;
                }
                std::fs::create_dir_all(dir)?;
                (Index::create_in_dir(dir, schema)?, None)
            }
        };
        Self::from_index(index).map(|part| (part, seq))
    }

    fn from_index(index: Index) -> Result<Self, SearchError> {
        let writer = index.writer_with_num_threads(1, WRITER_HEAP)?;
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;
        Ok(Self {
            index,
            reader,
            writer: Mutex::new(writer),
        })
    }

    fn writer(&self) -> Result<std::sync::MutexGuard<'_, IndexWriter>, SearchError> {
        self.writer.lock().map_err(|_| SearchError::Poisoned)
    }

    fn commit(&self, seq: i64) -> Result<(), SearchError> {
        let payload = serde_json::to_string(&Payload {
            version: SCHEMA_VERSION,
            seq,
        })
        .unwrap_or_default();
        let mut writer = self.writer()?;
        let mut prepared = writer.prepare_commit()?;
        prepared.set_payload(&payload);
        prepared.commit()?;
        drop(writer);
        self.reader.reload()?;
        Ok(())
    }

    /// The stored `id` of each hit.
    fn ids(&self, addresses: impl Iterator<Item = DocAddress>, id: Field) -> Vec<String> {
        let searcher = self.reader.searcher();
        addresses
            .filter_map(|address| {
                let doc: TantivyDocument = searcher.doc(address).ok()?;
                doc.get_first(id)?.as_str().map(str::to_owned)
            })
            .collect()
    }
}

/// Text analysed by Tantivy's `en_stem` analyser: split on non-alphanumerics,
/// lowercased, English stemming ("running" finds "run").
fn stemmed_text() -> TextOptions {
    TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer("en_stem")
            .set_index_option(IndexRecordOption::WithFreqsAndPositions),
    )
}

/// Text analysed by the default analyser (split and lowercased, no stemming:
/// names shouldn't be stemmed).
fn plain_text() -> TextOptions {
    TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer("default")
            .set_index_option(IndexRecordOption::WithFreqsAndPositions),
    )
}

fn post_schema() -> (Schema, PostFields) {
    let mut builder = Schema::builder();
    let fields = PostFields {
        id: builder.add_text_field("id", STRING | STORED),
        author_id: builder.add_text_field("author_id", STRING),
        body: builder.add_text_field("body", stemmed_text()),
        tags: builder.add_text_field("tags", STRING),
        created_at: builder.add_i64_field("created_at", INDEXED | FAST),
        is_reply: builder.add_bool_field("is_reply", INDEXED),
    };
    (builder.build(), fields)
}

fn user_schema() -> (Schema, UserFields) {
    let mut builder = Schema::builder();
    let fields = UserFields {
        id: builder.add_text_field("id", STRING | STORED),
        username_exact: builder.add_text_field("username_exact", STRING),
        username: builder.add_text_field("username", plain_text()),
        display_name: builder.add_text_field("display_name", plain_text()),
        bio: builder.add_text_field("bio", stemmed_text()),
        followers: builder.add_i64_field("followers", FAST),
    };
    (builder.build(), fields)
}

/// The search indexes. Searching takes `&self` and runs concurrently with
/// indexing; changes become visible at the next [`SearchIndex::commit`].
pub struct SearchIndex {
    posts: Part,
    post_fields: PostFields,
    users: Part,
    user_fields: UserFields,
    dir: PathBuf,
}

impl std::fmt::Debug for SearchIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchIndex")
            .field("dir", &self.dir)
            .finish()
    }
}

impl SearchIndex {
    /// Opens (or creates) the indexes under `dir`. The second value is the
    /// outbox position they cover, or `None` if they're new and must be
    /// built from the database before following the log.
    pub fn open(dir: &Path) -> Result<(Self, Option<i64>), SearchError> {
        let (post_schema, post_fields) = post_schema();
        let (user_schema, user_fields) = user_schema();
        let (posts, posts_seq) = Part::open(&dir.join("posts"), post_schema)?;
        let (users, users_seq) = Part::open(&dir.join("users"), user_schema)?;
        let index = Self {
            posts,
            post_fields,
            users,
            user_fields,
            dir: dir.to_owned(),
        };
        // Both are committed together; if they disagree (a crash between
        // the two commits, or one was deleted), start over.
        let seq = match (posts_seq, users_seq) {
            (Some(a), Some(b)) if a == b => Some(a),
            _ => None,
        };
        Ok((index, seq))
    }

    /// Removes every document (before a rebuild).
    pub fn clear(&self) -> Result<(), SearchError> {
        self.posts.writer()?.delete_all_documents()?;
        self.users.writer()?.delete_all_documents()?;
        Ok(())
    }

    /// Adds a post, replacing any earlier version of it.
    pub fn upsert_post(&self, post: &IndexedPost) -> Result<(), SearchError> {
        let f = &self.post_fields;
        let mut document = doc!(
            f.id => post.id.as_str(),
            f.author_id => post.author_id.as_str(),
            f.body => post.body.as_str(),
            f.created_at => post.created_at,
            f.is_reply => post.is_reply,
        );
        for tag in &post.hashtags {
            document.add_text(f.tags, tag);
        }
        let writer = self.posts.writer()?;
        writer.delete_term(Term::from_field_text(f.id, &post.id));
        writer.add_document(document)?;
        Ok(())
    }

    pub fn delete_post(&self, id: &str) -> Result<(), SearchError> {
        self.posts
            .writer()?
            .delete_term(Term::from_field_text(self.post_fields.id, id));
        Ok(())
    }

    /// Adds an account, replacing any earlier version of it.
    pub fn upsert_user(&self, user: &IndexedUser) -> Result<(), SearchError> {
        let f = &self.user_fields;
        let document = doc!(
            f.id => user.id.as_str(),
            f.username_exact => user.username.to_lowercase(),
            f.username => user.username.as_str(),
            f.display_name => user.display_name.as_str(),
            f.bio => user.bio.as_str(),
            f.followers => user.followers,
        );
        let writer = self.users.writer()?;
        writer.delete_term(Term::from_field_text(f.id, &user.id));
        writer.add_document(document)?;
        Ok(())
    }

    /// Makes every change since the last commit searchable, and records
    /// that the indexes now cover the outbox up to `seq`.
    pub fn commit(&self, seq: i64) -> Result<(), SearchError> {
        self.posts.commit(seq)?;
        self.users.commit(seq)
    }

    /// How many posts and accounts are searchable.
    #[must_use]
    pub fn counts(&self) -> (u64, u64) {
        (
            self.posts.reader.searcher().num_docs(),
            self.users.reader.searcher().num_docs(),
        )
    }

    /// Posts matching `query`. `now` (ms) is the reference for recency.
    pub fn search_posts(
        &self,
        query: &str,
        order: PostOrder,
        offset: usize,
        limit: usize,
        now: i64,
    ) -> Result<Hits, SearchError> {
        let f = &self.post_fields;
        let analyzer_field = f.body;
        let tags: Vec<String> = query
            .split_whitespace()
            .filter_map(|word| word.strip_prefix('#'))
            .map(|tag| {
                tag.chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect::<String>()
                    .to_lowercase()
            })
            .filter(|tag| !tag.is_empty())
            .collect();
        let Some(text_query) =
            self.text_query(&self.posts.index, analyzer_field, query, &[(f.body, 1.0)])?
        else {
            return Ok(Hits::default());
        };
        // `#tag` matches the hashtag field as well as the text.
        let query: Box<dyn Query> = if tags.is_empty() {
            text_query
        } else {
            let mut clauses: Vec<(Occur, Box<dyn Query>)> = vec![(Occur::Must, text_query)];
            for tag in tags {
                clauses.push((
                    Occur::Should,
                    Box::new(BoostQuery::new(
                        Box::new(TermQuery::new(
                            Term::from_field_text(f.tags, &tag),
                            IndexRecordOption::Basic,
                        )),
                        2.0,
                    )),
                ));
            }
            Box::new(BooleanQuery::new(clauses))
        };

        let Some((offset, take)) = window(offset, limit) else {
            return Ok(Hits::default());
        };
        let top = TopDocs::with_limit(take).and_offset(offset);
        let searcher = self.posts.reader.searcher();
        let addresses: Vec<DocAddress> = match order {
            PostOrder::Latest => searcher
                .search(
                    &query,
                    &top.order_by_fast_field::<i64>("created_at", Order::Desc),
                )?
                .into_iter()
                .map(|(_, address)| address)
                .collect(),
            PostOrder::Top => searcher
                .search(
                    &query,
                    &top.tweak_score(move |segment: &SegmentReader| {
                        let created = segment
                            .fast_fields()
                            .i64("created_at")
                            .map(|column| column.first_or_default_col(0));
                        move |doc: DocId, score: Score| {
                            let created_at = created.as_ref().map_or(now, |c| c.get_val(doc));
                            score * recency(now, created_at)
                        }
                    }),
                )?
                .into_iter()
                .map(|(_, address)| address)
                .collect(),
        };
        Ok(page(self.posts.ids(addresses.into_iter(), f.id), limit))
    }

    /// Accounts matching `query` by username, name or bio.
    pub fn search_users(
        &self,
        query: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Hits, SearchError> {
        let f = &self.user_fields;
        let Some(text_query) = self.text_query(
            &self.users.index,
            f.username,
            query,
            &[(f.username, 2.0), (f.display_name, 2.0), (f.bio, 0.5)],
        )?
        else {
            return Ok(Hits::default());
        };
        // Typing someone's exact username (with or without '@') finds them first.
        let handle = query.trim().trim_start_matches('@').to_lowercase();
        let query: Box<dyn Query> = Box::new(BooleanQuery::new(vec![
            (Occur::Must, text_query),
            (
                Occur::Should,
                Box::new(BoostQuery::new(
                    Box::new(TermQuery::new(
                        Term::from_field_text(f.username_exact, &handle),
                        IndexRecordOption::Basic,
                    )),
                    20.0,
                )),
            ),
        ]));

        let Some((offset, take)) = window(offset, limit) else {
            return Ok(Hits::default());
        };
        let searcher = self.users.reader.searcher();
        let hits = searcher.search(
            &query,
            &TopDocs::with_limit(take).and_offset(offset).tweak_score(
                move |segment: &SegmentReader| {
                    let followers = segment
                        .fast_fields()
                        .i64("followers")
                        .map(|column| column.first_or_default_col(0));
                    move |doc: DocId, score: Score| {
                        let count = followers.as_ref().map_or(0, |c| c.get_val(doc));
                        #[expect(clippy::cast_precision_loss, reason = "a rough weight")]
                        let weight = (std::f32::consts::E + count.max(0) as f32).ln();
                        score * weight
                    }
                },
            ),
        )?;
        let ids = self
            .users
            .ids(hits.into_iter().map(|(_, address)| address), f.id);
        Ok(page(ids, limit))
    }

    /// Every word of `text` must match one of `fields`: exactly, with a
    /// typo, or (the last word, still being typed) as a prefix. `None` if
    /// the text has no searchable words.
    fn text_query(
        &self,
        index: &Index,
        analyzer_field: Field,
        text: &str,
        fields: &[(Field, Score)],
    ) -> Result<Option<Box<dyn Query>>, SearchError> {
        let mut analyzer = index.tokenizer_for_field(analyzer_field)?;
        let mut words = Vec::new();
        let mut stream = analyzer.token_stream(text);
        while let Some(token) = stream.next() {
            if words.len() == MAX_QUERY_TERMS {
                break;
            }
            words.push(token.text.clone());
        }
        let Some(last) = words.len().checked_sub(1) else {
            return Ok(None);
        };
        // A prefix search on the raw last word: stemming would cut "runn"
        // to something that isn't a prefix of "running".
        let typed_prefix = text
            .split(|c: char| !c.is_alphanumeric())
            .rfind(|w| !w.is_empty())
            .map(str::to_lowercase);
        let trailing_space = text.ends_with(char::is_whitespace);

        let mut musts: Vec<(Occur, Box<dyn Query>)> = Vec::with_capacity(words.len());
        for (position, word) in words.iter().enumerate() {
            let mut alternatives: Vec<(Occur, Box<dyn Query>)> = Vec::new();
            let distance = match word.chars().count() {
                0..4 => 0,
                4..8 => 1,
                _ => 2,
            };
            for &(field, boost) in fields {
                let term = Term::from_field_text(field, word);
                alternatives.push((
                    Occur::Should,
                    Box::new(BoostQuery::new(
                        Box::new(TermQuery::new(term.clone(), IndexRecordOption::WithFreqs)),
                        boost * 3.0,
                    )),
                ));
                if distance > 0 {
                    alternatives.push((
                        Occur::Should,
                        Box::new(BoostQuery::new(
                            Box::new(FuzzyTermQuery::new(term, distance, true)),
                            boost,
                        )),
                    ));
                }
                if position == last && !trailing_space {
                    let prefix = typed_prefix.as_deref().unwrap_or(word);
                    alternatives.push((
                        Occur::Should,
                        Box::new(BoostQuery::new(
                            Box::new(FuzzyTermQuery::new_prefix(
                                Term::from_field_text(field, prefix),
                                0,
                                true,
                            )),
                            boost,
                        )),
                    ));
                }
            }
            musts.push((Occur::Must, Box::new(BooleanQuery::new(alternatives))));
        }
        Ok(Some(Box::new(BooleanQuery::new(musts))))
    }
}

/// Multiplier that halves a post's score over about three days.
fn recency(now: i64, created_at: i64) -> Score {
    #[expect(clippy::cast_precision_loss, reason = "a rough weight")]
    let age_days = (now - created_at).max(0) as f32 / 86_400_000.0;
    1.0 / (1.0 + age_days / 3.0)
}

/// The offset and how many to fetch (one extra, to know if there's more),
/// capped at [`MAX_DEPTH`].
fn window(offset: usize, limit: usize) -> Option<(usize, usize)> {
    if offset >= MAX_DEPTH || limit == 0 {
        return None;
    }
    Some((offset, limit.min(MAX_DEPTH - offset) + 1))
}

fn page(mut ids: Vec<String>, limit: usize) -> Hits {
    let more = ids.len() > limit;
    ids.truncate(limit);
    Hits { ids, more }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;
    const NOW: i64 = 1_800_000_000_000;

    fn post(id: &str, body: &str, age_days: i64) -> IndexedPost {
        IndexedPost {
            id: id.into(),
            author_id: "a".into(),
            body: body.into(),
            hashtags: body
                .split_whitespace()
                .filter_map(|w| w.strip_prefix('#'))
                .map(str::to_lowercase)
                .collect(),
            created_at: NOW - age_days * DAY,
            is_reply: false,
        }
    }

    fn user(id: &str, username: &str, name: &str, followers: i64) -> IndexedUser {
        IndexedUser {
            id: id.into(),
            username: username.into(),
            display_name: name.into(),
            bio: String::new(),
            followers,
        }
    }

    fn index() -> (tempfile::TempDir, SearchIndex) {
        let dir = tempfile::tempdir().expect("tempdir");
        let (index, seq) = SearchIndex::open(dir.path()).expect("open");
        assert_eq!(seq, None, "a new index needs building");
        for (id, body, age) in [
            ("p1", "Learning Rust ownership today", 10),
            ("p2", "rust is running fast on the server", 1),
            ("p3", "Sourdough bread recipe #baking", 2),
            ("p4", "My garden tomatoes", 0),
        ] {
            index.upsert_post(&post(id, body, age)).expect("add");
        }
        index
            .upsert_user(&user("u1", "ada", "Ada Lovelace", 10))
            .expect("add");
        index
            .upsert_user(&user("u2", "adam_smith", "Adam Smith", 5_000))
            .expect("add");
        index
            .upsert_user(&user("u3", "grace", "Grace Hopper", 50))
            .expect("add");
        index.commit(7).expect("commit");
        (dir, index)
    }

    fn posts(index: &SearchIndex, query: &str, order: PostOrder) -> Vec<String> {
        index
            .search_posts(query, order, 0, 10, NOW)
            .expect("search")
            .ids
    }

    #[test]
    fn finds_posts_by_word_stem_typo_and_prefix() {
        let (_dir, index) = index();
        // Stemming: "runs" and "running" share a stem.
        assert_eq!(posts(&index, "runs ", PostOrder::Top), ["p2"]);
        // Typo.
        assert_eq!(posts(&index, "sourdugh ", PostOrder::Top), ["p3"]);
        // Prefix of the word being typed.
        assert_eq!(posts(&index, "tomat", PostOrder::Top), ["p4"]);
        // Every word has to match.
        assert!(posts(&index, "rust bread ", PostOrder::Top).is_empty());
        // Hashtags.
        assert_eq!(posts(&index, "#baking", PostOrder::Top), ["p3"]);
        // Nothing searchable.
        assert!(posts(&index, "  !! ", PostOrder::Top).is_empty());
    }

    #[test]
    fn orders_by_relevance_with_recency_or_by_time() {
        let (_dir, index) = index();
        // Both mention rust; the newer one ranks first in Top too.
        assert_eq!(posts(&index, "rust ", PostOrder::Top), ["p2", "p1"]);
        assert_eq!(posts(&index, "rust ", PostOrder::Latest), ["p2", "p1"]);
    }

    #[test]
    fn people_rank_by_exact_handle_then_followers() {
        let (_dir, index) = index();
        let people = |q: &str| index.search_users(q, 0, 10).expect("search").ids;
        // Exact username wins over a much more followed prefix match.
        assert_eq!(people("@ada"), ["u1", "u2"]);
        // Otherwise followers break ties between similar matches.
        assert_eq!(people("ad"), ["u2", "u1"]);
        assert_eq!(people("hopper"), ["u3"]);
        assert_eq!(people("grase "), ["u3"]);
    }

    #[test]
    fn updates_deletes_and_resumes_from_the_commit() {
        let (dir, index) = index();
        index.delete_post("p4").expect("delete");
        index
            .upsert_post(&post("p3", "Rye bread recipe", 2))
            .expect("update");
        index.commit(9).expect("commit");
        assert!(posts(&index, "tomatoes ", PostOrder::Top).is_empty());
        assert!(posts(&index, "sourdough ", PostOrder::Top).is_empty());
        assert_eq!(posts(&index, "rye ", PostOrder::Top), ["p3"]);
        assert_eq!(index.counts(), (3, 3));
        drop(index);

        let (reopened, seq) = SearchIndex::open(dir.path()).expect("reopen");
        assert_eq!(seq, Some(9));
        assert_eq!(reopened.counts(), (3, 3));
    }

    #[test]
    fn pages_results() {
        let (_dir, index) = index();
        let first = index
            .search_posts("rust ", PostOrder::Latest, 0, 1, NOW)
            .expect("search");
        assert_eq!(
            (first.ids.as_slice(), first.more),
            (&["p2".to_owned()][..], true)
        );
        let second = index
            .search_posts("rust ", PostOrder::Latest, 1, 1, NOW)
            .expect("search");
        assert_eq!(
            (second.ids.as_slice(), second.more),
            (&["p1".to_owned()][..], false)
        );
        assert!(window(MAX_DEPTH, 10).is_none());
    }
}
