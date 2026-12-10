//! The use cases of dictatingUnicorns and the ports (traits) they drive.
//!
//! It depends on the domain (`crossbeam-channel` and `thiserror` aside): the
//! technologies behind each port live in the infrastructure crate.

pub mod audio;
pub mod dictation_service;
pub mod errors;
pub mod ports;
pub mod use_cases;

#[cfg(any(test, feature = "fakes"))]
pub mod fakes;
