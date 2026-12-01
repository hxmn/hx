//! Domain logic of `hx dedup`. No terminal I/O lives here (ADR-0001).

pub mod hash;
pub mod model;
pub mod walk;

pub use hash::{Hash, hash_file, same_content};
pub use model::{FileInfo, Match, Mode, Warning};
pub use walk::{Walk, walk};
