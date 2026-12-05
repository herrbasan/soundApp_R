//! What SoundApp R is, for its installer and its updater.
//!
//! The installer binary is in `src/main.rs`; the app links this library so both
//! sides read the same `SetupSpec`.

pub mod spec;
