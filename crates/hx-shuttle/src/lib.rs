//! Domain logic of `hx shuttle`. No terminal I/O lives here (ADR-0001).
//! Everything that runs as root is in the crate `hx-shuttle-root`.

pub mod activity;
pub mod config;
pub mod dial;
pub mod fast_path;
pub mod fd;
pub mod fetch;
pub mod hidden;
pub mod link;
pub mod mux;
pub mod net;
pub mod preflight;
pub mod protocol;
pub mod quic;
pub mod relay;
pub mod root_helper;
pub mod server;
pub mod session;
pub mod ssh;
pub mod statistics;
pub mod transport;
pub mod watchdog;

pub use config::ShuttleConfig;
