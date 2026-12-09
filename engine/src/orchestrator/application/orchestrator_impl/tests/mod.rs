//! @canonical .pi/architecture/modules/orchestrator.md
pub(crate) use super::*;

pub(crate) use crate::sequence_policy::domain::{
    ParamMatchKind, ParamPredicate, RequirementAction, RuleAction, SequencePolicyConfig,
    SequenceRule, StepPredicate, StepRequirement,
};

/// Captures the `BuildEnvelopeInput` the orchestrator sends to audit.
///
/// Used by the identity AC#6 test — verifies `RunInput.identity` flows
/// into the envelope identity block (redacted).
struct CapturingAuditService {
    captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>>,
}

#[async_trait]
impl audit_app::AuditService for CapturingAuditService {
    async fn build_and_send(
        &self,
        input: audit_app::BuildEnvelopeInput,
    ) -> Result<audit_app::BuildEnvelopeOutput, crate::audit::domain::AuditError> {
        *self.captured.lock().unwrap() = Some(input);
        Ok(audit_app::BuildEnvelopeOutput {
            envelope: crate::audit::domain::AuditEnvelope {
                execution_id: Uuid::new_v4(),
                timestamp: chrono::Utc::now(),
                template_id: "captured".into(),
                planning_hash: "hash".into(),
                source: None,
                repository: None,
                author: None,
                identity: None,
                effect_key: None,
                total_tokens: 0,
                duration_ms: 0,
                git_commit: None,
                git_branch: None,
                model_version: None,
                planning_prompt: None,
                file_paths: vec![],
                events: vec![],
                scoring_results: std::collections::HashMap::new(),
                approval_events: Vec::new(),
                sequence_policy_findings: Vec::new(),
                requirement_findings: Vec::new(),
                precondition_findings: Vec::new(),
                scope_violations: Vec::new(),
                scope_check: None,
                decision_context_ref: None,
                signature: None,
                evidence_degraded: false,
                producer_id: None,
                sequence: None,
                prev_hash: None,
                history_integrity: None,
                anchor_head: None,
                history_policy: None,
                ..Default::default()
            },
            signed: false,
            event_count: 0,
            // the mock records the input, not the evidence state
            degraded: None,
        })
    }

    async fn retry_pending(
        &self,
    ) -> Result<audit_app::RetryPendingOutput, crate::audit::domain::AuditError> {
        Ok(audit_app::RetryPendingOutput {
            delivered: 0,
            still_pending: 0,
            dropped: 0,
        })
    }

    async fn status(
        &self,
    ) -> Result<audit_app::AuditStatusOutput, crate::audit::domain::AuditError> {
        Ok(audit_app::AuditStatusOutput {
            pending_count: 0,
            circuit_breaker_state: crate::audit::domain::CircuitBreakerState::Closed,
            backend_available: false,
        })
    }
}

/// An audit service whose evidence is incomplete, for the #1480 acceptance.
///
/// It returns `Ok` with a degraded outcome — the exact shape the orchestrator
/// used to drop: a successful send call whose *content* said the evidence did
/// not get written.
struct DegradedAuditService {
    /// Builds the envelope the way the capturing mock does.
    inner: CapturingAuditService,
    reason: String,
    undelivered: u32,
}

#[async_trait]
impl audit_app::AuditService for DegradedAuditService {
    async fn build_and_send(
        &self,
        input: audit_app::BuildEnvelopeInput,
    ) -> Result<audit_app::BuildEnvelopeOutput, crate::audit::domain::AuditError> {
        let mut output = self.inner.build_and_send(input).await?;
        output.degraded = Some(audit_app::DegradedEvidence {
            reason: self.reason.clone(),
            undelivered: self.undelivered,
        });
        Ok(output)
    }

    async fn retry_pending(
        &self,
    ) -> Result<audit_app::RetryPendingOutput, crate::audit::domain::AuditError> {
        Ok(audit_app::RetryPendingOutput {
            delivered: 0,
            still_pending: 0,
            dropped: 0,
        })
    }

    async fn status(
        &self,
    ) -> Result<audit_app::AuditStatusOutput, crate::audit::domain::AuditError> {
        Ok(audit_app::AuditStatusOutput {
            pending_count: 0,
            circuit_breaker_state: crate::audit::domain::CircuitBreakerState::Closed,
            backend_available: true,
        })
    }
}

/// In-memory sequence-policy repository serving a fixed rule config.
struct FixedPolicyRepo {
    config: Option<crate::sequence_policy::domain::SequencePolicyConfig>,
}

#[async_trait]
impl crate::sequence_policy::infrastructure::repository::SequencePolicyRepository
    for FixedPolicyRepo
{
    async fn load_config(
        &self,
    ) -> Result<
        Option<crate::sequence_policy::domain::SequencePolicyConfig>,
        crate::sequence_policy::domain::SequencePolicyError,
    > {
        Ok(self.config.clone())
    }
}

