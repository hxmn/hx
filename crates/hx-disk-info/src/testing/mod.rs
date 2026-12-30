//! Tests of a device. They only read (ADR-0016).

pub(crate) mod device;
pub mod self_test;
pub mod speed;
pub mod surface;

use serde::{Deserialize, Serialize};

pub(crate) use device::RawDevice;

/// The width of the picture of a device: how many places are measured.
pub const PLACES: usize = 60;

/// How much is tested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestLevel {
    /// Read speed and the short self-test: minutes.
    Lite,
    /// Read speed and the extended self-test, or a read of every byte: hours.
    Full,
}

/// How far a test is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    /// What is being done.
    pub step: Step,
    /// How much of it is done, in percent.
    pub percent: u64,
    /// More about reading every byte.
    pub reading: Option<Reading>,
    /// For how many seconds the device has not answered, once that is unusual.
    pub silence: Option<u64>,
}

impl Progress {
    fn new(step: Step, percent: u64) -> Self {
        Self {
            step,
            percent,
            reading: None,
            silence: None,
        }
    }
}

/// How far the read of every byte is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    /// Bytes read.
    pub done: u64,
    /// Bytes to read.
    pub total: u64,
    /// Bytes per second so far, once that means something.
    pub rate: Option<u64>,
    /// Blocks that could not be read.
    pub bad_blocks: usize,
}

/// What a test is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    /// Large reads at places spread over the device.
    Speed,
    /// Small reads at random places.
    Latency,
    /// Every byte.
    Surface,
    /// The self-test of the drive with this id.
    SelfTest(String),
}

/// Why a device could not be tested.
#[derive(Debug, thiserror::Error)]
pub enum TestError {
    /// It cannot be opened.
    #[error("cannot open the device")]
    Open(#[source] std::io::Error),
    /// There is nothing to read.
    #[error("the device is too small")]
    TooSmall,
    /// No read has worked.
    #[error("cannot read the device")]
    Read(#[source] std::io::Error),
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "a speed is rounded to whole bytes, and floats saturate"
)]
fn bytes_per_second(bytes: u64, seconds: f64) -> u64 {
    (bytes as f64 / seconds.max(1e-9)) as u64
}
