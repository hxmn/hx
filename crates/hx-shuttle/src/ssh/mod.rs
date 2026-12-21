//! Starts the server helper through the system's `ssh`.

pub mod bootstrap;
pub mod command;
pub mod config;
pub mod destination;

pub use destination::Destination;
