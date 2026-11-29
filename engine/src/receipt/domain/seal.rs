//! Why a run was not sealed, and what its seal produced (#1675).
//!
//! @canonical .pi/architecture/modules/receipt.md
//! Implements: ADR-024 §6 (the seal's location and its record), §10 (the crate is the host boundary)
//! Issue: #1675
//!
//! # Why this type exists
//!
//! Measured before it: a host that started without `RIGORIX_HMAC_KEY` accepted a receipt, dispatched
//! the run, and was told
//!
//! ```text
//! the run could not be recorded: the run produced no attestation digest
//! ```
//!
//! Three different conditions produce that sentence and none of them is named in it: no signing key in
//! the process, an engine assembled with sealing switched off, and a store that refused to write. The
//! caller is left to guess, and the guess it needs — "set the environment variable" — is the one the
//! sentence does not support. The reason was recorded, at `error`, in a log the caller does not read.
//!
//! So the absence of a digest is a value with a cause rather than `None`, and the cause is a
//! vocabulary rather than a sentence: [`SealFailure::code`] is what a caller branches on,
//! [`SealFailure::sentence`] is what an operator reads, and the two are produced from one match so
//! they cannot disagree.

use serde::{Deserialize, Serialize};

/// The environment variable this workspace reads its signing key from.
///
/// Named here, once, because a refusal that says "no signing key" and not **where** the key comes from
/// leaves an operator to grep. The harness learns its key from the same name, so the two doors cannot
/// disagree about which variable is missing.
pub const SIGNING_KEY_VARIABLE: &str = "RIGORIX_HMAC_KEY";

/// Why a run that declared a receipt produced no seal.
///
/// The three are different facts with different remedies, which is why they are three codes:
///
/// | code | what happened |
/// |---|---|
/// | `signing_key_absent` | the process has no key, so nothing can be signed |
/// | `sealing_not_wired` | the engine was assembled without a seal (`seal: false`) |
/// | `seal_failed` | a key was present and the store still refused |
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cause", rename_all = "snake_case")]
pub enum SealFailure {
    /// No signing key was available, so an unsigned record was not written.
    ///
    /// `variable` is the name the key is read from, carried rather than spelled into a sentence at
    /// each refusal, so the refusal can say which variable an operator should set.
    SigningKeyAbsent {
        /// The environment variable the key is read from.
        variable: String,
    },

    /// The engine was built with sealing switched off, so there was no store to seal into.
    ///
    /// Distinct from [`Self::SigningKeyAbsent`] because the remedy is the opposite: a key would change
    /// nothing, and the decision that has to move is the one that set `seal: false`.
    SealingNotWired {
        /// The decision that switched it off, in the operator's terms.
        decision: String,
    },

    /// A key was present and the store refused the write.
    ///
    /// `stage` is the store's own (`create`, `write`, `rename`, `refused`, `read`), carried rather
    /// than flattened, because "the write failed" without the stage is not actionable.
    SealFailed {
        /// Which half of the write refused.
        stage: String,
        /// The store's own words.
        detail: String,
    },
}

impl SealFailure {
    /// The cause's own code: what a caller branches on.
    ///
    /// Stable, `snake_case`, and one per variant — the acronym the harness §KEY_ABSENT guard uses is
    /// a different layer's spelling, and this is the engine's.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::SigningKeyAbsent { .. } => "signing_key_absent",
            Self::SealingNotWired { .. } => "sealing_not_wired",
            Self::SealFailed { .. } => "seal_failed",
        }
    }

    /// No key: the default cause, and the name of the variable an operator should set.
    #[must_use]
    pub fn signing_key_absent() -> Self {
        Self::SigningKeyAbsent {
            variable: SIGNING_KEY_VARIABLE.to_string(),
        }
    }

    /// The seal was switched off when the engine was assembled.
    #[must_use]
    pub fn sealing_not_wired() -> Self {
        Self::SealingNotWired {
            decision: "the engine was assembled with `seal: false`, so no attestation store exists"
                .to_string(),
        }
    }

    /// Classify a store refusal that happened with a key present.
    ///
    /// `Unsigned` is the store's own way of saying "no key produced a signature", so it is folded
    /// back into [`Self::SigningKeyAbsent`] rather than reported as a store failure: the remedy is the key,
    /// not the store, and two codes for one cause would be the split this type exists to remove.
    #[must_use]
    pub fn from_store(error: &crate::receipt::infrastructure::AttestationStoreError) -> Self {
        use crate::receipt::infrastructure::AttestationStoreError as Store;
        match error {
            Store::Unsigned { .. } => Self::signing_key_absent(),
            Store::WriteFailed { stage, detail, .. } => Self::SealFailed {
                stage: (*stage).to_string(),
                detail: detail.clone(),
            },
            Store::Refused(refusal) => Self::SealFailed {
                stage: "refused".to_string(),
                detail: refusal.to_string(),
            },
            Store::UnknownExecution { execution_id } => Self::SealFailed {
                stage: "read".to_string(),
                detail: format!("no record exists for execution {execution_id}"),
            },
            Store::InvalidExecutionId { execution_id } => Self::SealFailed {
                stage: "read".to_string(),
                detail: format!("{execution_id:?} cannot name a record"),
            },
        }
    }

    /// What an operator reads: the cause, and what it means for the record.
    #[must_use]
    pub fn sentence(&self) -> String {
        match self {
            Self::SigningKeyAbsent { variable } => format!(
                "no signing key is available in this process ({variable} is unset or empty), so \
                 nothing can be signed and any record written would be one the module's only reader \
                 would refuse"
            ),
            Self::SealingNotWired { decision } => format!(
                "nothing was sealed because {decision}; the observation was measured and is not \
                 recorded anywhere a verifier can read it"
            ),
            Self::SealFailed { stage, detail } => {
                format!("the attestation store refused at {stage}: {detail}")
            }
        }
    }
}

