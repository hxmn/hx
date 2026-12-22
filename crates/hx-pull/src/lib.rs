//! Domain logic of `hx pull`. No terminal I/O lives here (ADR-0001).
//!
//! [`discover()`] finds the repositories, [`pull_all`] fetches them and
//! fast-forwards their branches (ADR-0011).

mod git;
pub mod model;
pub mod pull;
pub mod scan;

pub use model::{Outcome, Repo, SkipReason, Step, Warning};
pub use pull::{PARALLEL, PullError, PullOptions, pull_all};
pub use scan::{Discovery, ScanError, ScanOptions, discover};
