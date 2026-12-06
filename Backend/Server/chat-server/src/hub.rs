//! The open chat sockets, grouped by username.
//!
//! A user may have the app open on more than one device, so each name owns a list of channels.
//! The map is behind one mutex and a send is an unbounded queue push, so a handler can address
//! every participant without awaiting anything: a socket that has gone away is discovered by
//! the failed send and dropped from its list.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;
use uuid::Uuid;

/// How long a socket may stay silent before it stops counting as online.
///
/// The browser answers the protocol pings this server sends every 25 seconds, and the page sends
/// its own every 20, so a live client touches its connection well inside this window even from a
/// background tab. A closed tab, a suspended phone or a proxy holding a dead upstream open sends
/// nothing, and after this long the recipient is treated as offline and an email is allowed.
const PRESENCE_TIMEOUT: Duration = Duration::from_secs(70);

struct Connection {
    id: Uuid,
    tx: UnboundedSender<Value>,
    last_seen: Instant,
    /// Whether the page on this socket says it is on screen. A visible page already shows the
    /// message, so no push notification is sent for it.
    visible: bool,
}

#[derive(Default)]
pub struct Hub {
    connections: Mutex<HashMap<String, Vec<Connection>>>,
}

impl Hub {
    pub fn add(&self, username: &str, tx: UnboundedSender<Value>) -> Uuid {
        let id = Uuid::now_v7();
        let mut connections = self.connections.lock().expect("hub lock poisoned");
        connections
            .entry(username.to_string())
            .or_default()
            .push(Connection {
                id,
                tx,
                last_seen: Instant::now(),
                visible: false,
            });
        id
    }

    /// Record whether the page on this socket is on screen. It sends this when it connects and
    /// whenever the browser tells it the visibility changed.
    pub fn set_visible(&self, username: &str, id: Uuid, visible: bool) {
        let mut connections = self.connections.lock().expect("hub lock poisoned");
        if let Some(list) = connections.get_mut(username) {
            if let Some(connection) = list.iter_mut().find(|connection| connection.id == id) {
                connection.visible = visible;
            }
        }
    }

    /// Record that the client on this socket is still there. Called for every inbound frame;
    /// browsers answer protocol pings without the page doing anything.
    pub fn touch(&self, username: &str, id: Uuid) {
        let mut connections = self.connections.lock().expect("hub lock poisoned");
        if let Some(list) = connections.get_mut(username) {
            if let Some(connection) = list.iter_mut().find(|connection| connection.id == id) {
                connection.last_seen = Instant::now();
            }
        }
    }

    pub fn remove(&self, username: &str, id: Uuid) {
        let mut connections = self.connections.lock().expect("hub lock poisoned");
        let Some(list) = connections.get_mut(username) else {
            return;
        };
        list.retain(|connection| connection.id != id);
        if list.is_empty() {
            connections.remove(username);
        }
    }

    /// Queue an event for every open socket of one user.
    pub fn send(&self, username: &str, event: &Value) {
        let mut connections = self.connections.lock().expect("hub lock poisoned");
        if let Some(list) = connections.get_mut(username) {
            // A closed receiver means that tab has gone; it is dropped here rather than left to
            // accumulate for the life of the process.
            list.retain(|connection| connection.tx.send(event.clone()).is_ok());
            if list.is_empty() {
                connections.remove(username);
            }
        }
    }

    /// Whether the user has an open socket right now.
    ///
    /// A receiver whose other end has gone is dropped here, so an entry that has not been
    /// noticed yet does not count as online. The caller checks this after sending the socket
    /// events, which also prunes dead entries.
    pub fn is_online(&self, username: &str) -> bool {
        self.is_online_for(username, PRESENCE_TIMEOUT)
    }

    fn is_online_for(&self, username: &str, max_idle: Duration) -> bool {
        let connections = self.connections.lock().expect("hub lock poisoned");
        let Some(list) = connections.get(username) else {
            return false;
        };
        // Idle entries are not removed here: the socket task still owns the connection and a
        // frame from the client has to be able to make it live again.
        list.iter().any(|connection| {
            !connection.tx.is_closed() && connection.last_seen.elapsed() < max_idle
        })
    }

