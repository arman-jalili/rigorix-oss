//! The attestation a resumed run earns (#1691, ADR-029 D2).
//!
//! @canonical .pi/architecture/modules/orchestrator.md
//! Implements: ADR-029 D2 (the resume seals), D4 (a second seal writes nothing)
//! Issue: #1691
//!
//! # Why this file exists
//!
//! A run paused for approval is not sealed (D1): `run_from_template` returns before the seal with
//! `NeverSealed { run_not_terminal }`, because the only record available there is an observation of a
//! run that had not run — the shape #1691 measured, where a paused run handed back
//! `expectation_met false`, `no result for step 'write'`, `observed_iterations 0`.
//!
//! Nothing then sealed the run that *did* happen. `approve_execution` re-derived a status and stopped,
//! so the only record of a completed run was the one that said it never ran.
//!
//! # The three inputs, and where each comes from
//!
//! A seal answers a declaration with an observation, so it needs three things, and the resume has a
//! different source for each than the fresh path does:
//!
//! | input | fresh path | resume path |
//! |---|---|---|
//! | the declaration | the `RunFromTemplateInput` | the receipt store, keyed by execution and written before the graph |
//! | the record | the task results `execute_graph` returned | the resumed node states |
//! | the observation | the effect recorder's snapshots | the tree the run named, read by `declared_gaps` |
//!
//! The third is the honest gap and it is stated rather than papered over: the resume path has no
//! recorder, so a step's effect set is empty **and the step says why** (`Enum` variant
//! `effects::EffectObservation::NotRecorded`). Re-sealing an empty observation as if it were a
//! measurement would be #1676 with a newer timestamp.
//!
//! # What this does not do
//!
//! It does not report the outcome to the caller: `ApproveExecutionOutput` is a published DTO (engine,
//! MCP facade, server, CLI and the action all construct or read it), and a new field is a contract
//! change that this slice does not need — the record is read from the store, by the same door a
//! verifier uses. Filed rather than decided here.

use super::*;

