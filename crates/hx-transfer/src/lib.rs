//! Domain logic of `hx copy` and `hx move`. No terminal I/O lives here
//! (ADR-0001).

mod assign;
pub mod carry;
pub mod date;
pub mod format;
pub mod model;
pub mod name;
pub mod name_date;
pub mod place;
pub mod plan;
pub mod scan;
pub mod source;

pub use carry::{Carried, Outcome, TransferError, carry_out};
pub use format::{Format, FormatError, Token};
pub use model::{Action, DateSource, FileDate, Item, Kind, Warning};
pub use name::Target;
pub use plan::{Plan, PlanOptions, Progress, plan_transfer};
pub use source::PlanError;
