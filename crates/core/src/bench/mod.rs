//! FFB performance tests (port of `test.py` and the chart modules).

pub mod analysis;
pub mod run;
pub mod signal;

pub use analysis::{analyze, from_csv, to_csv, Metrics, RawData, Report};
