//! What programs do with the tunnel: their latest connections and DNS lookups.
//! They tell where the user has been, so never store them.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::net::packet::FlowKey;
use crate::transport::Transport;

const MAX_ENDED_AGE: Duration = Duration::from_secs(5);

const MAX_ENDED: usize = 100;

const MAX_LOOKUPS: usize = 100;

const MAX_NAMES: usize = 10_000;

/// What became of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    /// The server has not reached the target yet.
    Connecting,
    /// Both sides may send.
    Open,
    /// The target did not take it.
    Refused,
    /// Nothing answered at the other end.
    Unreachable,
    /// Both sides are done.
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
    state: Mutex<ConnectionState>,
    /// Bytes from the program.
    pub up: AtomicU64,
    /// Bytes to the program.
    pub down: AtomicU64,
}

impl Connection {
    /// Changes the state, unless the connection is closed already.
    pub fn set_state(&self, state: ConnectionState) {
        *lock(&self.state) = state;
    }

    fn snapshot(&self) -> ConnectionSnapshot {
        ConnectionSnapshot {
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
pub struct ConnectionSnapshot {
    /// Grows with every connection.
    pub id: u64,
    /// The port of the program.
    pub port: u16,
    /// Where the program connects to.
    pub target: SocketAddrV4,
    /// The name last looked up that led to the address. Another name may
    /// share the address, so this is a good guess.
    pub name: Option<String>,
    /// The way it took.
    pub via: Transport,
    /// What became of it.
    pub state: ConnectionState,
    /// How long ago it was opened.
    pub age: Duration,
    /// Payload bytes from the program.
    pub up: u64,
    /// Payload bytes for the program.
    pub down: u64,
}

/// What a lookup brought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DnsAnswer {
    /// The addresses of the name.
    Addresses(Vec<IpAddr>),
    /// Records without an address, and how many. There may be none.
    Records(u16),
    /// There is no such name.
    NoSuchName,
    /// The resolver answered with this error code.
    Error(u8),
    /// None came, or it cannot be read.
    Missing,
}

/// A DNS query over UDP that is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookup {
    /// The name that was looked up.
    pub name: String,
    /// The type of record, such as `AAAA`.
    pub record_type: String,
    /// What came back.
    pub answer: DnsAnswer,
    /// How long it took.
    pub took: Duration,
    /// When it was over.
    pub end: Instant,
}

/// Everything there is to show, the oldest first.
#[derive(Debug, Default)]
pub struct Snapshot {
    /// Sorted by when they were opened.
    pub connections: Vec<ConnectionSnapshot>,
    /// Sorted by when they were over.
    pub lookups: Vec<Lookup>,
}

/// The connections and lookups of a session.
#[derive(Debug, Default)]
pub struct Activity(Mutex<Records>);

#[derive(Debug, Default)]
struct Records {
    next: u64,
    connections: BTreeMap<u64, Arc<Connection>>,
    ended: VecDeque<(Instant, Arc<Connection>)>,
    lookups: VecDeque<Lookup>,
    names: HashMap<Ipv4Addr, String>,
}

impl Activity {
    /// Adds a connection that a program has opened.
    pub fn open(&self, key: FlowKey, via: Transport) -> Arc<Connection> {
        let mut book = lock(&self.0);
        let connection = Arc::new(Connection {
            id: book.next,
            key,
            name: book.names.get(key.target.ip()).cloned(),
            via,
            start: Instant::now(),
            state: Mutex::new(ConnectionState::Connecting),
            up: AtomicU64::new(0),
            down: AtomicU64::new(0),
        });
        book.next += 1;
        book.connections
            .insert(connection.id, Arc::clone(&connection));
        connection
    }

    /// Marks a connection as closed.
    pub fn close(&self, connection: &Connection) {
        {
            let mut state = lock(&connection.state);
            if matches!(*state, ConnectionState::Connecting | ConnectionState::Open) {
                *state = ConnectionState::Closed;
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

    /// Adds a lookup, and drops the oldest when there are too many.
    pub fn add_lookup(&self, lookup: Lookup) {
        let mut book = lock(&self.0);
        if let DnsAnswer::Addresses(addresses) = &lookup.answer {
            if book.names.len() + addresses.len() > MAX_NAMES {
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

    /// A copy of everything, to show.
    pub fn snapshot(&self) -> Snapshot {
        let mut book = lock(&self.0);
        book.ended.retain(|(end, _)| end.elapsed() < MAX_ENDED_AGE);
        let ended = book.ended.iter().map(|(_, connection)| connection);
        let mut connections: Vec<ConnectionSnapshot> = ended
            .chain(book.connections.values())
            .map(|connection| connection.snapshot())
            .collect();
        connections.sort_by_key(|connection| connection.id);
        Snapshot {
            connections,
            lookups: book.lookups.iter().cloned().collect(),
        }
    }
}

// A panic of the display must not stop the tunnel: docs/adrs/ADR-0009-shuttle-tunnel-and-lock.md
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
            record_type: "A".into(),
            answer: DnsAnswer::Addresses(addresses.iter().map(|ip| ip.parse().unwrap()).collect()),
            took: Duration::ZERO,
            end: Instant::now(),
        }
    }

    #[test]
    fn connections_have_the_name_that_led_to_them() {
        let activity = Activity::default();
        activity.add_lookup(lookup("one.example", &["192.0.2.1", "192.0.2.2"]));
        activity.add_lookup(lookup("two.example", &["192.0.2.2", "2001:db8::1"]));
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
        refused.set_state(ConnectionState::Refused);
        closed.set_state(ConnectionState::Open);
        activity.close(&closed);
        activity.close(&refused);
        let states: Vec<_> = activity
            .snapshot()
            .connections
            .iter()
            .map(|connection| connection.state)
            .collect();
        assert_eq!(
            states,
            [
                ConnectionState::Refused,
                ConnectionState::Closed,
                ConnectionState::Connecting
            ]
        );
    }

    #[test]
    fn old_connections_and_lookups_are_forgotten() {
        let activity = Activity::default();
        for n in 0..u32::try_from(MAX_NAMES).unwrap() + 10 {
            let connection = activity.open(key("192.0.2.1:443"), Transport::Ssh);
            activity.close(&connection);
            let address = Ipv4Addr::from(n).to_string();
            activity.add_lookup(lookup("example.com", &[&address]));
        }
        let book = lock(&activity.0);
        assert!(book.connections.is_empty());
        assert_eq!(book.ended.len(), MAX_ENDED);
        assert_eq!(book.lookups.len(), MAX_LOOKUPS);
        assert!(book.names.len() <= MAX_NAMES);
    }
}
