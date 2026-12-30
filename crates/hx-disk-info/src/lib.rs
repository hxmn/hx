//! Domain logic of `hx disk-info`. No terminal I/O lives here (ADR-0001).
//!
//! [`read_disk`] reads what every user may see. [`inspect()`] does what may need
//! root: the health of the drives, volume groups and the tests. [`assess`]
//! judges both (ADR-0016).

mod graph;
pub mod inspect;
mod linux;
mod macos;
pub mod model;
pub mod raid;
pub mod read;
pub mod smart;
pub mod testing;
mod tool;
pub mod verdict;
pub mod volume;

pub use inspect::{Inspection, Request, inspect};
pub use model::{
    Activity, DiskInfo, Drive, Filesystem, Layer, LayerKind, Medium, Mount, Partition, RaidRole,
    Space,
};
pub use read::{ReadError, list_drives, read_disk};
pub use smart::Smart;
pub use testing::{Progress, TestLevel};
pub use verdict::{Finding, Verdict, assess, verdict};
