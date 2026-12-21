//! Domain logic of `hx shuttle`. No terminal I/O lives here (ADR-0001).
//! Everything that runs as root is in the crate `hx-shuttle-root`.

pub mod config;
pub mod mux;
pub mod proto;
pub mod relay;
pub mod server;
pub mod state;
pub mod stats;

pub use config::ShuttleConfig;