/// The canonical conference rule with the given action (module spec
/// §Configuration): remove(conf-2026) → add(conf-2026), window 3.
fn conference_policy(action: RuleAction) -> SequencePolicyConfig {
    let param = || ParamPredicate {
        pointer: "/event_id".to_string(),
        kind: ParamMatchKind::Exact,
        value: Some("conf-2026".to_string()),
        step: None,
    };
    SequencePolicyConfig {
        fail_closed: true,
        requirements: Vec::new(),
        rules: vec![SequenceRule {
            id: "registration-remove-then-reassign".to_string(),
            name: "No remove-then-reassign of a full event seat".to_string(),
            description: "conference seat".to_string(),
            steps: vec![
                StepPredicate {
                    tool: "registration_remove".to_string(),
                    params: vec![param()],
                },
                StepPredicate {
                    tool: "registration_add".to_string(),
                    params: vec![param()],
                },
            ],
            window: Some(3),
            action,
            history: None,
        }],
    }
}

/// Orchestrator with a REAL execution engine + REAL sequence-policy
/// service evaluating the canonical conference rule.
/// Attach the approval binding that every approval now requires (#1235).
fn bind_test_approvals(
    executor: crate::execution_engine::application::service_impl::ParallelExecutionServiceImpl,
) -> crate::execution_engine::application::service_impl::ParallelExecutionServiceImpl {
    use crate::approval::application::ApprovalServiceImpl;
    use crate::approval::infrastructure::repository::InMemoryApprovalRepository;
    use crate::execution_engine::application::service_impl::SessionGraphResolver;

    let repository = Arc::new(InMemoryApprovalRepository::new());
    let resolver = Arc::new(SessionGraphResolver::new(executor.sessions_handle()));
    let service = ApprovalServiceImpl::new(
        repository,
        resolver,
        b"engine-test-run-key".to_vec(),
        std::time::Duration::from_secs(3600),
    );
    executor.with_approval_service(Arc::new(service))
}

fn real_orchestrator_with_conference_policy(action: RuleAction) -> OrchestratorServiceImpl {
    use crate::event_system::application::event_bus_service_impl::EventBusServiceImpl;
    use crate::execution_engine::application::service_impl::{
        ParallelExecutionServiceImpl, RetryEvaluationServiceImpl,
    };
    use crate::execution_engine::domain::ParallelExecutorConfig;
    use crate::sequence_policy::application::service_impl::SequencePolicyServiceImpl;

    let executor: Arc<dyn exec_svc::ParallelExecutionService> =
        Arc::new(bind_test_approvals(ParallelExecutionServiceImpl::new(
            ParallelExecutorConfig::default(),
            Box::new(RetryEvaluationServiceImpl::new()),
            Arc::new(EventBusServiceImpl::default()),
        )));
    let policy = Arc::new(SequencePolicyServiceImpl::new(Box::new(FixedPolicyRepo {
        config: Some(conference_policy(action)),
    })));
    OrchestratorServiceImpl::ungoverned(
        OrchestratorConfig::default(),
        Arc::new(super::super::orchestrator_mocks::MockPlanningService::new()),
        executor,
        Arc::new(super::super::orchestrator_mocks::MockStateService::new()),
        Arc::new(super::super::orchestrator_mocks::MockCancellationService),
        Arc::new(super::super::orchestrator_mocks::MockEventBusService::new()),
        None,
        Arc::new(super::super::orchestrator_mocks::MockBudgetService),
        None,
    )
    .with_sequence_policy(policy)
}

/// The remove-then-add runbook: BOTH steps declare `requires_approval =
/// false` — without the promote rule nothing would pause.
fn conference_runbook() -> Vec<crate::orchestrator::dto::TemplateStepDef> {
    let step = |name: &str| crate::orchestrator::dto::TemplateStepDef {
        name: name.to_string(),
        tool: name.to_string(),
        description: name.to_string(),
        parameters: serde_json::json!({ "event_id": "conf-2026" }),
        require_identity: false,
        requires_approval: false,
        timeout_secs: None,
        evaluate_score: false,
        depends_on: Vec::new(),
    };
    vec![step("registration_remove"), step("registration_add")]
}

/// R9 (ADR-015): a requirement over a `run_command` reaching the payout
/// script — must be attested and carry canonical effect parameters.
fn payout_requirement(action: RequirementAction) -> SequencePolicyConfig {
    SequencePolicyConfig {
        fail_closed: true,
        requirements: vec![StepRequirement {
            id: "payout-guard".to_string(),
            name: "Payout commands must be attested and carry canonical effect data".to_string(),
            description: "raw run_command must not reach the payout script".to_string(),
            r#match: StepPredicate {
                tool: "run_command".to_string(),
                params: vec![ParamPredicate {
                    pointer: "/command".to_string(),
                    kind: ParamMatchKind::Glob,
                    value: Some("*execute_payout.sh*".to_string()),
                    step: None,
                }],
            },
            require_identity: true,
            require_params: vec!["/beneficiary".to_string(), "/effect_key".to_string()],
            require_companion_step: None,
            action,
        }],
        rules: Vec::new(),
    }
}

