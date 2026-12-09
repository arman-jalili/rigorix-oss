//! Implementation of `OrchestratorService`.
//!
//! @canonical .pi/architecture/modules/orchestrator.md#orchestrator-impl
//! Implements: Issue #339 — OrchestratorService concrete implementation
//! Issue: #339

use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::orchestrator::domain::record::EventInfoStatus;
use crate::orchestrator::domain::record::ExecutionContext;
use crate::orchestrator::domain::record::ExecutionEventInfo;
use crate::orchestrator::domain::record::ExecutionRecord;
use crate::orchestrator::domain::record::ExecutionStatus;
use crate::orchestrator::domain::record::PlanningMetadata;
use crate::orchestrator::domain::record::TaskResult;
use crate::orchestrator::domain::record::TaskStatus;
use crate::orchestrator::domain::{OrchestratorConfig, OrchestratorError};

use super::dto::{
    ApproveExecutionInput, ApproveExecutionOutput, CancelInput, CancelOutput, EvidenceStatus,
    NodeState, PlanFromTemplateInput, PlanOnlyInput, PlanOnlyOutput, RunFromTemplateInput,
    RunInput, RunOutput, StatusOutput,
};
use super::service::OrchestratorService;

// DTO submodule aliases
use crate::audit::application as audit_app;
use crate::budget_tracking::application as budget_app;
use crate::cancellation::application as cancel_app;
use crate::code_graph::application::CodeGraphService as CodeGraphServiceTrait;
use crate::code_graph::application::service::CodeGraphFormatter as CodeGraphFormatterTrait;
use crate::code_graph::application::service_impl::CodeGraphFormatterImpl;
use crate::event_system::application as event_app;
use crate::execution_engine::application::{dto as exec_dto, service as exec_svc};
use crate::identity::domain::IdentityRef;
use crate::plan_validation::application::dto::ValidateInput;
use crate::plan_validation::application::service::ValidationLoopService;
use crate::plan_validation::domain::loop_config::ValidationLoopConfig;
use crate::planning::application::dto as planning_dto;
use crate::policy_engine::application::dto::EvaluatePolicyInput;
use crate::policy_engine::application::engine::PolicyEngineService;
use crate::policy_engine::domain::{DiffScope, LaneBlocker, LaneContext, ReviewStatus};
use crate::quality_gates::application::dto::{ClassifyTestScopeInput, EvaluateGateInput};
use crate::quality_gates::application::service::QualityGateService;
use crate::scored_evaluation::application::ScoredEvaluationService;
use crate::scored_evaluation::application::dto::EvaluateInput as ScoredEvalInput;
use crate::scored_evaluation::domain::Rubric;
use crate::sequence_policy::application::dto::PlannedStep;
use crate::sequence_policy::application::service::SequencePolicyService;
use crate::state_persistence::application::{dto as state_dto, service as state_svc};

mod effect_key;
mod effects;
mod helpers;
mod policy_pipeline;

mod approval_flow;
mod resume_seal;

pub struct OrchestratorServiceImpl {
    config: OrchestratorConfig,
    planning_pipeline: Arc<dyn crate::planning::application::PlanningPipelineService>,
    execution_service: Arc<dyn exec_svc::ParallelExecutionService>,
    state_manager: Arc<dyn state_svc::StateManagerService>,
    cancellation_service: Arc<dyn cancel_app::CancellationService>,
    event_bus: Arc<dyn event_app::EventBusService>,
    audit_service: Option<Arc<dyn audit_app::AuditService>>,
    budget_service: Arc<dyn budget_app::LlmBudgetService>,
    code_graph_service: Option<Arc<dyn CodeGraphServiceTrait>>,
    quality_gate_service: Option<Arc<dyn QualityGateService>>,
    scored_evaluation_service: Option<Arc<dyn ScoredEvaluationService>>,
    policy_engine: Option<Arc<dyn PolicyEngineService>>,
    validation_loop_service: Option<Arc<dyn ValidationLoopService>>,
    sequence_policy_service: Option<Arc<dyn SequencePolicyService>>,
    /// The declared isolation the run's spawned steps executed under (#1487).
    ///
    /// ADR-016: the envelope records what produced a decision, including the
    /// regime. Two runs whose `run_command` steps ran under different boundaries
    /// must not be indistinguishable in the record.
    sandbox: Option<Arc<crate::tools::application::shell_policy::SandboxDeclaration>>,
    /// The key an attestation is signed with, when the deployment wired one (#1527 P3).
    ///
    /// The same variable the audit envelope is signed with — one deployment, one key — read once at
    /// construction rather than at the write, so a run cannot be signed by a key its host did not
    /// have when it was built.
    attestation_key: Option<String>,
    /// Whether this engine seals, and where (#1527 P3, #1570, #1675).
    ///
    /// Before #1675 this was `Option<PathBuf>`: `None` meant "the default directory for this
    /// repository", so an engine assembled with `seal: false` and one that simply did not name a
    /// directory were the same value — and the first wrote a record nobody could read while the second
    /// wrote one the caller could. Two conditions, one representation, and the refusal that named
    /// neither.
    seal_mode: SealMode,
    current_execution: Arc<RwLock<Option<CurrentExecutionState>>>,
}

#[derive(Debug, Clone)]
struct CurrentExecutionState {
    execution_id: Uuid,
    status: ExecutionStatus,
    nodes: Vec<NodeState>,
    #[allow(dead_code)]
    started_at: chrono::DateTime<chrono::Utc>,
}

/// The evidence references a run's audit envelope carries (#1527).
///
/// A struct rather than two `Option<String>` parameters, because `record_evidence(…, None, None)`
/// says nothing about which `None` is the receipt and which is the attestation — and the P3 change
/// fills the second one, so the two must be distinguishable at every call site that passes them.
#[derive(Debug, Clone, Default)]
struct EnvelopeReferences {
    /// The digest of the receipt the run was admitted under. `None` when it declared none.
    receipt_digest: Option<String>,
    /// The digest of the signed attestation. `None` until a run produces one (P3).
    attestation_digest: Option<String>,
}

/// Whether this engine seals what it observes, and where (#1675).
///
/// Three states rather than `Option<PathBuf>`, because "no directory named" and "sealing switched
/// off" are different decisions that the old representation made identical — and a refusal cannot
/// name a cause it cannot tell from its neighbour.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SealMode {
    /// Seal into [`crate::receipt::default_state_dir`] for the run's repository.
    Default,
    /// Seal into the directory the host named.
    At(std::path::PathBuf),
    /// Seal nothing; the run reports [`SealFailure::sealing_not_wired`].
    Disabled,
}

impl EnvelopeReferences {
    /// A run that referenced nothing: no receipt declared, no attestation observed.
    const fn none() -> Self {
        Self {
            receipt_digest: None,
            attestation_digest: None,
        }
    }
}

impl OrchestratorServiceImpl {
    /// The error a refused receipt becomes, carrying **every** refusal.
    ///
    /// `kinds` is comma-separated and stable so a caller can branch; `detail` keeps each refusal's
    /// own sentence, because "the receipt was refused" without saying which rule fired is a refusal
    /// an author cannot act on.
    fn receipt_refused(
        refusals: Vec<crate::receipt::domain::refusal::ReceiptRefusal>,
    ) -> OrchestratorError {
        let kinds = refusals
            .iter()
            .map(crate::receipt::domain::refusal::ReceiptRefusal::kind)
            .collect::<Vec<_>>()
            .join(",");
        let detail = refusals
            .iter()
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        OrchestratorError::ReceiptRefused { kinds, detail }
    }

