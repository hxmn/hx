//! All that `hx shuttle` runs as root (ADR-0009). No terminal I/O lives here.

pub mod device;
pub mod helper;
pub mod ipc;
pub mod journal;
pub mod linux;
pub mod lock;
pub mod macos;
pub mod network;
pub mod nft;
pub mod pf;
pub mod policy;
pub mod system;
pub mod watch;
