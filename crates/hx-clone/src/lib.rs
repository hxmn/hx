//! Domain logic of `hx clone`. No terminal I/O lives here (ADR-0001).
//!
//! [`list_repositories`] asks the forge what a [`Profile`] has, and
//! [`clone_all`] clones what is missing (ADR-0017).

mod api;
pub mod clone;
pub mod list;
pub mod profile;
pub mod token;

pub use api::ApiError;
pub use clone::{CloneError, CloneOptions, Outcome, Protocol, Repository, clone_all};
pub use list::{RemoteRepository, list_repositories};
pub use profile::{Forge, Profile, ProfileError};
pub use token::{Token, TokenSource};