    /// Whether the reader is looking at the chat right now. A push notification is skipped for
    /// a visible page: the message is already in front of them. A stale socket does not count.
    pub fn is_visible(&self, username: &str) -> bool {
        let connections = self.connections.lock().expect("hub lock poisoned");
        let Some(list) = connections.get(username) else {
            return false;
        };
        list.iter().any(|connection| {
            !connection.tx.is_closed()
                && connection.last_seen.elapsed() < PRESENCE_TIMEOUT
                && connection.visible
        })
    }

    /// How many live sockets are open, for `/health`.
    pub fn connections(&self) -> usize {
        self.connections
            .lock()
            .expect("hub lock poisoned")
            .values()
            .flatten()
            .filter(|connection| {
                !connection.tx.is_closed()
                    && connection.last_seen.elapsed() < PRESENCE_TIMEOUT
            })
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn one_user_can_have_several_open_sockets() {
        let hub = Hub::default();
        let (alice_phone, mut phone) = tokio::sync::mpsc::unbounded_channel();
        let (alice_laptop, mut laptop) = tokio::sync::mpsc::unbounded_channel();
        hub.add("alice", alice_phone);
        hub.add("alice", alice_laptop);
        assert_eq!(hub.connections(), 2);

        hub.send("alice", &json!({"type": "message"}));
        assert!(phone.try_recv().is_ok());
        assert!(laptop.try_recv().is_ok());
    }

    #[test]
    fn removing_one_socket_leaves_the_other() {
        let hub = Hub::default();
        let (first_tx, _first) = tokio::sync::mpsc::unbounded_channel();
        let (second_tx, mut second) = tokio::sync::mpsc::unbounded_channel();
        let first = hub.add("alice", first_tx);
        hub.add("alice", second_tx);

        hub.remove("alice", first);
        assert_eq!(hub.connections(), 1);
        hub.send("alice", &json!({"type": "message"}));
        assert!(second.try_recv().is_ok());
    }

    #[test]
    fn a_connected_user_is_online_and_a_dropped_one_is_not() {
        let hub = Hub::default();
        let (tx, receiver) = tokio::sync::mpsc::unbounded_channel();
        hub.add("alice", tx);
        assert!(hub.is_online("alice"));
        assert!(!hub.is_online("bob"));

        drop(receiver);
        assert!(!hub.is_online("alice"));
    }

    #[test]
    fn a_visible_socket_is_the_reader_looking_at_the_page() {
        let hub = Hub::default();
        let (tx, _receiver) = tokio::sync::mpsc::unbounded_channel();
        let id = hub.add("alice", tx);
        assert!(!hub.is_visible("alice"));

        hub.set_visible("alice", id, true);
        assert!(hub.is_visible("alice"));
        assert!(hub.is_online("alice"));

        hub.set_visible("alice", id, false);
        assert!(!hub.is_visible("alice"));
    }

    #[test]
    fn a_silent_socket_stops_counting_as_online() {
        let hub = Hub::default();
        let (tx, _receiver) = tokio::sync::mpsc::unbounded_channel();
        let id = hub.add("alice", tx);
        let window = Duration::from_secs(5);
        assert!(hub.is_online_for("alice", window));

        // Backdate the connection instead of sleeping, so the test cannot race the clock.
        {
            let mut connections = hub.connections.lock().unwrap();
            connections.get_mut("alice").unwrap()[0].last_seen =
                Instant::now() - Duration::from_secs(10);
        }
        assert!(!hub.is_online_for("alice", window));

        hub.touch("alice", id);
        assert!(hub.is_online_for("alice", window));
    }

    #[test]
    fn a_closed_socket_is_dropped_when_the_next_event_is_sent() {
        let hub = Hub::default();
        let (tx, receiver) = tokio::sync::mpsc::unbounded_channel();
        hub.add("alice", tx);
        drop(receiver);

        hub.send("alice", &json!({"type": "message"}));
        assert_eq!(hub.connections(), 0);
    }
}