impl std::fmt::Display for SealFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.sentence(), self.code())
    }
}

/// What a run that declared a receipt produced: a digest, a reason there is none, or neither.
///
/// One field, three states — rather than `Option<String>` beside a reason — because the two must
/// agree and two fields that must agree is the shape this module keeps removing. `not_declared` is
/// not an absence of a seal: a run that promised nothing is not a run that broke a promise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SealOutcome {
    /// The run declared no receipt: there is nothing to answer and nothing to seal.
    NotDeclared,

    /// The observation was sealed and `digest` is the reference the envelope carries.
    Sealed {
        /// The digest of the sealed record's canonical bytes.
        digest: String,
    },

    /// The run declared a receipt and is **never sealed**: `cause` says why.
    NeverSealed {
        /// Which of the three conditions produced the absence.
        cause: SealFailure,
    },
}

impl SealOutcome {
    /// A seal that happened.
    #[must_use]
    pub fn sealed(digest: impl Into<String>) -> Self {
        Self::Sealed {
            digest: digest.into(),
        }
    }

    /// A seal that did not happen, with the reason.
    #[must_use]
    pub fn never_sealed(cause: SealFailure) -> Self {
        Self::NeverSealed { cause }
    }

    /// The digest, when one was produced.
    #[must_use]
    pub fn digest(&self) -> Option<&str> {
        match self {
            Self::Sealed { digest } => Some(digest),
            Self::NotDeclared | Self::NeverSealed { .. } => None,
        }
    }

    /// Why there is no digest, when a receipt was declared.
    ///
    /// `None` for `NotDeclared`: a run that promised nothing has no broken promise to explain.
    #[must_use]
    pub fn cause(&self) -> Option<&SealFailure> {
        match self {
            Self::NeverSealed { cause } => Some(cause),
            Self::NotDeclared | Self::Sealed { .. } => None,
        }
    }

    /// The wire spelling of the state, which is also the serde tag.
    #[must_use]
    pub fn state(&self) -> &'static str {
        match self {
            Self::NotDeclared => "not_declared",
            Self::Sealed { .. } => "sealed",
            Self::NeverSealed { .. } => "never_sealed",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three causes are three codes, three sentences and one vocabulary — asserted as a property
    /// of the enum rather than of three call sites, so a fourth cause cannot arrive with a sentence
    /// and no code.
    #[test]
    fn the_three_causes_are_three_codes_and_three_sentences() {
        let causes = [
            SealFailure::signing_key_absent(),
            SealFailure::sealing_not_wired(),
            SealFailure::from_store(
                &crate::receipt::infrastructure::AttestationStoreError::WriteFailed {
                    stage: "write",
                    path: "/state/record-x.json".to_string(),
                    detail: "No space left on device".to_string(),
                },
            ),
        ];
        let codes: std::collections::BTreeSet<&str> =
            causes.iter().map(SealFailure::code).collect();
        let sentences: std::collections::BTreeSet<String> =
            causes.iter().map(SealFailure::sentence).collect();
        assert_eq!(codes.len(), 3, "three causes, three codes: {codes:?}");
        assert_eq!(sentences.len(), 3, "three causes, three sentences");
        assert_eq!(
            codes.into_iter().collect::<Vec<_>>(),
            vec!["seal_failed", "sealing_not_wired", "signing_key_absent"],
            "the codes are the ones the acceptance names"
        );
        assert!(
            causes[0].sentence().contains(SIGNING_KEY_VARIABLE),
            "a missing key names the variable: {}",
            causes[0].sentence()
        );
    }

    /// A run that promised nothing has no cause to report; the states are three, not two.
    #[test]
    fn only_a_declared_receipt_can_be_never_sealed() {
        assert_eq!(SealOutcome::NotDeclared.cause(), None);
        assert_eq!(SealOutcome::NotDeclared.state(), "not_declared");
        let failed = SealOutcome::never_sealed(SealFailure::signing_key_absent());
        assert_eq!(failed.digest(), None);
        assert!(failed.cause().is_some());
        assert_eq!(failed.state(), "never_sealed");
        // The serde tag and `state()` are one value, so a client that reads the JSON and a caller that
        // reads the type cannot be told two different things.
        let json = serde_json::to_value(&failed).expect("serialises");
        assert_eq!(json["state"], "never_sealed");
        assert_eq!(json["cause"]["cause"], "signing_key_absent");
        assert!(
            json["cause"]["variable"].is_string(),
            "and names the variable"
        );
    }
}
