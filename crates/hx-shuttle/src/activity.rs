//! What programs do with the tunnel: their connections and DNS lookups, for
//! whoever shows them. Only the latest are kept, and only in memory: they
//! tell where the user has been.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::choice::Transport;
use crate::net::packet::FlowKey;

/// How long a connection is still reported after its end, so that short and
/// refused ones can be seen.
const ENDED_FOR: Duration = Duration::from_secs(5);

/// Ended connections kept at most.
const MAX_ENDED: usize = 100;

const MAX_LOOKUPS: usize = 100;

/// Addresses whose names are remembered. Programs and the system cache
/// answers, so a name may be needed long after its lookup.
const MAX_NAMES: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The server has not reached the target yet.
    Connecting,
    Open,
    Refused,
    Unreachable,
    Closed,
}

/// A connection that is being carried. Its flow counts the bytes.
#[derive(Debug)]
pub struct Connection {
    id: u64,
    key: FlowKey,
    name: Option<String>,
    via: Transport,
    start: Instant,
    state: Mutex<State>,
    pub up: AtomicU64,
    pub down: AtomicU64,
}

impl Connection {
    pub fn set(&self, state: State) {
        *lock(&self.state) = state;
    }

    fn info(&self) -> ConnectionInfo {
        ConnectionInfo {
            id: self.id,
            port: self.key.program.port(),
            target: self.key.target,
            name: self.name.clone(),
            via: self.via,
            state: *lock(&self.state),
            age: self.start.elapsed(),
            up: self.up.load(Ordering::Relaxed),
            down: self.down.load(Ordering::Relaxed),
        }
    }
}

/// A connection at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionInfo {
    /// Grows with every connection.
    pub id: u64,
    /// The port of the program.
    pub port: u16,
    pub target: SocketAddrV4,
    /// The name last looked up that led to the address. Another name may
    /// share the address, so this is a good guess.
    pub name: Option<String>,
    pub via: Transport,
    pub state: State,
    pub age: Duration,
    /// Payload bytes from the program.
    pub up: u64,
    /// Payload bytes for the program.
    pub down: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Addresses(Vec<IpAddr>),
    /// Records without an address, and how many. There may be none.
    Records(u16),
    NoSuchName,
    /// The resolver answered with this error code.
    Error(u8),
    /// None came, or it cannot be read.
    Missing,
}

/// A DNS query over UDP that is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookup {
    pub name: String,
    /// The type of record, such as `AAAA`.
    pub kind: String,
    pub answer: Answer,
    pub took: Duration,
    /// When it was over.
    pub end: Instant,
}

/// Everything there is to show, the oldest first.
#[derive(Debug, Default)]
pub struct Snapshot {
    pub connections: Vec<ConnectionInfo>,
    pub lookups: Vec<Lookup>,
}

#[derive(Debug, Default)]
pub struct Activity(Mutex<Book>);

#[derive(Debug, Default)]
struct Book {
    next: u64,
    connections: BTreeMap<u64, Arc<Connection>>,
    ended: VecDeque<(Instant, Arc<Connection>)>,
    lookups: VecDeque<Lookup>,
    names: HashMap<Ipv4Addr, String>,
}

impl Activity {
    pub fn open(&self, key: FlowKey, via: Transport) -> Arc<Connection> {
        let mut book = lock(&self.0);
        let connection = Arc::new(Connection {
            id: book.next,
            key,
            name: book.names.get(key.target.ip()).cloned(),
            via,
            start: Instant::now(),
            state: Mutex::new(State::Connecting),
            up: AtomicU64::new(0),
            down: AtomicU64::new(0),
        });
        book.next += 1;
        book.connections
            .insert(connection.id, Arc::clone(&connection));
        connection
    }

    pub fn close(&self, connection: &Connection) {
        {
            let mut state = lock(&connection.state);
            if matches!(*state, State::Connecting | State::Open) {
                *state = State::Closed;
            }
        }
        let mut book = lock(&self.0);
        if let Some(connection) = book.connections.remove(&connection.id) {
            book.ended.push_back((Instant::now(), connection));
        }
        if book.ended.len() > MAX_ENDED {
            book.ended.pop_front();
        }
    }

