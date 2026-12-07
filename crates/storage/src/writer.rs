//! The single-writer actor.
//!
//! SQLite allows one writer at a time. Instead of letting request handlers
//! race for the write lock (and fail with `SQLITE_BUSY` under load), one Tokio
//! task owns the only write connection. Handlers send it a transaction as an
//! async closure over an `mpsc` channel and get the result back on a `oneshot`
//! channel. The bounded channel applies back-pressure when writes pile up.

use std::{future::Future, pin::Pin, time::Duration};

use sqlx::{Connection, SqliteConnection};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

use crate::StorageError;

/// A boxed, sendable future. Write closures return one of these.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A unit of work executed by the actor against the write connection.
type Job = Box<dyn for<'c> FnOnce(&'c mut SqliteConnection) -> BoxFuture<'c, ()> + Send>;

/// Helper that gives the compiler the higher-ranked signature it needs to
/// infer the closure's type.
fn job<F>(f: F) -> Job
where
    F: for<'c> FnOnce(&'c mut SqliteConnection) -> BoxFuture<'c, ()> + Send + 'static,
{
    Box::new(f)
}

/// A cheap, cloneable handle for submitting write transactions.
#[derive(Clone)]
pub struct Writer {
    jobs: mpsc::Sender<Job>,
    committed: watch::Sender<u64>,
}

impl Writer {
    /// Spawns the actor task, which takes ownership of `conn`.
    pub fn spawn(conn: SqliteConnection, queue_capacity: usize) -> (Self, WriterTask) {
        let (jobs, mut rx) = mpsc::channel::<Job>(queue_capacity);

        let handle = tokio::spawn(async move {
            let mut conn = conn;
            while let Some(job) = rx.recv().await {
                job(&mut conn).await;
            }
            // Every `Writer` handle has been dropped: all queued work is done.
            if let Err(error) = conn.close().await {
                tracing::warn!(%error, "error while closing the write connection");
            }
            tracing::debug!("database writer stopped");
        });

        let (committed, _) = watch::channel(0);
        (Self { jobs, committed }, WriterTask(handle))
    }

    /// Changes after every successful commit (the value counts commits).
    /// Background workers wait on it to react to new outbox events at once
    /// instead of polling. Every receiver sees every change, and a change
    /// made while a receiver isn't waiting is still seen by its next wait.
    #[must_use]
    pub fn commit_signal(&self) -> watch::Receiver<u64> {
        self.committed.subscribe()
    }

    /// Runs `f` inside a transaction on the write connection.
    ///
    /// The transaction commits if `f` returns `Ok` and rolls back if it returns
    /// `Err`. Keep the closure short: no network or file I/O inside it.
    ///
    /// ```ignore
    /// let id = writer.transaction(move |conn| Box::pin(async move {
    ///     sqlx::query("INSERT INTO ...").bind(x).execute(&mut *conn).await?;
    ///     Ok(new_id)
    /// })).await?;
    /// ```
    pub async fn transaction<T, F>(&self, f: F) -> Result<T, StorageError>
    where
        T: Send + 'static,
        F: for<'c> FnOnce(&'c mut SqliteConnection) -> BoxFuture<'c, Result<T, StorageError>>
            + Send
            + 'static,
    {
        self.try_transaction(f).await
    }

    /// Like [`Writer::transaction`], but the closure can fail with a domain
    /// error `E` (e.g. "that post was deleted"), which also rolls back.
    pub async fn try_transaction<T, E, F>(&self, f: F) -> Result<T, E>
    where
        T: Send + 'static,
        E: From<StorageError> + Send + 'static,
        F: for<'c> FnOnce(&'c mut SqliteConnection) -> BoxFuture<'c, Result<T, E>> + Send + 'static,
    {
        let (reply_tx, reply_rx) = oneshot::channel();
        let committed = self.committed.clone();

        let work = job(move |conn| {
            Box::pin(async move {
                let result = run_in_transaction(conn, f).await;
                if result.is_ok() {
                    committed.send_modify(|count| *count = count.wrapping_add(1));
                }
                // The caller may have gone away (e.g. request cancelled); that's fine.
                let _ = reply_tx.send(result);
            })
        });

        self.jobs
            .send(work)
            .await
            .map_err(|_| StorageError::WriterClosed)?;
        reply_rx.await.map_err(|_| StorageError::WriterClosed)?
    }
}

async fn run_in_transaction<T, E, F>(conn: &mut SqliteConnection, f: F) -> Result<T, E>
where
    E: From<StorageError>,
    F: for<'c> FnOnce(&'c mut SqliteConnection) -> BoxFuture<'c, Result<T, E>>,
{
    let mut tx = conn.begin().await.map_err(StorageError::from)?;
    let value = f(&mut tx).await?; // an early return drops `tx`, which rolls back
    tx.commit().await.map_err(StorageError::from)?;
    Ok(value)
}

/// The writer actor's task. Await [`WriterTask::shutdown`] during shutdown,
/// after every [`Writer`] handle has been dropped, to make sure queued writes
/// are finished.
pub struct WriterTask(JoinHandle<()>);

impl WriterTask {
    /// Waits for the actor to finish queued work, giving up after `timeout`.
    pub async fn shutdown(self, timeout: Duration) {
        match tokio::time::timeout(timeout, self.0).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::error!(%error, "database writer task failed"),
            Err(_) => tracing::error!(
                ?timeout,
                "database writer did not stop in time; some writes may be lost"
            ),
        }
    }
}
