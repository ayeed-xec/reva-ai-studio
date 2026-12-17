//! Traits and value types for every external system REVA AI Studio talks to.
//!
//! Each port is an object-safe trait so the host can hold it as `Arc<dyn Port>`
//! and choose the adapter from configuration. The `fakes` feature adds an
//! in-process implementation of every port; the `contract` feature adds the
//! test suites that fakes and real adapters must both pass.
//!
//! ```
//! use studio_ports::blobs::BlobKey;
//!
//! let key = BlobKey::new("labs/intro-to-numpy/v3/bundle.zip")?;
//! assert_eq!(key.as_str(), "labs/intro-to-numpy/v3/bundle.zip");
//! # Ok::<(), studio_ports::value::InvalidValue>(())
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod blobs;
pub mod class_records;
pub mod datasets;
pub mod experiments;
pub mod gpu;
pub mod grading;
pub mod identity;
pub mod inference;
pub mod lab_hours;
pub mod labs;
pub mod live_class;
pub mod metering;
pub mod metrics;
pub mod notebooks;
pub mod notifier;
pub mod planning;
pub mod roster;
pub mod seats;
pub mod submissions;
pub mod traces;
pub mod value;

#[cfg(feature = "contract")]
pub mod contract;
#[cfg(feature = "fakes")]
pub mod fakes;