    pub fn looked_up(&self, lookup: Lookup) {
        let mut book = lock(&self.0);
        if let Answer::Addresses(addresses) = &lookup.answer {
            if book.names.len() + addresses.len() > MAX_NAMES {
                // Rare, and the names in use are soon looked up again.
                book.names.clear();
            }
            for address in addresses {
                if let IpAddr::V4(address) = address {
                    book.names.insert(*address, lookup.name.clone());
                }
            }
        }
        book.lookups.push_back(lookup);
        if book.lookups.len() > MAX_LOOKUPS {
            book.lookups.pop_front();
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let mut book = lock(&self.0);
        book.ended.retain(|(end, _)| end.elapsed() < ENDED_FOR);
        let ended = book.ended.iter().map(|(_, connection)| connection);
        let mut connections: Vec<ConnectionInfo> = ended
            .chain(book.connections.values())
            .map(|connection| connection.info())
            .collect();
        connections.sort_by_key(|connection| connection.id);
        Snapshot {
            connections,
            lookups: book.lookups.iter().cloned().collect(),
        }
    }
}

/// A panic elsewhere is no reason to stop the tunnel.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(target: &str) -> FlowKey {
        FlowKey {
            program: "198.18.0.1:40000".parse().unwrap(),
            target: target.parse().unwrap(),
        }
    }

    fn lookup(name: &str, addresses: &[&str]) -> Lookup {
        Lookup {
            name: name.into(),
            kind: "A".into(),
            answer: Answer::Addresses(addresses.iter().map(|ip| ip.parse().unwrap()).collect()),
            took: Duration::ZERO,
            end: Instant::now(),
        }
    }

    #[test]
    fn connections_have_the_name_that_led_to_them() {
        let activity = Activity::default();
        activity.looked_up(lookup("one.example", &["192.0.2.1", "192.0.2.2"]));
        activity.looked_up(lookup("two.example", &["192.0.2.2", "2001:db8::1"]));
        for target in ["192.0.2.1:443", "192.0.2.2:443", "192.0.2.3:443"] {
            activity.open(key(target), Transport::Ssh);
        }
        let names: Vec<_> = activity
            .snapshot()
            .connections
            .into_iter()
            .map(|connection| connection.name)
            .collect();
        let expected = [Some("one.example"), Some("two.example"), None];
        assert_eq!(names, expected.map(|name| name.map(String::from)));
    }

    #[test]
    fn ended_connections_stay_for_a_moment() {
        let activity = Activity::default();
        let refused = activity.open(key("192.0.2.1:443"), Transport::Ssh);
        let closed = activity.open(key("192.0.2.1:443"), Transport::Quic);
        let _open = activity.open(key("192.0.2.1:443"), Transport::Quic);
        refused.set(State::Refused);
        closed.set(State::Open);
        activity.close(&closed);
        activity.close(&refused);
        let states: Vec<_> = activity
            .snapshot()
            .connections
            .iter()
            .map(|connection| connection.state)
            .collect();
        assert_eq!(states, [State::Refused, State::Closed, State::Connecting]);
    }

    #[test]
    fn memory_is_bounded() {
        let activity = Activity::default();
        for n in 0..(MAX_NAMES as u32 + 10) {
            let connection = activity.open(key("192.0.2.1:443"), Transport::Ssh);
            activity.close(&connection);
            let address = Ipv4Addr::from(n).to_string();
            activity.looked_up(lookup("example.com", &[&address]));
        }
        let book = lock(&activity.0);
        assert!(book.connections.is_empty());
        assert_eq!(book.ended.len(), MAX_ENDED);
        assert_eq!(book.lookups.len(), MAX_LOOKUPS);
        assert!(book.names.len() <= MAX_NAMES);
    }
}
