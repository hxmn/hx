//! Domain logic of `hx dedup`. No terminal I/O lives here (ADR-0001).

pub mod apply;
pub mod cache;
pub mod find;
pub mod hash;
pub mod model;
pub mod walk;

pub use apply::{ApplyError, apply, remove_emptied_dirs};
pub use cache::{CACHE_FILE_NAME, CacheError, HashCache};
pub use find::{FindOptions, Found, Progress, find_matches, overlapping_dir};
pub use hash::{Hash, has_same_content, hash_file};
pub use model::{Match, Mode, ScannedFile, Warning};
pub use walk::{Walk, walk};