/// The composed-plan bypass this requirement closes: a raw `run_command`
/// that invokes the payout script, optionally carrying the parameters the
/// plan is supposed to declare.
fn payout_runbook(include_params: bool) -> Vec<crate::orchestrator::dto::TemplateStepDef> {
    let mut parameters = serde_json::json!({
        "command": "bash .rigorix/scripts/execute_payout.sh acct 100"
    });
    if include_params {
        parameters["beneficiary"] = serde_json::json!("acct-1");
        parameters["effect_key"] = serde_json::json!("eff-1");
    }
    vec![crate::orchestrator::dto::TemplateStepDef {
        name: "payout".to_string(),
        tool: "run_command".to_string(),
        description: "payout".to_string(),
        parameters,
        requires_approval: false,
        require_identity: false,
        timeout_secs: None,
        evaluate_score: false,
        depends_on: Vec::new(),
    }]
}

/// Orchestrator with a REAL execution engine + a sequence-policy service
/// evaluating the given R9 requirement config.
fn real_orchestrator_with_requirement(config: SequencePolicyConfig) -> OrchestratorServiceImpl {
    use crate::event_system::application::event_bus_service_impl::EventBusServiceImpl;
    use crate::execution_engine::application::service_impl::{
        ParallelExecutionServiceImpl, RetryEvaluationServiceImpl,
    };
    use crate::execution_engine::domain::ParallelExecutorConfig;
    use crate::sequence_policy::application::service_impl::SequencePolicyServiceImpl;

    let executor: Arc<dyn exec_svc::ParallelExecutionService> =
        Arc::new(ParallelExecutionServiceImpl::new(
            ParallelExecutorConfig::default(),
            Box::new(RetryEvaluationServiceImpl::new()),
            Arc::new(EventBusServiceImpl::default()),
        ));
    let policy = Arc::new(SequencePolicyServiceImpl::new(Box::new(FixedPolicyRepo {
        config: Some(config),
    })));
    OrchestratorServiceImpl::ungoverned(
        OrchestratorConfig::default(),
        Arc::new(super::super::orchestrator_mocks::MockPlanningService::new()),
        executor,
        Arc::new(super::super::orchestrator_mocks::MockStateService::new()),
        Arc::new(super::super::orchestrator_mocks::MockCancellationService),
        Arc::new(super::super::orchestrator_mocks::MockEventBusService::new()),
        None,
        Arc::new(super::super::orchestrator_mocks::MockBudgetService),
        None,
    )
    .with_sequence_policy(policy)
}

fn payout_input(
    orphan: bool,
    include_params: bool,
    identity: Option<crate::identity::domain::IdentityRef>,
) -> RunFromTemplateInput {
    RunFromTemplateInput {
        steps: payout_runbook(include_params),
        repo_root: "/tmp/t".into(),
        execution_id: if orphan { None } else { Some(Uuid::new_v4()) },
        template_name: "payout".into(),
        repository: None,
        identity,
        identity_verification_failure: None,
        author: None,
        enforcement_preset: None,
        receipt: None,
    }
}

/// Records which plan-time gate ran, so the composed `PolicyPipeline` order
/// can be asserted (AC #4, #916).
pub(crate) struct RecordingPolicy {
    pub(crate) order: std::sync::Mutex<Vec<&'static str>>,
}

#[async_trait::async_trait]
impl crate::sequence_policy::application::service::SequencePolicyService for RecordingPolicy {
    async fn evaluate_plan(
        &self,
        _steps: &[crate::sequence_policy::application::dto::PlannedStep],
        _principal: Option<&str>,
    ) -> Result<
        Vec<crate::sequence_policy::domain::SequenceMatch>,
        crate::sequence_policy::domain::SequencePolicyError,
    > {
        self.order.lock().unwrap().push("evaluate_plan");
        Ok(Vec::new())
    }

    async fn evaluate_prefix(
        &self,
        _prefix: &[crate::sequence_policy::application::dto::DispatchedStep],
        _next: &crate::sequence_policy::application::dto::PlannedStep,
        _principal: Option<&str>,
    ) -> Result<
        Vec<crate::sequence_policy::domain::SequenceMatch>,
        crate::sequence_policy::domain::SequencePolicyError,
    > {
        Ok(Vec::new())
    }

    async fn evaluate_requirements(
        &self,
        _steps: &[crate::sequence_policy::application::dto::PlannedStep],
        _identity_attested: bool,
    ) -> Result<
        Vec<crate::sequence_policy::domain::RequirementFinding>,
        crate::sequence_policy::domain::SequencePolicyError,
    > {
        self.order.lock().unwrap().push("evaluate_requirements");
        Ok(Vec::new())
    }
}

mod approval;
mod dispatch;
mod nothing_ran;
mod pause_seal;
mod plan;
mod policies;
mod quality;
mod receipt_gate;
mod run;
mod step_dependencies;
