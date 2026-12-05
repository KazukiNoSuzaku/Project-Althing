//! An in-memory hub that pushes messages to users' open connections.
//!
//! Each online user has one [`broadcast`] channel; every connection they have
//! open (one per browser tab) holds a [`Subscription`] to it. Sending to a
//! user who isn't connected costs one hash lookup and does nothing.
//!
//! The hub holds no history. A connection that falls behind or reconnects
//! catches up from the database (see the API's WebSocket handler), so a
//! message lost here is never lost for good.
//!
//! ```
//! # tokio_test_block_on(async {
//! use althing_realtime::Hub;
//!
//! let hub: Hub<&'static str> = Hub::new(16);
//! let mut tab = hub.subscribe("ada");
//! assert_eq!(hub.send("ada", "hello"), 1);
//! assert_eq!(tab.recv().await, Ok("hello"));
//! # });
//! # fn tokio_test_block_on(f: impl std::future::Future<Output = ()>) {
//! #     tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(f)
//! # }
//! ```

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
};

use tokio::sync::broadcast;

pub use tokio::sync::broadcast::error::RecvError;

type Channels<M> = Mutex<HashMap<String, broadcast::Sender<M>>>;

/// Routes messages of type `M` to the connections of each user. Cheap to clone.
pub struct Hub<M> {
    channels: Arc<Channels<M>>,
    capacity: usize,
}

impl<M> Clone for Hub<M> {
    fn clone(&self) -> Self {
        Self {
            channels: Arc::clone(&self.channels),
            capacity: self.capacity,
        }
    }
}

impl<M: Clone + Send + 'static> Hub<M> {
    /// `capacity` is how many messages one connection may fall behind before
    /// it misses some (and is told so with [`RecvError::Lagged`]).
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            channels: Arc::default(),
            capacity: capacity.max(1),
        }
    }

    /// Opens a connection for `user`. Messages sent to the user from now on
    /// arrive on it, until it's dropped.
    #[must_use]
    pub fn subscribe(&self, user: &str) -> Subscription<M> {
        let mut channels = lock(&self.channels);
        let receiver = match channels.get(user) {
            Some(sender) => sender.subscribe(),
            None => {
                let (sender, receiver) = broadcast::channel(self.capacity);
                channels.insert(user.to_owned(), sender);
                receiver
            }
        };
        Subscription {
            receiver,
            user: user.to_owned(),
            channels: Arc::downgrade(&self.channels),
        }
    }

    /// Sends `message` to every open connection of `user`. Returns how many
    /// connections it was sent to (0 when the user is offline).
    pub fn send(&self, user: &str, message: M) -> usize {
        lock(&self.channels)
            .get(user)
            .and_then(|sender| sender.send(message).ok())
            .unwrap_or(0)
    }

    /// Whether `user` has at least one open connection.
    #[must_use]
    pub fn is_online(&self, user: &str) -> bool {
        lock(&self.channels).contains_key(user)
    }

    /// Every user with at least one open connection.
    #[must_use]
    pub fn online_users(&self) -> Vec<String> {
        lock(&self.channels).keys().cloned().collect()
    }

    /// Number of open connections across all users.
    #[must_use]
    pub fn connection_count(&self) -> usize {
        lock(&self.channels)
            .values()
            .map(broadcast::Sender::receiver_count)
            .sum()
    }
}

/// One open connection. Dropping the last one of a user takes them offline.
pub struct Subscription<M> {
    receiver: broadcast::Receiver<M>,
    user: String,
    channels: Weak<Channels<M>>,
}

impl<M: Clone> Subscription<M> {
    /// The next message. [`RecvError::Lagged`] means this connection fell
    /// behind and missed some; the client should refetch what it shows.
    pub async fn recv(&mut self) -> Result<M, RecvError> {
        self.receiver.recv().await
    }

    #[must_use]
    pub fn user(&self) -> &str {
        &self.user
    }
}

impl<M> Drop for Subscription<M> {
    fn drop(&mut self) {
        let Some(channels) = self.channels.upgrade() else {
            return; // the hub is gone
        };
        let mut channels = lock(&channels);
        // Our own receiver is still alive here, so "1" means it's the last.
        // Subscribing happens under the same lock, so this can't race.
        if channels
            .get(&self.user)
            .is_some_and(|sender| sender.receiver_count() <= 1)
        {
            channels.remove(&self.user);
        }
    }
}

/// A panic while holding the lock can't leave the map inconsistent (every
/// change is a single insert or remove), so a poisoned lock is still usable.
fn lock<M>(channels: &Channels<M>) -> MutexGuard<'_, HashMap<String, broadcast::Sender<M>>> {
    channels.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn delivers_to_every_tab_of_the_user_only() {
        let hub = Hub::new(8);
        let mut tab1 = hub.subscribe("ada");
        let mut tab2 = hub.subscribe("ada");
        let mut other = hub.subscribe("bob");

        assert_eq!(hub.send("ada", 1), 2);
        assert_eq!(tab1.recv().await, Ok(1));
        assert_eq!(tab2.recv().await, Ok(1));

        hub.send("bob", 2);
        assert_eq!(other.recv().await, Ok(2), "bob gets only his own message");
        assert_eq!(hub.connection_count(), 3);
    }

    #[test]
    fn offline_users_get_nothing() {
        let hub: Hub<u8> = Hub::new(8);
        assert_eq!(hub.send("nobody", 1), 0);
        assert!(!hub.is_online("nobody"));
    }

    #[test]
    fn closing_the_last_tab_takes_the_user_offline() {
        let hub: Hub<u8> = Hub::new(8);
        let tab1 = hub.subscribe("ada");
        let tab2 = hub.subscribe("ada");
        assert_eq!(hub.online_users(), vec!["ada".to_owned()]);

        drop(tab1);
        assert!(hub.is_online("ada"), "one tab is still open");
        drop(tab2);
        assert!(!hub.is_online("ada"));
        assert_eq!(hub.connection_count(), 0);
    }

    #[tokio::test]
    async fn a_slow_connection_learns_it_missed_messages() {
        let hub = Hub::new(2);
        let mut tab = hub.subscribe("ada");
        for n in 0..5 {
            hub.send("ada", n);
        }
        assert_eq!(tab.recv().await, Err(RecvError::Lagged(3)));
        assert_eq!(tab.recv().await, Ok(3), "then continues with what's left");
    }

    #[test]
    fn subscriptions_outliving_the_hub_drop_cleanly() {
        let hub: Hub<u8> = Hub::new(8);
        let tab = hub.subscribe("ada");
        drop(hub);
        drop(tab);
    }
}
