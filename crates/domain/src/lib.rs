//! The domain of dictatingUnicorns: what a dictation means, with no I/O.
//!
//! It depends on `std` and `thiserror` only (checked in CI by
//! `scripts/check-architecture.sh`). The rest of the workspace depends on it,
//! never the other way round.

pub mod action;
mod cell;
pub mod command;
mod formula;
pub mod hallucination;
pub mod history;
pub mod interpret;
pub mod mode;
pub mod numbers;
pub mod session;
pub mod settings;
mod text;
pub mod transcript;
pub mod update;
