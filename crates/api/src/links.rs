//! Link previews: when a post links a page, fetch its title, description
//! and image in the background (through the SSRF-safe fetcher in
//! `althing-unfurl`), store them once per URL, and show them under every
//! post that links it.
//!
//! Preview images are downloaded and re-encoded like uploads, and served
//! from our own media: hotlinking them would tell other sites who reads
//! which posts.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use althing_domain::{ids::MediaId, time::now_ms};
use althing_media::ProcessedImage;
use althing_storage::{
    StorageError,
    links::{LinkPreviewRecord, StoredPreview},
};
use althing_unfurl::{FetchConfig, FetchError, Fetcher, Url};
use tokio::sync::{Notify, watch};

use crate::AppState;

/// Posts older than this don't get previews fetched in the background.
const BACKFILL_WINDOW_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// Links fetched per background batch, and at once.
const BATCH: u32 = 16;
const PARALLEL: usize = 4;
/// A failed link is tried again after this long.
const RETRY_FAILED_MS: i64 = 24 * 60 * 60 * 1000;

pub struct LinkPreviews {
    fetcher: Fetcher,
    wake: Notify,
    /// One lock per URL being fetched, so the composer and the background
    /// worker never fetch the same page at once (the second save would
    /// delete the image the first one stored).
    in_flight: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl LinkPreviews {
    pub(crate) fn new(allow_private: bool) -> Result<Self, FetchError> {
        Ok(Self {
            fetcher: Fetcher::new(&FetchConfig {
                allow_private,
                ..FetchConfig::default()
            })?,
            wake: Notify::new(),
            in_flight: Mutex::new(HashMap::new()),
        })
    }

    /// The lock for `url`, created if nobody holds one.
    fn lock_for(&self, url: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self
            .in_flight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(locks.entry(url.to_owned()).or_default())
    }

    /// Drops `url`'s lock once nobody else is waiting on it.
    fn release(&self, url: &str, lock: Arc<tokio::sync::Mutex<()>>) {
        let mut locks = self
            .in_flight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // The map's reference plus ours: no one else wants it.
        if Arc::strong_count(&lock) <= 2 {
            locks.remove(url);
        }
    }

    /// New posts have links to fetch.
    pub fn wake(&self) {
        self.wake.notify_one();
    }
}

/// Runs until shutdown: fetches previews for new posts' links as they
/// come, and sweeps for missed ones every few minutes.
pub async fn run(state: AppState, mut shutdown: watch::Receiver<()>) {
    let mut sweep = tokio::time::interval(Duration::from_secs(5 * 60));
    loop {
        tokio::select! {
            () = state.links().wake.notified() => {}
            _ = sweep.tick() => {}
            _ = shutdown.changed() => break,
        }
        loop {
            match process_pending(&state).await {
                Ok(n) if n == BATCH as usize => continue, // more waiting
                Ok(_) => break,
                Err(error) => {
                    tracing::warn!(%error, "link preview batch failed");
                    break;
                }
            }
        }
    }
}

/// Fetches previews for recent posts' links that have none yet. Returns
/// how many links it tried.
pub async fn process_pending(state: &AppState) -> Result<usize, StorageError> {
    let urls = state
        .db()
        .links()
        .pending(BACKFILL_WINDOW_MS, RETRY_FAILED_MS, BATCH)
        .await?;
    let count = urls.len();
    let mut tasks = tokio::task::JoinSet::new();
    for chunk in urls.chunks(count.div_ceil(PARALLEL).max(1)) {
        let state = state.clone();
        let chunk = chunk.to_vec();
        tasks.spawn(async move {
            for url in chunk {
                fetch_and_store(&state, &url).await?;
            }
            Ok::<_, StorageError>(())
        });
    }
    while let Some(result) = tasks.join_next().await {
        match result {
            Ok(outcome) => outcome?,
            Err(error) => tracing::warn!(%error, "link preview task panicked"),
        }
    }
    Ok(count)
}

/// The preview for `url`: stored, or fetched now. `None` if the page has
/// nothing to show or can't be fetched (including refused addresses).
pub async fn preview(
    state: &AppState,
    url: &str,
) -> Result<Option<LinkPreviewRecord>, StorageError> {
    match state.db().links().get(url).await? {
        Some(StoredPreview::Ok(record)) => return Ok(Some(record)),
        Some(StoredPreview::Failed { fetched_at }) if now_ms() - fetched_at < RETRY_FAILED_MS => {
            return Ok(None);
        }
        _ => {}
    }
    fetch_and_store(state, url).await
}

/// Fetches `url`'s preview and stores the outcome, success or not. If
/// another fetch of the same URL is running, waits for it and uses its
/// result instead.
async fn fetch_and_store(
    state: &AppState,
    url: &str,
) -> Result<Option<LinkPreviewRecord>, StorageError> {
    let started = now_ms();
    let lock = state.links().lock_for(url);
    let result = {
        let _guard = lock.lock().await;
        match state.db().links().get(url).await? {
            // Fetched (or found unusable) while we waited.
            Some(StoredPreview::Ok(record)) => Ok(Some(record)),
            Some(StoredPreview::Failed { fetched_at }) if fetched_at >= started => Ok(None),
            _ => fetch_and_store_now(state, url).await,
        }
    };
    state.links().release(url, lock);
    result
}

async fn fetch_and_store_now(
    state: &AppState,
    url: &str,
) -> Result<Option<LinkPreviewRecord>, StorageError> {
    match fetch(state, url).await {
        Ok(Some(record)) => {
            if let Some(old) = state.db().links().save(record.clone()).await? {
                state.media().remove(&old).await;
            }
            Ok(Some(record))
        }
        Ok(None) => {
            state.db().links().save_failed(url).await?;
            Ok(None)
        }
        Err(error) => {
            tracing::debug!(%url, %error, "no link preview");
            state.db().links().save_failed(url).await?;
            Ok(None)
        }
    }
}

async fn fetch(state: &AppState, url: &str) -> Result<Option<LinkPreviewRecord>, FetchError> {
    let parsed = Url::parse(url).map_err(|_| FetchError::InvalidUrl("unparseable"))?;
    let fetcher = &state.links().fetcher;
    let meta = fetcher.page(&parsed).await?;
    if !meta.is_useful() {
        return Ok(None);
    }

    // The image is optional: a page without one still gets a card.
    let mut image = None;
    if let Some(image_url) = &meta.image {
        match fetcher.image(image_url).await {
            Ok(bytes) => {
                let processed = tokio::task::spawn_blocking(move || {
                    althing_media::process_preview_image(&bytes)
                })
                .await;
                match processed {
                    Ok(Ok(processed)) => image = Some(processed),
                    Ok(Err(error)) => tracing::debug!(%error, "preview image rejected"),
                    Err(error) => tracing::warn!(%error, "preview image task failed"),
                }
            }
            Err(error) => tracing::debug!(%error, "preview image not fetched"),
        }
    }
    let (image_path, image_width, image_height) = match image {
        Some(image) => {
            let path = format!("previews/{}.{}", MediaId::new(), ProcessedImage::EXTENSION);
            let (width, height) = (image.width, image.height);
            match state.media().save(&path, image.bytes).await {
                Ok(()) => (Some(path), Some(i64::from(width)), Some(i64::from(height))),
                Err(error) => {
                    tracing::warn!(%error, "couldn't save a preview image");
                    (None, None, None)
                }
            }
        }
        None => (None, None, None),
    };

    Ok(Some(LinkPreviewRecord {
        url: url.to_owned(),
        title: meta.title,
        description: meta.description,
        site_name: meta.site_name,
        image_path,
        image_width,
        image_height,
    }))
}