impl OrchestratorServiceImpl {
    /// Seal the run a resume produced, when it is terminal (#1691).
    ///
    /// Returns the outcome so the caller can log it; nothing here can fail the approval, because an
    /// approval that succeeded and a seal that did not are two facts and only the first is the
    /// caller's request.
    pub(super) async fn seal_resumed(
        &self,
        execution_id: uuid::Uuid,
        paused: Option<&crate::state_persistence::domain::ExecutionState>,
    ) -> crate::receipt::SealOutcome {
        // ── 1. Is the run over? ──
        // The resumed status is derived by the same rule the fresh path uses (#1688), so a resume that
        // ran nothing is `NothingRan` — not terminal, and therefore not sealed: the record would be
        // the same observation of nothing, one resume later.
        let node_states = match self
            .execution_service
            .get_execution_state(exec_dto::GetExecutionStateInput {
                dag_id: execution_id,
            })
            .await
        {
            Ok(state) => state.node_states,
            Err(error) => {
                let cause = crate::receipt::SealFailure::seal_failed(
                    "read",
                    format!("the resumed execution state could not be read: {error}"),
                );
                tracing::error!(
                    %execution_id,
                    cause = cause.code(),
                    "attestation not sealed at resume: {cause}"
                );
                return crate::receipt::SealOutcome::never_sealed(cause);
            }
        };
        let status = Self::resumed_status(&node_states);
        if !status.is_terminal() {
            let cause = crate::receipt::SealFailure::run_not_terminal(format!("{status:?}"));
            tracing::info!(
                %execution_id,
                cause = cause.code(),
                "attestation not sealed at resume: {cause}"
            );
            return crate::receipt::SealOutcome::never_sealed(cause);
        }

        // ── 2. The tree the run named ──
        // From the paused state, recorded at the pause for exactly this read. `None` is a state file
        // written before the field existed (or one this engine did not write): the seal says so
        // instead of naming the process's own directory, which is #1676's defect in a new place.
        let Some(repo_root) = paused.and_then(|state| state.repo_root.clone()) else {
            let cause = crate::receipt::SealFailure::seal_failed(
                "read",
                "the paused state records no workspace root, so the resume cannot name the tree the \
                 run was admitted under",
            );
            tracing::error!(
                %execution_id,
                cause = cause.code(),
                "attestation not sealed at resume: {cause}"
            );
            return crate::receipt::SealOutcome::never_sealed(cause);
        };

        // ── 3. The declaration, re-read and re-verified ──
        // A run that declared no receipt has nothing to answer. A run that declared one has it in the
        // store, sealed before the graph (ADR-024 §6 rule 2), and it is verified again here against
        // the same workspace identity: a declaration that no longer verifies is a declaration this
        // record cannot be about.
        let declaration = match crate::receipt::infrastructure::FileReceiptStore::new(
            self.sealed_state_dir(&repo_root),
            &repo_root,
        )
        .get(execution_id)
        {
            Ok((receipt, digest)) => {
                let reverified: Result<_, String> =
                    crate::receipt::workspace_identity(&repo_root)
                        .map_err(|refusal| refusal.to_string())
                        .and_then(|workspace| {
                            crate::receipt::verify(&receipt, &workspace)
                                .map_err(|refusals| {
                                    refusals
                                        .iter()
                                        .map(std::string::ToString::to_string)
                                        .collect::<Vec<_>>()
                                        .join("; ")
                                })
                        });
                match reverified {
                    Ok(verified) => Some(verified),
                    Err(detail) => {
                        let cause = crate::receipt::SealFailure::seal_failed(
                            "read",
                            format!(
                                "the declaration sealed at digest {digest} does not verify against \
                                 this workspace any more ({detail})"
                            ),
                        );
                        tracing::error!(
                            %execution_id,
                            cause = cause.code(),
                            "attestation not sealed at resume: {cause}"
                        );
                        return crate::receipt::SealOutcome::never_sealed(cause);
                    }
                }
            }
            Err(crate::receipt::infrastructure::ReceiptStoreError::NotFound { .. }) => None,
            Err(error) => {
                let cause = crate::receipt::SealFailure::seal_failed(
                    "read",
                    format!("the sealed declaration could not be read: {error}"),
                );
                tracing::error!(
                    %execution_id,
                    cause = cause.code(),
                    "attestation not sealed at resume: {cause}"
                );
                return crate::receipt::SealOutcome::never_sealed(cause);
            }
        };

        // ── 4. The record, from the resumed node states ──
        // Same two questions the fresh path asks of its task results, answered from the map the
        // executor maintains. `TaskStatus` is exhaustive here with no wildcard: a new executor status
        // is a compile error, not a step that silently reads as "never ran".
        let outcomes: Vec<effects::StepOutcome<'_>> = node_states
            .values()
            .map(|node| effects::StepOutcome {
                name: node.node_name.as_str(),
                status: match node.status {
                    crate::execution_engine::domain::NodeStatus::Completed => TaskStatus::Success,
                    crate::execution_engine::domain::NodeStatus::Failed => TaskStatus::Failure,
                    crate::execution_engine::domain::NodeStatus::Skipped => TaskStatus::Skipped,
                    // A node that never dispatched is a step that never ran: `IntentMismatch` is the
                    // R2 halt, and the record says "the step never ran" rather than implying an
                    // outcome it did not have.
                    crate::execution_engine::domain::NodeStatus::Pending
                    | crate::execution_engine::domain::NodeStatus::Ready
                    | crate::execution_engine::domain::NodeStatus::Running
                    | crate::execution_engine::domain::NodeStatus::AwaitingApproval
                    | crate::execution_engine::domain::NodeStatus::IntentMismatch => {
                        TaskStatus::Pending
                    }
                },
                error: node.last_error.as_deref(),
            })
            .collect();

        // ── 5. The budget echo ──
        // The fresh path echoes the planning pipeline's tokens; a resume has no planning phase, so it
        // asks the budget service what it committed for this execution. A service that does not
        // answer contributes zero — the same number a fresh run writes when nothing was planned — and
        // the echo is `enforced: false` either way, so it is a report, not a limit.
        let observed_tokens = match self
            .budget_service
            .get_status(budget_app::GetBudgetStatusInput { execution_id })
            .await
        {
            Ok(status) => u64::from(status.tokens_used),
            Err(error) => {
                tracing::warn!(
                    %execution_id,
                    %error,
                    "the budget service did not report this execution; the record's echo is zero"
                );
                0
            }
        };

        // ── 6. Seal ──
        self.seal_attestation(
            &repo_root,
            None,
            declaration.as_ref(),
            &outcomes,
            observed_tokens,
            effects::EffectObservation::NotRecorded {
                reason: "this run was resumed after an approval pause and the resume path has no \
                         effect recorder, so no effect set was observed; the declared paths were \
                         checked in the tree the run named",
            },
        )
    }
}