    /// Build the attestation this run can honestly write, and seal it (#1527 P3).
    ///
    /// The answer is a [`SealOutcome`], not an `Option`: `NotDeclared` when the run promised nothing
    /// (an attestation with no receipt digest would be an observation of a promise nobody made),
    /// `Sealed` with the digest the envelope references, and `NeverSealed` **with the cause** when the
    /// seal did not happen — no key, sealing switched off, or a store that refused (#1675).
    ///
    /// Before #1675 the last case was `None` plus a line at `error` in a log the caller does not read,
    /// so three different conditions reached every host as one sentence about a digest. The cause is
    /// now a value, and the log keeps the same line for an operator watching it.
    ///
    /// What is observed here is what this engine has: the execution's own per-node results. The
    /// receipt's step ids are matched to node names, so a receipt whose ids do not match its steps'
    /// names produces observations that say so (`expectation_met: false`, detail naming the missing
    /// result) instead of silently reporting success.
    ///
    /// The four inputs are the four things a seal is *about* rather than the door it came through:
    /// the tree the run named, the identity, the declaration it answers, and what each step did. The
    /// fresh path reads them from a `RunFromTemplateInput` and a record; the resume path (#1691) reads
    /// them from the paused state, the receipt store and the resumed node states. Both must produce
    /// the same record or the reader is told two things about one run.
    #[allow(clippy::too_many_arguments)]
    fn seal_attestation(
        &self,
        repo_root: &str,
        identity: Option<&str>,
        verified: Option<&crate::receipt::VerifiedReceipt>,
        outcomes: &[effects::StepOutcome<'_>],
        observed_tokens: u64,
        observation: effects::EffectObservation<'_>,
    ) -> crate::receipt::SealOutcome {
        let Some(verified) = verified else {
            // The run declared no receipt: there is nothing to answer, and nothing to explain.
            return crate::receipt::SealOutcome::NotDeclared;
        };
        // The record's own execution: the declaration's, which is what every downstream artifact pins
        // (`refuse_foreign_execution` refuses a receipt for another run before this point).
        let execution_id = verified.receipt().execution_id;

        // ── The cause is decided before the store exists (#1675) ──
        // Both of these are knowable here, and deciding them here means a switched-off seal cannot
        // leave a directory behind and an absent key cannot reach `put` to be refused as unsigned.
        if self.seal_mode == SealMode::Disabled {
            let cause = crate::receipt::SealFailure::sealing_not_wired();
            tracing::error!(
                execution_id = %execution_id,
                cause = cause.code(),
                "attestation not sealed: {cause}"
            );
            return crate::receipt::SealOutcome::never_sealed(cause);
        }
        if self.attestation_key.is_none() {
            let cause = crate::receipt::SealFailure::signing_key_absent();
            tracing::error!(
                execution_id = %execution_id,
                cause = cause.code(),
                "attestation not sealed: {cause}"
            );
            return crate::receipt::SealOutcome::never_sealed(cause);
        }
        let receipt = verified.receipt();

        // The run-level set is what settles a dispute, so it is passed whatever else is available;
        // the per-step sets are used only where the recorder found the step's window disjoint.
        let run_set = observation.run_set();
        let digests: std::collections::BTreeMap<&str, &str> = run_set
            .iter()
            .map(|e| (e.path.as_str(), e.content_digest.as_str()))
            .collect();
        let observed_for = |step_id: &str| -> Vec<crate::receipt::ObservedEffect> {
            observation
                .per_step(step_id)
                .iter()
                .map(|path| crate::receipt::ObservedEffect {
                    path: path.clone(),
                    content_digest: digests
                        .get(path.as_str())
                        .copied()
                        .unwrap_or_default()
                        .to_string(),
                })
                .collect()
        };

        let mut builder = crate::receipt::AttestationBuilder::from_verified(verified);
        for step in &receipt.steps {
            let observed = outcomes.iter().find(|o| o.name == step.id);
            let (met, detail) = match observed {
                None => (false, Some(format!("no result for step '{}'", step.id))),
                Some(o) => match o.status {
                    TaskStatus::Success => (true, None),
                    TaskStatus::Failure => (false, o.error.map(str::to_string)),
                    // A step that did not run met nothing. The three remaining outcomes are named
                    // rather than caught by a wildcard, so a new one is a compile error here instead
                    // of silently reading as "expectation met".
                    TaskStatus::Skipped => (false, Some("the step was skipped".to_string())),
                    TaskStatus::Cancelled => (false, Some("the step was cancelled".to_string())),
                    TaskStatus::Pending => (false, Some("the step never ran".to_string())),
                },
            };
            let observed_effects = observed_for(&step.id);
            let shared = observation.concurrent_with(&step.id);

            // Three things can make a step's expectation "not met", and the detail says which: the
            // step did not run, its window was shared with another step (so the set is a union and a
            // per-step comparison would blame it for another's writes), or it wrote a path it did not
            // declare.
            let (met, detail) = if shared.is_empty() {
                let refusals = crate::receipt::compare_declared_observed(
                    &step.id,
                    &step.declared_effects,
                    &observed_effects,
                );
                if refusals.is_empty() {
                    (met, detail)
                } else {
                    (
                        false,
                        Some(
                            refusals
                                .iter()
                                .map(std::string::ToString::to_string)
                                .collect::<Vec<_>>()
                                .join("; "),
                        ),
                    )
                }
            } else {
                let note = format!(
                    "concurrent with {}: attribution is the union",
                    shared.join(", ")
                );
                (
                    met,
                    Some(match detail {
                        Some(reason) => format!("{reason}; {note}"),
                        None => note,
                    }),
                )
            };

            // ── The claim is about the tree the receipt named (#1687) ──
            // The delta above answers "what changed"; this answers "what the declaration promised",
            // and they are different facts in both directions: a step that writes a file back to the
            // content it already had changes nothing and still met its declaration, and a step that
            // reports success while the declared path is absent from the named tree met nothing —
            // #1676's sentence, where a met expectation stood beside an empty observed set and the
            // file was in the process's own directory.
            let gaps = effects::declared_gaps(
                std::path::Path::new(repo_root),
                &step.declared_effects,
            );
            let (met, detail) = if gaps.is_empty() {
                (met, detail)
            } else {
                let sentence = gaps
                    .iter()
                    .map(|gap| gap.sentence(std::path::Path::new(repo_root)))
                    .collect::<Vec<_>>()
                    .join("; ");
                (
                    false,
                    Some(match detail {
                        Some(reason) => format!("{reason}; {sentence}"),
                        None => sentence,
                    }),
                )
            };

            // ── A set nobody observed says so (#1691, ADR-029 D2) ──
            // A met claim beside an empty effect set is #1676's shape, and it has two honest forms:
            // the recorder saw nothing, or there was no recorder. The second is the resume path's,
            // and a reader that compared this record with a fresh run's would otherwise be told the
            // run wrote nothing. The sentence names which of the two it is.
            let detail = match observation.reason() {
                None => detail,
                Some(reason) => Some(match detail {
                    Some(reason_already_there) => format!("{reason_already_there}; {reason}"),
                    None => reason.to_string(),
                }),
            };

            builder.observe_step(crate::receipt::ObservedStep {
                step_id: step.id.clone(),
                observed_effects,
                expectation_met: met,
                expectation_detail: detail,
            });
        }
        builder.identity(identity.map(str::to_string));

        // The run-level finding: paths this run changed that no step of the declaration named. Named
        // here rather than per step because on a frontier the engine can say *that* a path was
        // undeclared without being able to say which step wrote it.
        let declared: std::collections::BTreeSet<&str> = receipt
            .steps
            .iter()
            .flat_map(|s| s.declared_effects.paths.iter().map(String::as_str))
            .collect();
        let undeclared: Vec<String> = run_set
            .iter()
            .map(|e| e.path.clone())
            .filter(|path| !declared.contains(path.as_str()))
            .collect();
        builder.observe_run(run_set, undeclared);
        let attestation = builder.build(
            u32::try_from(outcomes.len()).unwrap_or(u32::MAX),
            observed_tokens,
        );

        let mut attestation = attestation;
        let state_dir = self.sealed_state_dir(repo_root);
        let store = crate::receipt::infrastructure::FileAttestationStore::new(
            state_dir,
            repo_root,
            self.attestation_key.clone(),
        );
        match store.put(&mut attestation) {
            Ok(stored) => {
                // `already_sealed` is the idempotent case: the same observation for the same
                // execution produced the same record, and writing it again would be a copy.
                tracing::info!(
                    execution_id = %execution_id,
                    %stored.digest,
                    path = %stored.path.display(),
                    receipt_digest = %verified.digest(),
                    already_sealed = stored.already_sealed,
                    "attestation sealed"
                );
                crate::receipt::SealOutcome::sealed(stored.digest)
            }
            Err(error) => {
                // `error`, not `warn`: for a receipt-driven run the missing record is the finding.
                // The same sentence now travels with the run as well as into the log, so a caller
                // that never reads a log still learns which of the three conditions it is.
                let cause = Self::seal_failure(&error);
                tracing::error!(
                    execution_id = %execution_id,
                    cause = cause.code(),
                    %error,
                    "attestation not sealed: {cause}"
                );
                crate::receipt::SealOutcome::never_sealed(cause)
            }
        }
    }

    /// Which of the three causes a store refusal is (#1675).
    ///
    /// The `match` over the store's error lives here, not in `receipt::domain::seal`: a domain type
    /// that names an infrastructure type is a layering violation, and the conformance check said so
    /// before a reader had to. `Unsigned` folds back into "no key" because that is the remedy.
    fn seal_failure(
        error: &crate::receipt::infrastructure::AttestationStoreError,
    ) -> crate::receipt::SealFailure {
        use crate::receipt::SealFailure;
        use crate::receipt::infrastructure::AttestationStoreError as Store;
        match error {
            Store::Unsigned { .. } => SealFailure::signing_key_absent(),
            Store::WriteFailed { stage, detail, .. } => SealFailure::seal_failed(*stage, detail),
            Store::Refused(refusal) => SealFailure::seal_failed("refused", refusal.to_string()),
            Store::UnknownExecution { execution_id } => {
                SealFailure::seal_failed("read", format!("no record for execution {execution_id}"))
            }
            Store::InvalidExecutionId { execution_id } => {
                SealFailure::seal_failed("read", format!("{execution_id:?} cannot name a record"))
            }
        }
    }

    /// The error a refused receipt store becomes, keeping the refusal's own kind and sentence.
    fn receipt_store_refused(
        error: crate::receipt::infrastructure::ReceiptStoreError,
    ) -> OrchestratorError {
        match error {
            crate::receipt::infrastructure::ReceiptStoreError::Refused(refusal) => {
                Self::receipt_refused(vec![refusal])
            }
            // A store failure is not a refusal of the receipt: the declaration may be perfectly good
            // and the disk full. Reporting it as `ReceiptRefused` would tell an author to fix their
            // document.
            other => OrchestratorError::Internal {
                detail: other.to_string(),
                source_module: "receipt-store".into(),
            },
        }
    }

    /// Build an orchestrator that has **not** been through the governed assembly.
    ///
    /// The name is the documentation (#1626, ADR-025 D2). It exists for the callers that legitimately
    /// need an ungated engine — unit tests, the portable slice, a deliberately ungoverned probe — and
    /// `engine/tests/one_assembly.rs` counts its call sites so the list cannot grow quietly. A host
    /// reaches the governed path through `gate::infrastructure::assemble`, which passes the witness
    /// this constructor requires.
    #[allow(clippy::too_many_arguments)]
    pub fn ungoverned(
        config: OrchestratorConfig,
        planning_pipeline: Arc<dyn crate::planning::application::PlanningPipelineService>,
        execution_service: Arc<dyn exec_svc::ParallelExecutionService>,
        state_manager: Arc<dyn state_svc::StateManagerService>,
        cancellation_service: Arc<dyn cancel_app::CancellationService>,
        event_bus: Arc<dyn event_app::EventBusService>,
        audit_service: Option<Arc<dyn audit_app::AuditService>>,
        budget_service: Arc<dyn budget_app::LlmBudgetService>,
        code_graph_service: Option<Arc<dyn CodeGraphServiceTrait>>,
    ) -> Self {
        Self::build(
            config,
            planning_pipeline,
            execution_service,
            state_manager,
            cancellation_service,
            event_bus,
            audit_service,
            budget_service,
            code_graph_service,
        )
    }

    /// Build an orchestrator the governed assembly produced.
    ///
    /// The witness is the argument that matters: without it this constructor does not typecheck, so
    /// "this engine consults ADR-017's gate" stops being a property of a source file (#1626).
    #[allow(clippy::too_many_arguments)]
    pub fn governed(
        _governed: crate::gate::domain::Governed,
        config: OrchestratorConfig,
        planning_pipeline: Arc<dyn crate::planning::application::PlanningPipelineService>,
        execution_service: Arc<dyn exec_svc::ParallelExecutionService>,
        state_manager: Arc<dyn state_svc::StateManagerService>,
        cancellation_service: Arc<dyn cancel_app::CancellationService>,
        event_bus: Arc<dyn event_app::EventBusService>,
        audit_service: Option<Arc<dyn audit_app::AuditService>>,
        budget_service: Arc<dyn budget_app::LlmBudgetService>,
        code_graph_service: Option<Arc<dyn CodeGraphServiceTrait>>,
    ) -> Self {
        Self::build(
            config,
            planning_pipeline,
            execution_service,
            state_manager,
            cancellation_service,
            event_bus,
            audit_service,
            budget_service,
            code_graph_service,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        config: OrchestratorConfig,
        planning_pipeline: Arc<dyn crate::planning::application::PlanningPipelineService>,
        execution_service: Arc<dyn exec_svc::ParallelExecutionService>,
        state_manager: Arc<dyn state_svc::StateManagerService>,
        cancellation_service: Arc<dyn cancel_app::CancellationService>,
        event_bus: Arc<dyn event_app::EventBusService>,
        audit_service: Option<Arc<dyn audit_app::AuditService>>,
        budget_service: Arc<dyn budget_app::LlmBudgetService>,
        code_graph_service: Option<Arc<dyn CodeGraphServiceTrait>>,
    ) -> Self {
        Self {
            config,
            planning_pipeline,
            execution_service,
            state_manager,
            cancellation_service,
            event_bus,
            audit_service,
            budget_service,
            code_graph_service,
            quality_gate_service: None,
            scored_evaluation_service: None,
            policy_engine: None,
            validation_loop_service: None,
            sequence_policy_service: None,
            sandbox: None,
            // sink: orchestrator:attestation-key-env
            attestation_key: std::env::var("RIGORIX_HMAC_KEY")
                .ok()
                .filter(|k| !k.trim().is_empty()),
            seal_mode: SealMode::Default,
            current_execution: Arc::new(RwLock::new(None)),
        }
    }

    /// Set the validation loop service for self-correcting plan→execute→verify cycles.
    pub fn with_validation_loop(mut self, svc: Arc<dyn ValidationLoopService>) -> Self {
        self.validation_loop_service = Some(svc);
        self
    }

    /// Set the audit service for sending execution audit envelopes.
    pub fn with_audit_service(mut self, audit: Arc<dyn audit_app::AuditService>) -> Self {
        self.audit_service = Some(audit);
        self
    }

    /// Build, sign, persist and deliver this run's evidence, and report what
    /// happened (#1480).
    ///
    /// This is the replacement for the pattern that produced the finding:
    ///
    /// ```text
    /// // Optional audit (best-effort)          <- the shape this replaces
    /// let _ = audit.build_and_send(..).await;
    /// ```
    ///
    /// The result is the run's evidence *state*. `Complete` requires that every
    /// attempted step succeeded; `Degraded` names the step that did not and how
    /// many envelopes reached neither the backend nor a durable queue. Both the
    /// `Ok(Degraded)` and `Err` outcomes are consumed here — neither is logged
    /// and dropped, because a log line is not a state a caller can request.
    /// The isolation regime, as envelope metadata (#1487).
    ///
    /// `None` when nothing is declared, which is also when a `run_command` step
    /// is refused — so a successful step never reports an unstated regime.
    fn isolation_metadata(&self) -> Option<HashMap<String, String>> {
        self.sandbox.as_ref().map(|declaration| {
            HashMap::from([
                (
                    "isolation.regime".to_string(),
                    declaration.declared().to_string(),
                ),
                (
                    "isolation.requires".to_string(),
                    declaration.requires().to_string(),
                ),
            ])
        })
    }

    async fn record_evidence(
        &self,
        record: &ExecutionRecord,
        repository: Option<String>,
        author: Option<String>,
        identity: Option<crate::identity::domain::IdentityRef>,
        references: EnvelopeReferences,
        observed_paths: &[String],
    ) -> EvidenceStatus {
        let Some(ref audit) = self.audit_service else {
            return EvidenceStatus::NotRequested;
        };
        if !self.config.audit_enabled {
            return EvidenceStatus::NotRequested;
        }

        let aref: Vec<crate::audit::domain::ExecutionEventRef> = record
            .events
            .iter()
            .map(|e| {
                let audit_status = match e.status {
                    EventInfoStatus::Success => crate::audit::domain::EventStatus::Success,
                    EventInfoStatus::Failure => crate::audit::domain::EventStatus::Failure,
                    EventInfoStatus::Info => crate::audit::domain::EventStatus::Success,
                };
                crate::audit::domain::ExecutionEventRef {
                    event_type: e.event_type.clone(),
                    summary: e.summary.clone(),
                    occurred_at: e.occurred_at,
                    correlation_id: e.correlation_id,
                    status: audit_status,
                    payload: e.payload.clone(),
                }
            })
            .collect();

        let outcome = audit
            .build_and_send(audit_app::BuildEnvelopeInput {
                execution_id: record.execution_id,
                template_id: record.planning.template_id.clone(),
                planning_prompt: record.planning.prompt_hash.clone(),
                events: aref,
                source: Some(record.context.environment.clone()),
                total_tokens: record.planning.total_tokens,
                duration_ms: record.duration_ms,
                git_commit: record.context.git_commit.clone(),
                git_branch: record.context.git_branch.clone(),
                model_version: record.planning.model_version.clone(),
                planning_prompt_content: self.planning_prompt_content(&record.planning),
                // What the run observed it changed, never what a step said about itself (#1680,
                // #1686). This field used to be a regex over `task_results[].output`, so a `.txt`
                // write was attested as nothing and `notes.cpp` was recorded as `notes.c`; a run with
                // no observer now reports no paths, which is the fact rather than a guess.
                file_paths: observed_paths.to_vec(),
                metadata: self.isolation_metadata(),
                scoring_results: self.collect_scoring_results(record.execution_id).await,
                receipt_digest: references.receipt_digest,
                attestation_digest: references.attestation_digest,
                sign: true,
                repository,
                author,
                // L2 (F-20260907-05): stamp the ATTESTED claim on the signed
                // envelope so cross-run policy history binds by identity
                // subject (same principal across runs), not caller/git
                // display strings. Author stays as display-only.
                identity,
                effect_key: effect_key::run_effect_key(&record.planning.parameters),
                // ADR-016: chain link + history-policy opt-in are resolved
                // by `AuditServiceImpl::build_and_send` before signing.
                producer_id: None,
                sequence: None,
                prev_hash: None,
                history_policy: None,
            })
            .await;

        match outcome {
            Ok(output) => match output.degraded {
                None => EvidenceStatus::Complete,
                Some(degraded) => EvidenceStatus::Degraded {
                    reason: degraded.reason,
                    undelivered: degraded.undelivered,
                },
            },
            Err(error) => EvidenceStatus::Degraded {
                reason: format!("the audit service could not build the envelope: {error}"),
                undelivered: 1,
            },
        }
    }

    /// Set the quality gate service for post-execution quality evaluation.
    pub fn with_quality_gate_service(mut self, svc: Arc<dyn QualityGateService>) -> Self {
        self.quality_gate_service = Some(svc);
        self
    }

    /// Set the scored evaluation service for artifact quality scoring.
    pub fn with_scored_evaluation_service(mut self, svc: Arc<dyn ScoredEvaluationService>) -> Self {
        self.scored_evaluation_service = Some(svc);
        self
    }

    /// Set the policy engine for post-execution policy evaluation.
    pub fn with_policy_engine(mut self, engine: Arc<dyn PolicyEngineService>) -> Self {
        self.policy_engine = Some(engine);
        self
    }

    /// Set the sequence-policy service for R2 plan-time evaluation of ordered
    /// runbooks (`run_from_template` / `plan_from_template`).
    ///
    /// Evaluation runs **before** the DAG graph is sealed: a `promote` match
    /// flags the later matched step `requires_approval = true` (the existing
    /// approval pause/resume chain decides); a `deny` match refuses the plan.
    /// When unset (default) the runbook executes unchanged — no gating.
    pub fn with_sequence_policy(mut self, svc: Arc<dyn SequencePolicyService>) -> Self {
        self.sequence_policy_service = Some(svc);
        self
    }

    /// Declare the isolation the run's spawned steps execute under (#1487).
    ///
    /// ADR-016: the envelope records what produced a decision, including its
    /// regime. Without this, two runs whose `run_command` steps ran under
    /// different boundaries produce indistinguishable evidence.
    /// Override the key an attestation is signed with (#1527 P3).
    ///
    /// `None` is a fact the run reports: no key means no attestation is sealed, and the envelope
    /// carries no `attestation_digest` rather than a digest of an unverifiable record.
    pub fn with_attestation_key(mut self, key: Option<String>) -> Self {
        self.attestation_key = key.filter(|k| !k.trim().is_empty());
        self
    }

    /// Seal nothing, and say so in the run's answer (#1675).
    ///
    /// The governed assembly calls this when its configuration says `seal: false`. Before it existed
    /// that configuration sealed into the default directory anyway — a record the caller had no store
    /// to read, written on a path the operator had switched off — and the run reported the same
    /// `None` a run without a key reported.
    pub fn with_sealing_disabled(mut self) -> Self {
        self.seal_mode = SealMode::Disabled;
        self
    }

    /// Override where the sealed records are written (#1527 P3, #1570).
    ///
    /// Both stores answer to one directory: `receipts/` and `attestations/` are siblings under it.
    /// The default is `default_state_dir(repo_root)`; a directory inside the workspace is refused by
    /// each store, so this setter cannot be used to defeat ADR-024 §6.
    pub fn with_sealed_state_dir(mut self, state_dir: impl Into<std::path::PathBuf>) -> Self {
        self.seal_mode = SealMode::At(state_dir.into());
        self
    }

    /// The directory the sealed records live under, for a repository.
    fn sealed_state_dir(&self, repo_root: &str) -> std::path::PathBuf {
        match &self.seal_mode {
            SealMode::At(path) => path.clone(),
            SealMode::Default | SealMode::Disabled => crate::receipt::default_state_dir(repo_root),
        }
    }

    pub fn with_sandbox_declaration(
        mut self,
        declaration: Arc<crate::tools::application::shell_policy::SandboxDeclaration>,
    ) -> Self {
        self.sandbox = Some(declaration);
        self
    }

    #[cfg(test)]
    pub fn default_test() -> Self {
        Self::ungoverned(
            OrchestratorConfig::default(),
            Arc::new(super::super::orchestrator_mocks::MockPlanningService::new()),
            Arc::new(super::super::orchestrator_mocks::MockExecutionService),
            Arc::new(super::super::orchestrator_mocks::MockStateService::new()),
            Arc::new(super::super::orchestrator_mocks::MockCancellationService),
            Arc::new(super::super::orchestrator_mocks::MockEventBusService::new()),
            None,
            Arc::new(super::super::orchestrator_mocks::MockBudgetService),
            None,
        )
    }
}

#[async_trait]
impl OrchestratorService for OrchestratorServiceImpl {
    #[tracing::instrument(skip_all)]
    async fn run(&self, input: RunInput) -> Result<RunOutput, OrchestratorError> {
        let execution_id = self.gen_id();
        let started_at = chrono::Utc::now();
        tracing::info!(%execution_id, "Starting orchestrator run");

        // Init current execution state
        *self.current_execution.write().await = Some(CurrentExecutionState {
            execution_id,
            status: ExecutionStatus::Failed,
            nodes: vec![],
            started_at,
        });

        // ── Validation loop (if enabled, wraps plan→execute→verify) ──
        if let Some(ref validation_svc) = self.validation_loop_service {
            let config = ValidationLoopConfig {
                max_iterations: 3,
                max_cumulative_tokens: 50000,
                ..ValidationLoopConfig::default()
            };
            let validate_input = ValidateInput {
                intent: crate::planning::domain::intent::UserIntent::new(
                    input.intent.clone(),
                    Some(execution_id),
                ),
                execution_id: Some(execution_id),
                config,
                existing_template: None,
            };
            let outcome = validation_svc.validate(validate_input).await.map_err(|e| {
                OrchestratorError::ExecutionFailed {
                    detail: format!("Validation loop error: {e}"),
                    nodes_completed: 0,
                    nodes_remaining: 0,
                }
            })?;

            let record = ExecutionRecord::new(execution_id, started_at);

            tracing::info!(%execution_id, iterations = outcome.iterations, "Validation loop completed");
            return Ok(RunOutput {
                execution_id,
                record,
                // A validation-loop run takes the legacy paths out of scope; no
                // audit service is consulted here, and saying so is the point.
                evidence: EvidenceStatus::NotRequested,
                receipt_digest: None,
                // A validation-loop run declares no receipt either, so there is nothing to seal.
                seal: crate::receipt::SealOutcome::NotDeclared,
                // A validation-loop run executes no plan step, so it has no observed quality: the
                // honest value is absent, not a level.
                quality: None,
            });
        }

        // ── Legacy path (no validation loop) ──

        // 1. Publish PlanningStarted
        // #1481 rule 2: the publish is best-effort, so a failure is consumed and
        // reported — a subscriber that never saw PlanningStarted is a fact about
        // this run, not a silent no-op.
        if let Err(error) = self
            .event_bus
            .publish(Self::planning_started_event(
                execution_id,
                input.intent.clone(),
            ))
            .await
        {
            tracing::warn!(%execution_id, "event bus rejected PlanningStarted ({error})");
        }

        // 2. Build module dependency graph if CodeGraphService is available
        let module_deps = self.build_module_deps(&input.repo_root).await;

        // 3. Check budget before planning (LLM calls are expensive)
        if !self.budget_service.has_capacity() {
            return Err(OrchestratorError::ExecutionFailed {
                detail: "Budget exhausted before planning phase".to_string(),
                nodes_completed: 0,
                nodes_remaining: 0,
            });
        }

        // 4. Run planning pipeline
        let plan_out = self
            .planning_pipeline
            .plan_with_graph(planning_dto::PlanWithGraphInput {
                intent: crate::planning::domain::intent::UserIntent::new(
                    input.intent.clone(),
                    Some(execution_id),
                ),
                execution_id: Some(execution_id),
                enable_generator_fallback: true,
                skip_validation: false,
                repo_root: input.repo_root.clone(),
                module_deps,
            })
            .await
            .map_err(|e| OrchestratorError::PlanningFailed {
                detail: e.to_string(),
                intent: input.intent.clone(),
            })?;

        // 3. Publish PlanningCompleted
        if let Err(error) = self
            .event_bus
            .publish(Self::planning_completed_event(
                execution_id,
                &plan_out.planning_result,
            ))
            .await
        {
            tracing::warn!(%execution_id, "event bus rejected PlanningCompleted ({error})");
        }

        let pmeta = Self::planning_meta(
            &plan_out.planning_result,
            Some(&plan_out.graph),
            &self.config.model_version,
        );

        // GAP-A-11: enforce the action-level LLM budget (--max-llm-calls /
        // --max-llm-tokens) against the planning metadata.
        if let Some(limit) = self.config.max_llm_calls
            && pmeta.llm_calls > limit
        {
            return Err(OrchestratorError::PlanningFailed {
                detail: format!(
                    "LLM call budget exceeded: {} calls > limit {}",
                    pmeta.llm_calls, limit
                ),
                intent: input.intent.clone(),
            });
        }
        if let Some(limit) = self.config.max_llm_tokens
            && pmeta.total_tokens as u64 > limit
        {
            return Err(OrchestratorError::PlanningFailed {
                detail: format!(
                    "LLM token budget exceeded: {} tokens > limit {}",
                    pmeta.total_tokens, limit
                ),
                intent: input.intent.clone(),
            });
        }

        // 4. Save initial state
        self.state_manager
            .save_state(Self::make_pending_state(execution_id))
            .await
            .map_err(|e| OrchestratorError::StatePersistenceFailed {
                detail: e.to_string(),
                state: "Pending".into(),
            })?;

        // 5. Execute DAG — pass the graph from planning
        let graph_for_quality = plan_out.graph.clone();
        let task_results = self
            .execution_service
            .execute_graph(exec_dto::ExecuteGraphInput {
                dag_id: execution_id,
                graph: Some(plan_out.graph),
                config_override: None,
            })
            .await
            .map_err(|e| OrchestratorError::ExecutionFailed {
                detail: e.to_string(),
                nodes_completed: 0,
                nodes_remaining: 0,
            })
            .map(|o| {
                o.result
                    .node_results
                    .into_values()
                    .map(|nr| TaskResult {
                        node_id: nr.node_id.to_string(),
                        node_name: nr.node_name,
                        status: if nr.success {
                            TaskStatus::Success
                        } else {
                            TaskStatus::Failure
                        },
                        duration_ms: nr.duration_ms,
                        output: nr.output,
                        error: nr.error,
                        failure_type: nr.failure_type,
                        retry_attempts: nr.retry_attempts as u32,
                        tool_used: None,
                    })
                    .collect::<Vec<_>>()
            })?;

        // 5a. Post-execution scored evaluation — only nodes with ScoredEvaluation validation
        if let Some(ref se_svc) = self.scored_evaluation_service {
            for tr in &task_results {
                if tr.status != TaskStatus::Success {
                    continue;
                }
                if !plan_out.scored_node_ids.contains(&tr.node_id) {
                    continue;
                }
                let node_id = match uuid::Uuid::parse_str(&tr.node_id) {
                    Ok(id) => id,
                    Err(_) => continue,
                };
                let artifact = tr.output.clone().unwrap_or_default();
                let rubric = Rubric::inline(serde_json::json!({
                    "scoring_key": "default"
                }));
                let input = ScoredEvalInput::new(
                    serde_json::Value::String(artifact),
                    rubric,
                    execution_id,
                    node_id,
                    &tr.node_name,
                );
                match se_svc.evaluate(input).await {
                    Ok(output) => {
                        tracing::debug!(
                            node = %tr.node_name,
                            passed = output.result.passed,
                            "Scored evaluation completed"
                        );
                    }
                    Err(e) => {
                        tracing::warn!(
                            node = %tr.node_name,
                            error = %e,
                            "Scored evaluation skipped"
                        );
                    }
                }
            }
        }

        // 6. Determine final status
        // #1688: the same rule as the receipt path. A plan that produced nodes and no result is not a
        // completed run.
        let final_status =
            Self::terminal_status(graph_for_quality.nodes().count(), &task_results, false);

        // 7. Save final state (legacy single-flow path — no parallel
        // execution-state map in scope, so None for exec_node_states)
        self.state_manager
            .save_state(Self::make_final_state(execution_id, final_status, None))
            .await
            .map_err(|e| OrchestratorError::StatePersistenceFailed {
                detail: e.to_string(),
                state: format!("{final_status:?}"),
            })?;

        // 7a. Quality Gate evaluation
        let mut quality: Option<crate::quality_gates::application::dto::ClassifyTestScopeOutput> =
            None;
        if let Some(ref quality_svc) = self.quality_gate_service {
            // The level's subject is what the steps recorded — the tool each node ran and whether it
            // reported success — never the loop's own bookkeeping (#1585). This path keeps a clone of
            // the graph for exactly that join.
            let classify_input = ClassifyTestScopeInput {
                outcomes: Self::recorded_outcomes(&graph_for_quality, &task_results),
            };
            if let Ok(classify_out) = quality_svc.classify_test_scope(classify_input).await {
                use crate::quality_gates::domain::GreenContract;
                let eval_input = EvaluateGateInput {
                    contract: GreenContract::default(),
                    observed_level: Some(classify_out.level),
                    task_id: Some(execution_id.to_string()),
                };
                if let Ok(eval_out) = quality_svc.evaluate_gate(eval_input).await {
                    tracing::info!(
                        execution_id = %execution_id,
                        quality = %eval_out.summary,
                        source = classify_out.source.as_str(),
                        evidence = ?classify_out.evidence,
                        "Quality gate evaluated"
                    );
                }
                // Carried out of the log and into the run's own output (#1585): a number that only
                // exists in a tracing line is a number no artifact can be gated on.
                quality = Some(classify_out);
            }
        }

        // 7b. Policy Engine evaluation
        if let Some(ref policy_svc) = self.policy_engine {
            let green_level = if final_status == ExecutionStatus::Completed {
                3u8
            } else if final_status == ExecutionStatus::PartialFailure {
                1u8
            } else {
                0u8
            };

            let context = LaneContext {
                lane_id: execution_id.to_string(),
                green_level,
                branch_freshness_secs: 0,
                blocker: LaneBlocker::None,
                review_status: ReviewStatus::Pending,
                diff_scope: DiffScope::Scoped,
                completed: final_status == ExecutionStatus::Completed,
                reconciled: false,
                scoring_scores: std::collections::HashMap::new(),
            };

            let eval_policy_input = EvaluatePolicyInput {
                context,
                rule_filter: None,
            };
            if let Ok(eval_policy_out) = policy_svc.evaluate(eval_policy_input).await {
                for action in eval_policy_out.actions {
                    tracing::info!(
                        execution_id = %execution_id,
                        action = ?action,
                        "Policy action dispatched"
                    );
                }
            }
        }

        // 8. Drain events
        let events = self
            .event_bus
            .drain_persisted(event_app::DrainPersistedInput { clear: true })
            .await
            .map(|o| {
                o.events
                    .into_iter()
                    // The bus is shared with earlier runs in the same process;
                    // an approval leaves its events undrained. A run's record
                    // must carry only its own events (#1223).
                    .filter(|pe| pe.event.execution_id() == &execution_id)
                    .map(|pe| {
                        let ts = *pe.event.timestamp();
                        ExecutionEventInfo {
                            event_type: pe.event.event_type_name().to_string(),
                            summary: pe.event.event_type_name().to_string(),
                            occurred_at: ts,
                            correlation_id: Some(*pe.event.execution_id()),
                            payload: pe.event.payload_json(),
                            status: pe.event.event_info_status(),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        // 9. Build record
        let (git_commit, git_branch) = Self::detect_git_info(&input.repo_root);
        let record = self.build_record(
            execution_id,
            started_at,
            final_status,
            Some(pmeta),
            task_results,
            ExecutionContext {
                // Cloned so the receipt path below can still name the workspace it sealed into; one
                // `String` is cheaper than threading the path through four signatures.
                repo_root: input.repo_root.clone(),
                symbol_graph_hash: None,
                git_commit,
                git_branch,
                environment: if std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true") {
                    "rigorix_action".into()
                } else {
                    "rigorix_cli".into()
                },
                metadata: HashMap::new(),
            },
            events,
        );

        // 10. Evidence: built, signed, persisted and delivered — and the run says
        // which of those happened (#1480). The result is consumed, never dropped.
        let evidence = self
            .record_evidence(
                &record,
                input.repository.clone(),
                input.author.clone(),
                input.identity.as_ref().map(IdentityRef::from_claim),
                EnvelopeReferences::none(),
                // No effect recorder on this path: the envelope carries no file list rather than a
                // list inferred from prose. Giving this route an observer is a separate change, and
                // until it has one, "nothing was observed" is the only true sentence available.
                &[],
            )
            .await;

        // Update state
        if let Some(ref mut s) = *self.current_execution.write().await {
            s.status = final_status;
        }

        tracing::info!(%execution_id, status = ?final_status, "Orchestrator run completed");
        Ok(RunOutput {
            execution_id,
            record,
            evidence,
            // `run()` plans from an intent and declares no receipt: the caller's declaration
            // belongs to the from-template path, where the steps are already concrete.
            receipt_digest: None,
            // Neither path declares a receipt, so neither has a seal to report.
            seal: crate::receipt::SealOutcome::NotDeclared,
            quality,
        })
    }

    async fn plan_only(&self, input: PlanOnlyInput) -> Result<PlanOnlyOutput, OrchestratorError> {
        let result = self
            .planning_pipeline
            .plan_with_graph(planning_dto::PlanWithGraphInput {
                intent: crate::planning::domain::intent::UserIntent::new(input.intent, None),
                execution_id: None,
                enable_generator_fallback: true,
                skip_validation: false,
                repo_root: input.repo_root.clone(),
                module_deps: None,
            })
            .await
            .map_err(|e| OrchestratorError::PlanningFailed {
                detail: e.to_string(),
                intent: String::new(),
            })?;
        Ok(PlanOnlyOutput {
            plan: serde_json::to_value(&result.planning_result).unwrap_or_default(),
            graph: serde_json::to_value(&result.graph).unwrap_or_default(),
            sequence_findings: Vec::new(),
            requirement_findings: Vec::new(),
        })
    }

    async fn cancel(&self, input: CancelInput) -> Result<CancelOutput, OrchestratorError> {
        let cancel_result = self
            .cancellation_service
            .request_graceful_shutdown(cancel_app::CancelExecutionInput {
                execution_id: input.execution_id.to_string(),
                reason: input.reason.clone(),
                source: "user".into(),
            })
            .await
            .map_err(|e| OrchestratorError::CancellationFailed {
                detail: e.to_string(),
            })?;

        let nodes_cancelled = self
            .execution_service
            .abort_execution(exec_dto::AbortExecutionInput {
                dag_id: input.execution_id,
                reason: input.reason.clone().unwrap_or_default(),
            })
            .await
            .map(|o| o.skipped_count)
            .unwrap_or(0);

        if let Some(ref mut s) = *self.current_execution.write().await {
            s.status = ExecutionStatus::Cancelled;
        }

        self.state_manager
            .save_state(Self::make_final_state(
                input.execution_id,
                ExecutionStatus::Cancelled,
                None,
            ))
            .await
            .map_err(|e| OrchestratorError::StatePersistenceFailed {
                detail: e.to_string(),
                state: "Cancelled".into(),
            })?;

        Ok(CancelOutput {
            execution_id: input.execution_id,
            aborted: cancel_result.accepted,
            nodes_cancelled,
        })
    }

    async fn status(&self) -> Result<StatusOutput, OrchestratorError> {
        match &*self.current_execution.read().await {
            Some(s) => Ok(StatusOutput {
                execution_id: s.execution_id,
                status: s.status,
                nodes: s.nodes.clone(),
            }),
            None => Ok(StatusOutput {
                execution_id: Uuid::new_v4(),
                status: ExecutionStatus::Completed,
                nodes: vec![],
            }),
        }
    }

    // ── From-template methods (skip intent→plan pipeline) ────────────

    async fn run_from_template(
        &self,
        input: RunFromTemplateInput,
    ) -> Result<RunOutput, OrchestratorError> {
        let execution_id = input.execution_id.unwrap_or_else(|| self.gen_id());
        let started_at = chrono::Utc::now();
        tracing::info!(%execution_id, template=%input.template_name, "run_from_template");

        // R0 (ADR-024 §4) — the receipt is verified BEFORE anything else: before the identity gate,
        // before the sequence-policy pipeline, before any state is written, and in particular before
        // `build_graph`. The order is the claim. A refused receipt dispatches nothing, and that is
        // asserted as an absence — no graph, no `NodeStarted` — rather than read off the error
        // message, because an assertion on the message would pass with the verification moved after
        // the graph was already built.
        //
        // The identity is the engine's own (`git rev-parse HEAD^{tree}`), never a string the receipt
        // carries: `receipt::verify` compares the two, and a receipt compared against its own claim
        // proves nothing.
        let verified_receipt: Option<crate::receipt::VerifiedReceipt> = match input.receipt.as_ref()
        {
            None => None,
            Some(receipt) => {
                // The execution binding first: a receipt for another run is refused before its own
                // workspace is even resolved, because the answer would be about a different run.
                crate::receipt::refuse_foreign_execution(receipt, execution_id)
                    .map_err(|refusal| Self::receipt_refused(vec![refusal]))?;
                let workspace = crate::receipt::workspace_identity(&input.repo_root)
                    .map_err(|refusal| Self::receipt_refused(vec![refusal]))?;
                let verified =
                    crate::receipt::verify(receipt, &workspace).map_err(Self::receipt_refused)?;

                // ADR-024 §5 (#1588) — the receipt is compared with the plan it claims to describe,
                // **before** the graph is built and before any state is written. The steps that run
                // come from the plan; the declared effects an attestation measures `undeclared_writes`
                // against come from the receipt. Without this, a receipt naming a different set gives
                // the auditor a declaration about a run that did not happen.
                let plan_steps: Vec<crate::receipt::PlanStep> = input
                    .steps
                    .iter()
                    .map(|step| {
                        crate::receipt::PlanStep::new(step.name.clone(), step.requires_approval)
                    })
                    .collect();
                crate::receipt::verify_against_plan(receipt, &plan_steps)
                    .map_err(Self::receipt_refused)?;

                // ADR-024 §6 rule 2 — the declaration is kept, not just its digest, and it is kept
                // **now**: before a gate, before any state write, before the graph. A run that
                // crashes on the next line has still left the document it was admitted under, and a
                // second presentation of different bytes for this execution is refused by the store
                // rather than believed.
                let store = crate::receipt::infrastructure::FileReceiptStore::new(
                    self.sealed_state_dir(&input.repo_root),
                    &input.repo_root,
                );
                let sealed = store
                    .put(receipt, verified.digest())
                    .map_err(Self::receipt_store_refused)?;
                // Read it back: the digest the envelope carries names bytes that must exist and must
                // be the ones verified here. A store that cannot round-trip its own seal is a defect
                // to fail on, not one to report afterwards as a missing reference.
                let (resealed, resealed_digest) = store
                    .get(receipt.execution_id)
                    .map_err(Self::receipt_store_refused)?;
                if resealed_digest != verified.digest() || &resealed != receipt {
                    return Err(OrchestratorError::Internal {
                        detail: format!(
                            "the sealed receipt at {} does not read back as the one verified \
                             (sealed {resealed_digest}, verified {})",
                            sealed.path.display(),
                            verified.digest()
                        ),
                        source_module: "orchestrator".into(),
                    });
                }
                Some(verified)
            }
        };
        let receipt_digest: Option<String> =
            verified_receipt.as_ref().map(|v| v.digest().to_string());

        // L1 identity gate (F-20260907-05) — run BEFORE the sequence-policy
        // gate so the error names the missing identity rather than a
        // possibly-confusing sequence denial. Steps declaring
        // `require_identity = true` refuse an unauthenticated / unverified
        // caller at plan time; the step's tool is never called.
        self.enforce_identity_requirement(
            &input.steps,
            input.identity.as_ref(),
            input.identity_verification_failure.as_deref(),
        )?;

        // Sequence-policy (R2) plan-time gate — evaluate the ordered runbook
        // BEFORE any state is written or step executes. Promote matches flip
        // the later step to `requires_approval = true` (reusing the approval
        // pause/resume chain below); deny matches refuse the whole runbook
        // fail-closed — the forbidden sequence never executes and the denied
        // step's tool is never called. An evaluation error refuses the plan
        // too (fail closed on corrupt/over-cap rule config).
        // L2 (F-20260907-05): the policy principal is the ATTESTED claim's
        // subject when present (caller-supplied `author` stays display-only
        // for policy purposes).
        let principal = input
            .identity
            .as_ref()
            .map(|i| i.subject.as_str())
            .or(input.author.as_deref());
        // R2 (sequence policy) → R9 (operator requirements), composed and
        // fail-closed (see `policy_pipeline`) — replaces the inline gate
        // arms. Requirements evaluate the sequence-enforced step list.
        let (gated_steps, _findings, _requirement_findings) =
            policy_pipeline::PolicyPipeline::new(self)
                .apply(
                    &input.steps,
                    Some(execution_id),
                    principal,
                    input.identity.as_ref(),
                    input.identity_verification_failure.as_deref(),
                )
                .await?;

        // Init current execution state
        *self.current_execution.write().await = Some(CurrentExecutionState {
            execution_id,
            status: ExecutionStatus::Failed,
            nodes: vec![],
            started_at,
        });

        // 1. Build DAG directly from pre-resolved steps (enforced steps when
        // a promote rule/requirement matched — the later step is built
        // approval-gated).
        let steps: &[super::dto::TemplateStepDef] = &gated_steps;
        let graph = self.build_graph_from_steps(steps)?;

        let node_order: Vec<String> = graph.nodes().map(|n| n.name.clone()).collect();

        let pmeta = PlanningMetadata {
            template_id: input.template_name.clone(),
            confidence: 1.0,
            llm_calls: 0,
            total_tokens: 0,
            prompt_hash: String::new(),
            parameters: input
                .steps
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    (
                        format!("step_{}", i),
                        serde_json::to_string(&s.parameters).unwrap_or_default(),
                    )
                })
                .collect(),
            generated_toml: None,
            node_order,
            model_version: self.config.model_version.clone(),
        };

        // 2. Save initial state
        self.state_manager
            .save_state(Self::make_pending_state(execution_id))
            .await
            .map_err(|e| OrchestratorError::StatePersistenceFailed {
                detail: e.to_string(),
                state: "Pending".into(),
            })?;

        // 2a. Budget gate — template runs consume one budget call per step.
        // Reserve the full runbook up front so an exhausted budget refuses
        // the run deterministically (pre-execution) instead of failing
        // halfway through a consequential operation. Reservations are
        // committed after execution (actual = 1 call per step); if the run
        // errors before that, the Drop guard rolls them back.
        let mut reservations: Vec<budget_app::ReserveBudgetOutput> = Vec::new();
        for step in &input.steps {
            match self
                .budget_service
                .reserve(budget_app::ReserveBudgetInput {
                    execution_id,
                    estimated_tokens: 1,
                    call_label: Some(step.name.clone()),
                })
                .await
            {
                Ok(out) => reservations.push(out),
                Err(crate::budget_tracking::domain::LlmBudgetError::MaxCallsExceeded {
                    used,
                    max,
                }) => {
                    return Err(OrchestratorError::Internal {
                        detail: format!(
                            "Budget exhausted: runbook needs {} steps but budget has {} of {} calls used — top up the budget or shrink the runbook",
                            input.steps.len(),
                            used,
                            max
                        ),
                        source_module: "orchestrator".into(),
                    });
                }
                Err(e) => {
                    return Err(OrchestratorError::Internal {
                        detail: format!("Budget reservation failed: {e}"),
                        source_module: "orchestrator".into(),
                    });
                }
            }
        }

        // 2b. Start observing effects (#1570). The recorder snapshots the run's changed paths before
        // the graph and again after it, and each node's window from the executor's own progress
        // transitions, so the attestation can say what changed — per step where attribution is sound
        // and as a run-level set always.
        let recorder = verified_receipt.as_ref().map(|_| {
            std::sync::Arc::new(effects::EffectRecorder::new(&input.repo_root, execution_id))
        });
        // Held for the rest of the run and dropped on every exit path, including the early returns
        // below (#1573): a registration nobody removes is one per run, forever, and dropping the
        // handle is the only removal that survives a path its author did not enumerate.
        let _progress_subscription = recorder
            .as_ref()
            .map(|recorder| self.execution_service.on_progress(recorder.callback()));

        // 3. Execute DAG — keep a clone of the graph so an approval pause can
        // be persisted for cross-process resume (GAP-3).
        let graph_for_resume = graph.clone();
        let exec_output = self
            .execution_service
            .execute_graph(exec_dto::ExecuteGraphInput {
                dag_id: execution_id,
                graph: Some(graph),
                config_override: None,
            })
            .await
            .map_err(|e| OrchestratorError::ExecutionFailed {
                detail: e.to_string(),
                nodes_completed: 0,
                nodes_remaining: 0,
            })?;
        let task_results = exec_output
            .result
            .node_results
            .clone()
            .into_values()
            .map(|nr| TaskResult {
                node_id: nr.node_id.to_string(),
                node_name: nr.node_name,
                status: if nr.success {
                    TaskStatus::Success
                } else {
                    TaskStatus::Failure
                },
                duration_ms: nr.duration_ms,
                output: nr.output,
                error: nr.error,
                failure_type: nr.failure_type,
                retry_attempts: nr.retry_attempts as u32,
                tool_used: None,
            })
            .collect::<Vec<_>>();
        let approval_pending = exec_output.approval_pending;
        let pending_approval_steps = exec_output.pending_approval_steps.clone();

        if approval_pending {
            tracing::info!(
                %execution_id,
                pending_steps = ?pending_approval_steps,
                "Execution paused for human approval"
            );
        }

        // 3a. Post-execution scored evaluation — only nodes where step has evaluate_score: true
        let scored_step_names: std::collections::HashSet<&str> = input
            .steps
            .iter()
            .filter(|s| s.evaluate_score)
            .map(|s| s.name.as_str())
            .collect();
        tracing::debug!(
            scored_count = scored_step_names.len(),
            names = ?scored_step_names,
            "Scored evaluation candidates"
        );
        tracing::debug!(
            total_nodes = task_results.len(),
            "Checking scored evaluation targets"
        );
        if let Some(ref se_svc) = self.scored_evaluation_service {
            for tr in &task_results {
                if tr.status != TaskStatus::Success {
                    continue;
                }
                if !scored_step_names.contains(tr.node_name.as_str()) {
                    tracing::debug!(node = %tr.node_name, "Skipping — not in scored steps");
                    continue;
                }
                tracing::debug!(node = %tr.node_name, "Running scored evaluation");
                let node_id = match uuid::Uuid::parse_str(&tr.node_id) {
                    Ok(id) => id,
                    Err(_) => continue,
                };
                let artifact = tr.output.clone().unwrap_or_default();
                let rubric = Rubric::inline(serde_json::json!({
                    "scoring_key": "default"
                }));
                let input = ScoredEvalInput::new(
                    serde_json::Value::String(artifact),
                    rubric,
                    execution_id,
                    node_id,
                    &tr.node_name,
                );
                match se_svc.evaluate(input).await {
                    Ok(output) => {
                        tracing::debug!(
                            node = %tr.node_name,
                            passed = output.result.passed,
                            "Scored evaluation completed"
                        );
                    }
                    Err(e) => {
                        tracing::warn!(
                            node = %tr.node_name,
                            error = %e,
                            "Scored evaluation skipped"
                        );
                    }
                }
            }
        }

        // 4. Determine final status — approval-paused executions are NOT
        // terminal: they are resumable via `approve_execution`.
        // #1688: one rule, in `helpers::terminal_status`, deciding both the empty case and the rest.
        // A run that declared steps and recorded no result did not complete, and it says so.
        let final_status =
            Self::terminal_status(input.steps.len(), &task_results, approval_pending);
        if final_status == ExecutionStatus::NothingRan {
            tracing::warn!(
                %execution_id,
                declared = input.steps.len(),
                "no step produced a task result; the run is not Completed"
            );
        }

        // 5. Save final state — for an approval pause, persist the graph +
        // node states + approved set so a DIFFERENT process can resume the
        // run (GAP-3 cross-process resume).
        let save_out = if approval_pending {
            let mut state =
                crate::state_persistence::domain::ExecutionState::new(execution_id, String::new());
            state.status = crate::state_persistence::domain::ExecutionStatus::Pending;
            state.graph = Some(graph_for_resume.clone());
            state.approved = Vec::new();
            state.exec_node_states = Some(exec_output.result.execution_states.clone());
            // #1609: attribution is a fact about the run, not about the resumer. A resume
            // re-sends an envelope for the same execution, so the trigger's `repository` and
            // `author` are recorded here — where the run's own input is still in scope — and
            // read back by the host on the resume path instead of being written as `None`.
            // Only the pausable state carries them: a terminal run's envelope is built
            // in-process from the same input, so nothing reads it back later.
            state.repository = input.repository.clone();
            state.author = input.author.clone();
            // #1691 / ADR-029 D2: the resume seals the run, and a seal names the tree the run named.
            // Recorded here — where the run's own input is still in scope — for the same reason the
            // two fields above are, and for one more: the resume is asked for an execution id and a
            // step list, so without this the record would have to name the process's directory.
            state.repo_root = Some(input.repo_root.clone());
            self.state_manager
                .save_state(state_dto::SaveStateInput { state })
                .await
        } else {
            self.state_manager
                .save_state(Self::make_final_state(
                    execution_id,
                    final_status,
                    Some(&exec_output.result.execution_states),
                ))
                .await
        };
        save_out.map_err(|e| OrchestratorError::StatePersistenceFailed {
            detail: e.to_string(),
            state: format!("{final_status:?}"),
        })?;

        // 6. Quality Gate evaluation (#1585): the level is derived from what the steps recorded, and
        // it leaves this function on the output instead of dying in a log line.
        let mut quality: Option<crate::quality_gates::application::dto::ClassifyTestScopeOutput> =
            None;
        if let Some(ref quality_svc) = self.quality_gate_service {
            let classify_input = ClassifyTestScopeInput {
                outcomes: Self::recorded_outcomes(&graph_for_resume, &task_results),
            };
            if let Ok(classify_out) = quality_svc.classify_test_scope(classify_input).await {
                use crate::quality_gates::domain::GreenContract;
                let eval_input = EvaluateGateInput {
                    contract: GreenContract::default(),
                    observed_level: Some(classify_out.level),
                    task_id: Some(execution_id.to_string()),
                };
                if let Ok(eval_out) = quality_svc.evaluate_gate(eval_input).await {
                    tracing::info!(
                        %execution_id,
                        quality=%eval_out.summary,
                        source = classify_out.source.as_str(),
                        evidence = ?classify_out.evidence,
                        "Quality gate evaluated"
                    );
                }
                quality = Some(classify_out);
            }
        }

        // 7. Policy Engine evaluation
        if let Some(ref policy_svc) = self.policy_engine {
            let green_level = if final_status == ExecutionStatus::Completed {
                3u8
            } else if final_status == ExecutionStatus::PartialFailure {
                1u8
            } else {
                0u8
            };
            let context = LaneContext {
                lane_id: execution_id.to_string(),
                green_level,
                branch_freshness_secs: 0,
                blocker: LaneBlocker::None,
                review_status: ReviewStatus::Pending,
                diff_scope: DiffScope::Scoped,
                completed: final_status == ExecutionStatus::Completed,
                reconciled: false,
                scoring_scores: std::collections::HashMap::new(),
            };
            let eval_policy_input = EvaluatePolicyInput {
                context,
                rule_filter: None,
            };
            if let Ok(eval_policy_out) = policy_svc.evaluate(eval_policy_input).await {
                for action in eval_policy_out.actions {
                    tracing::info!(%execution_id, ?action, "Policy action dispatched");
                }
            }
        }

        // 8. Drain events
        let events = self
            .event_bus
            .drain_persisted(event_app::DrainPersistedInput { clear: true })
            .await
            .map(|o| {
                o.events
                    .into_iter()
                    // The bus is shared with earlier runs in the same process;
                    // an approval leaves its events undrained. A run's record
                    // must carry only its own events (#1223).
                    .filter(|pe| pe.event.execution_id() == &execution_id)
                    .map(|pe| {
                        let ts = *pe.event.timestamp();
                        ExecutionEventInfo {
                            event_type: pe.event.event_type_name().to_string(),
                            summary: pe.event.event_type_name().to_string(),
                            occurred_at: ts,
                            correlation_id: Some(*pe.event.execution_id()),
                            payload: pe.event.payload_json(),
                            status: pe.event.event_info_status(),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        // 9. Build record
        let (git_commit, git_branch) = Self::detect_git_info(&input.repo_root);
        let record = self.build_record(
            execution_id,
            started_at,
            final_status,
            Some(pmeta),
            task_results,
            ExecutionContext {
                // Cloned so the receipt path below can still name the workspace it sealed into; one
                // `String` is cheaper than threading the path through four signatures.
                repo_root: input.repo_root.clone(),
                symbol_graph_hash: None,
                git_commit,
                git_branch,
                environment: std::env::var("RIGORIX_MCP_SERVER")
                    .map(|_| "rigorix_mcp".to_string())
                    .unwrap_or_else(|_| "rigorix_mcp".to_string()),
                metadata: HashMap::new(),
            },
            events,
        );

        // 9b. Seal what was observed, before the envelope summarises it (#1527 P3).
        //
        // The attestation answers the receipt: which steps ran, whether each did what it declared,
        // and the caller's own quality claim (echoed, never upgraded). It is written to the state
        // directory — a sibling of the repository, outside every workspace — and the envelope
        // carries its **digest**, never a copy: one sealed record, one home.
        //
        // A missing key means nothing is sealed (`FileAttestationStore::put` refuses an unsigned
        // record), and the absence is reported rather than papered over: no digest in the envelope,
        // and the store's reason in the log at `error`, because a receipt-driven run that produced
        // no attestation is a deployment defect rather than a normal state.
        let observations = match (recorder.as_ref(), verified_receipt.as_ref()) {
            (Some(recorder), Some(verified)) => Some(recorder.finish(verified.receipt())),
            _ => None,
        };
        let observed_paths: Vec<String> = observations
            .as_ref()
            .map(|o| o.run.iter().map(|e| e.path.clone()).collect())
            .unwrap_or_default();
        // ── A run paused for approval is not sealed (#1691, ADR-029 D1) ──
        // `execute_graph` returned `approval_pending: true` with an empty `node_results`. Sealing
        // here produced a signed, digest-carrying observation of a run that had not run, returned by
        // the same door a host uses to learn what a run did. The pause writes nothing and says which
        // absence it is; the resume seals the run the run actually was (D2).
        let seal = if approval_pending {
            let cause = crate::receipt::SealFailure::run_not_terminal(format!(
                "{:?}",
                ExecutionStatus::PendingApproval
            ));
            tracing::info!(
                execution_id = %execution_id,
                cause = cause.code(),
                "attestation not sealed at the approval pause: {cause}"
            );
            crate::receipt::SealOutcome::never_sealed(cause)
        } else {
            let outcomes: Vec<effects::StepOutcome<'_>> = record
                .task_results
                .iter()
                .map(|tr| effects::StepOutcome {
                    name: tr.node_name.as_str(),
                    status: tr.status,
                    error: tr.error.as_deref(),
                })
                .collect();
            let observation = match observations.as_ref() {
                Some(observations) => effects::EffectObservation::Recorded(observations),
                None => effects::EffectObservation::NotRecorded {
                    reason: "the run produced no observation: its recorder measured nothing",
                },
            };
            self.seal_attestation(
                &input.repo_root,
                input.identity.as_ref().map(|i| i.subject.as_str()),
                verified_receipt.as_ref(),
                &outcomes,
                u64::from(record.planning.total_tokens),
                observation,
            )
        };

        // 10. Evidence: built, signed, persisted and delivered — and the run says
        // which of those happened (#1480). The result is consumed, never dropped.
        let evidence = self
            .record_evidence(
                &record,
                input.repository.clone(),
                input.author.clone(),
                input.identity.clone(),
                EnvelopeReferences {
                    receipt_digest: receipt_digest.clone(),
                    attestation_digest: seal.digest().map(str::to_string),
                },
                // The same set the attestation was sealed from: one observation, two records, so an
                // envelope and the attestation beside it cannot disagree about what the run wrote.
                &observed_paths,
            )
            .await;

        // Update state
        if let Some(ref mut s) = *self.current_execution.write().await {
            s.status = final_status;
        }

        // Commit the runbook's budget reservations (1 call per step). The
        // RAII guard (GAP-A-09) reconciles atomically and marks itself
        // committed so its Drop does not roll back a committed reservation.
        for r in &reservations {
            // A commit that fails leaves the reservation to reconcile on drop —
            // correct, but the ledger should say so rather than the branch being
            // indistinguishable from a successful commit (#1481 rule 2).
            let committed: Result<(), crate::budget_tracking::domain::LlmBudgetError> =
                if let Some(ref guard) = r.reservation_guard {
                    guard.commit(1).await
                } else {
                    self.budget_service
                        .commit(budget_app::CommitReservationInput {
                            execution_id,
                            call_id: r.reservation.call_id,
                            reserved_tokens: r.reservation.reserved_tokens,
                            actual_tokens: 1,
                        })
                        .await
                        .map(|_| ())
                };
            if let Err(error) = committed {
                tracing::warn!(
                    %execution_id,
                    call_id = %r.reservation.call_id,
                    "budget reservation commit failed ({error}); the guard reconciles it on drop"
                );
            }
        }

        tracing::info!(%execution_id, status=?final_status, "run_from_template completed");
        Ok(RunOutput {
            execution_id,
            record,
            evidence,
            receipt_digest,
            seal,
            quality,
        })
    }

    async fn plan_from_template(
        &self,
        input: PlanFromTemplateInput,
    ) -> Result<PlanOnlyOutput, OrchestratorError> {
        // L1 identity gate — a preview must show the same refusal the run it
        // precedes would hit (require_identity without attested caller).
        self.enforce_identity_requirement(
            &input.steps,
            input.identity.as_ref(),
            input.identity_verification_failure.as_deref(),
        )?;
        // Same R2 gate as `run_from_template` — a preview must show the same
        // promotion/denial decisions as the run it precedes. L2: principal
        // prefers the attested claim's subject.
        let principal = input
            .identity
            .as_ref()
            .map(|i| i.subject.as_str())
            .or(input.author.as_deref());
        let (gated_steps, findings, requirement_findings) =
            policy_pipeline::PolicyPipeline::new(self)
                .apply(
                    &input.steps,
                    None,
                    principal,
                    input.identity.as_ref(),
                    input.identity_verification_failure.as_deref(),
                )
                .await?;
        let steps: &[super::dto::TemplateStepDef] = &gated_steps;
        let graph = self.build_graph_from_steps(steps)?;
        Ok(PlanOnlyOutput {
            plan: serde_json::json!({
                "template_name": input.template_name,
                "step_count": input.steps.len(),
                "mode": "from_template",
            }),
            graph: serde_json::to_value(&graph).unwrap_or_default(),
            sequence_findings: findings,
            requirement_findings,
        })
    }

    fn event_bus(&self) -> &dyn event_app::EventBusService {
        &*self.event_bus
    }

    async fn approve_execution(
        &self,
        input: ApproveExecutionInput,
    ) -> Result<ApproveExecutionOutput, OrchestratorError> {
        self.approve_execution_flow(input).await
    }

    async fn execution_state(
        &self,
        execution_id: Uuid,
    ) -> Result<exec_dto::GetExecutionStateOutput, OrchestratorError> {
        self.execution_service
            .get_execution_state(exec_dto::GetExecutionStateInput {
                dag_id: execution_id,
            })
            .await
            .map_err(|e| OrchestratorError::Internal {
                detail: format!("Failed to query execution state: {e}"),
                source_module: "orchestrator".into(),
            })
    }
}

// Mocks moved to orchestrator_mocks.rs
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests;

/// L1 identity gate core (F-20260907-05): refuse at plan time when ANY
/// step declares `require_identity = true` and the caller has no attested
/// identity (no claim, or source = `Unverified`). Fail closed — the step
/// never dispatches. Free function so the gate is unit-testable without a
/// full orchestrator instance.
fn check_identity_gate(
    steps: &[super::dto::TemplateStepDef],
    identity: Option<&crate::identity::domain::IdentityRef>,
    verification_failure: Option<&str>,
) -> Result<(), OrchestratorError> {
    let attested = identity
        .filter(|i| {
            !matches!(
                i.source,
                crate::identity::domain::IdentitySource::Unverified
            )
        })
        .is_some();
    for step in steps {
        if step.require_identity && !attested {
            return Err(OrchestratorError::IdentityRequired {
                step: step.name.clone(),
                status: if identity.is_some() {
                    "unverified".to_string()
                } else {
                    "unauthenticated".to_string()
                },
                // Only meaningful when a claim is present (#1285): with no
                // claim there is no verification attempt to blame.
                reason: identity.and(verification_failure.map(str::to_string)),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod identity_gate_tests;
