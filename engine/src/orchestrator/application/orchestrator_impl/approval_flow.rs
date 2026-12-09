//! Approval flow for `OrchestratorServiceImpl` (extracted from
//! `orchestrator_impl.rs`, #916): engine-session approval with cross-process
//! hydration. The coordinator's `approve_execution` delegates here.

use super::*;

impl OrchestratorServiceImpl {
    pub(super) async fn approve_execution_flow(
        &self,
        input: ApproveExecutionInput,
    ) -> Result<ApproveExecutionOutput, OrchestratorError> {
        // 0a. The paused state, read **before** the resume (#1691, ADR-029 D2).
        // The resume is asked for an execution id and a step list; the tree the run named and the
        // declaration it was admitted under are facts about the run, so they are read from the state
        // the pause wrote. Read here rather than after, because a resume rewrites the state it
        // resumes and the pause's own record is what the seal is about.
        let paused = self
            .state_manager
            .load_state(state_dto::LoadStateInput {
                execution_id: input.execution_id,
            })
            .await
            .ok()
            .map(|loaded| loaded.state);

        // 0. Approve in the engine session. If the session is not in this
        // process's memory (GAP-3 cross-process resume), hydrate it from the
        // persisted ExecutionState first, then approve. Single approve call:
        // a second call would see the node already marked Ready and be
        // correctly denied by the GAP-H-07 gate.
        let approve_out = match self
            .execution_service
            .approve_node(exec_dto::ApproveNodeInput {
                dag_id: input.execution_id,
                step_names: input.step_names.clone(),
                approver_id: input.approver_id.clone(),
                authority: input.authority.clone(),
                decision_context: None,
                token_claims_ref: input.token_claims_ref.clone(),
            })
            .await
        {
            Ok(out) => out,
            Err(crate::execution_engine::domain::ExecutionError::NodeNotFound { node_id }) => {
                tracing::info!(
                    %node_id,
                    "approve_execution: session not in this process — hydrating from persisted state"
                );
                let loaded = self
                    .state_manager
                    .load_state(state_dto::LoadStateInput {
                        execution_id: input.execution_id,
                    })
                    .await
                    .map_err(|e| OrchestratorError::Internal {
                        detail: format!("Failed to load paused execution state: {e}"),
                        source_module: "orchestrator".into(),
                    })?;
                let Some(graph) = loaded.state.graph.clone() else {
                    return Err(OrchestratorError::Internal {
                        detail: format!(
                            "Execution {} has no resumable graph in state",
                            input.execution_id
                        ),
                        source_module: "orchestrator".into(),
                    });
                };
                let node_states = loaded.state.exec_node_states.clone().unwrap_or_default();
                let approved: std::collections::HashSet<uuid::Uuid> =
                    loaded.state.approved.iter().copied().collect();
                self.execution_service
                    .hydrate_execution(exec_dto::HydrateExecutionInput {
                        dag_id: input.execution_id,
                        graph,
                        node_states,
                        approved,
                        started_at: loaded.state.started_at,
                        // #1609: the paused state carries the trigger's attribution, so the
                        // resumed envelope can report it instead of writing `None`.
                        repository: loaded.state.repository.clone(),
                        author: loaded.state.author.clone(),
                    })
                    .await
                    .map_err(|e| OrchestratorError::Internal {
                        detail: format!("Failed to hydrate execution session: {e}"),
                        source_module: "orchestrator".into(),
                    })?;
                // #1235: the hydrated approve is the same approval — carry
                // the approving identity, never drop it on the second attempt.
                self.execution_service
                    .approve_node(exec_dto::ApproveNodeInput {
                        dag_id: input.execution_id,
                        step_names: input.step_names.clone(),
                        approver_id: input.approver_id.clone(),
                        authority: input.authority.clone(),
                        decision_context: None,
                        token_claims_ref: input.token_claims_ref.clone(),
                    })
                    .await
                    .map_err(|e| OrchestratorError::Internal {
                        detail: format!("Failed to approve execution steps: {e}"),
                        source_module: "orchestrator".into(),
                    })?
            }
            Err(e) => {
                return Err(OrchestratorError::Internal {
                    detail: format!("Failed to approve execution steps: {e}"),
                    source_module: "orchestrator".into(),
                });
            }
        };

        // 1. Resume the paused execution if no steps remain pending.
        let mut resumed = false;
        if approve_out.still_pending.is_empty() {
            resumed = self
                .execution_service
                .resume_execution(exec_dto::ResumeExecutionInput {
                    dag_id: input.execution_id,
                })
                .await
                .is_ok();
        }

        // 2. Seal the run the resume produced (#1691, ADR-029 D2).
        //
        // The pause wrote no attestation (D1), so before this the only record of a completed run was
        // the one that said it never ran. Sealing here is not a second opinion about the pause: it is
        // the first record of a run that has now happened, made of the resumed node states and the
        // declaration re-read from the store. A resume that is still pending seals nothing and says
        // which absence it is; a second seal of the same observation is the store's `already_sealed`
        // (D4), not a second row.
        if resumed {
            let outcome = self
                .seal_resumed(input.execution_id, paused.as_ref())
                .await;
            match &outcome {
                crate::receipt::SealOutcome::Sealed { digest } => tracing::info!(
                    execution_id = %input.execution_id,
                    %digest,
                    "the resumed run was sealed"
                ),
                other => tracing::info!(
                    execution_id = %input.execution_id,
                    state = other.state(),
                    cause = other.cause().map(crate::receipt::SealFailure::code).unwrap_or("-"),
                    "the resumed run was not sealed"
                ),
            }
        }

        // 3. Sync the orchestrator's current execution status.
        if let Some(s) = self.current_execution.write().await.as_mut() {
            s.status = if resumed {
                match self
                    .execution_service
                    .get_execution_state(exec_dto::GetExecutionStateInput {
                        dag_id: input.execution_id,
                    })
                    .await
                {
                    // #1688: the resume path decides by the same rule as the fresh one. It used to
                    // answer `Completed` for a session that held no terminal node at all — an
                    // approval granted for a step that then never dispatched — which is the second
                    // half of "a run that ran nothing is not Completed".
                    Ok(state) => Self::resumed_status(&state.node_states),
                    // The state could not be read after a resume that reported success. Reporting
                    // `Completed` here was a third guess; the honest answer is that nothing was
                    // observed to have run.
                    Err(_) => ExecutionStatus::NothingRan,
                }
            } else {
                ExecutionStatus::PendingApproval
            };
        }

        Ok(ApproveExecutionOutput {
            execution_id: input.execution_id,
            approved: approve_out.approved,
            not_found: approve_out.not_found,
            still_pending: approve_out.still_pending,
            resumed,
            denied_reasons: approve_out.denied_reasons,
        })
    }
}
