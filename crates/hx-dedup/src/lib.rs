//! Domain logic of `hx dedup`. No terminal I/O lives here (ADR-0001).

pub mod apply;
pub mod cache;
pub mod find;
pub mod hash;
pub mod model;
pub mod walk;

pub use apply::{ApplyError, apply, remove_emptied_dirs};
pub use cache::{CACHE_FILE_NAME, CacheError, HashCache};
pub use find::{FindOptions, Found, Progress, find, overlapping};
pub use hash::{Hash, hash_file, same_content};
pub use model::{FileInfo, Match, Mode, Warning};
pub use walk::{Walk, walk};
