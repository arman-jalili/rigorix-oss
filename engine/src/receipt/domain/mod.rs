//! The receipt's domain: the declaration, the observation, the refusals, the canonical form.
//!
//! @canonical .pi/architecture/modules/receipt.md
//! Implements: ADR-024 §4 (the field set), §5 (workspace), §6 (the seal's location rule)

pub mod attestation;
pub mod digest;
pub mod receipt;
pub mod refusal;
pub mod schema;
pub mod seal;
