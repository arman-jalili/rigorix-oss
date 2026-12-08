//! EngineFacadeImpl — concrete implementation of the EngineFacade trait.
//!
//! @canonical .pi/architecture/modules/execution-tools.md#enginefacade-impl
//! Implements: EngineFacade trait — wraps rigorix-engine for execution, validation, enforcement
//!
//! The EngineFacadeImpl delegates execution and plan validation to the
//! OrchestratorService (from-template path), which handles state persistence,
//! DAG execution, quality gates, policy engine, and audit dispatch.
//! Enforcement checks remain direct for check_enforcement().

// #1083: approved process-spawning sink — fixed-argv `git remote/config` reads.
// See `.pi/architecture/modules/tool-system.md#process-spawning-sinks`.
#![allow(clippy::disallowed_types)]

use async_trait::async_trait;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::timeout;
use uuid::Uuid;

use rigorix_engine::enforcement::application::dto::GetBudgetStatusInput;
use rigorix_engine::enforcement::domain::EnforcementError;
use rigorix_engine::orchestrator::application::dto::{
    ApproveExecutionInput, PlanFromTemplateInput, RunFromTemplateInput, RunInput, TemplateStepDef,
};
use rigorix_engine::orchestrator::application::service::OrchestratorService;
use rigorix_engine::orchestrator::domain::OrchestratorError;

use crate::execution_tools::domain::entity::EngineFacade;
use crate::execution_tools::domain::error::EngineFacadeError;
use crate::execution_tools::domain::value::{
    ApprovalResult, BudgetStatus, CostBreakdown, EnforcementStatus, ExecutionId, ExecutionResult,
    ExecutionStatus, PlanTemplate, RequirementFinding, SequencePolicyFinding, StepResult,
    ValidationResult,
};

use super::repository::ExecutionRepository;

/// Configuration for the EngineFacade implementation.
#[derive(Debug, Clone)]
pub struct EngineFacadeConfig {
    pub execute_timeout: Duration,
    pub validate_timeout: Duration,
    pub enforcement_enabled: bool,
    pub repo_root: String,
}

impl Default for EngineFacadeConfig {
    fn default() -> Self {
        Self {
            execute_timeout: Duration::from_secs(300),
            validate_timeout: Duration::from_secs(60),
            enforcement_enabled: true,
            repo_root: ".".into(),
        }
    }
}

/// Concrete EngineFacade that wraps rigorix-engine's OrchestratorService.
///
/// Execute() and validate_plan() delegate to the orchestrator's from-template
/// path, which handles the full lifecycle: state persistence, DAG execution,
/// quality gates, policy engine, and audit dispatch.
pub struct EngineFacadeImpl {
    orchestrator: Arc<dyn OrchestratorService>,
    enforcer: Arc<dyn rigorix_engine::enforcement::application::ExecutionEnforcer>,
    repository: Arc<dyn ExecutionRepository>,
    config: EngineFacadeConfig,
    instance_id: Uuid,
}

impl EngineFacadeImpl {
    pub fn new(
        orchestrator: Arc<dyn OrchestratorService>,
        enforcer: Arc<dyn rigorix_engine::enforcement::application::ExecutionEnforcer>,
        repository: Arc<dyn ExecutionRepository>,
        config: EngineFacadeConfig,
    ) -> Self {
        Self {
            orchestrator,
            enforcer,
            repository,
            config,
            instance_id: Uuid::new_v4(),
        }
    }

    /// Create a test instance with default configuration.
    #[allow(dead_code)]
    pub fn test_instance(
        orchestrator: Arc<dyn OrchestratorService>,
        enforcer: Arc<dyn rigorix_engine::enforcement::application::ExecutionEnforcer>,
    ) -> Self {
        use crate::execution_tools::infrastructure::in_memory_repository::InMemoryExecutionRepository;
        Self::new(
            orchestrator,
            enforcer,
            Arc::new(InMemoryExecutionRepository::new()),
            EngineFacadeConfig::default(),
        )
    }
}

// ── Helpers ──────────────────────────────────────────────────────────────

/// Convert an MCP PlanTemplate to engine TemplateStepDefs.
fn plan_to_step_defs(plan: &PlanTemplate) -> Vec<TemplateStepDef> {
    plan.steps()
        .iter()
        .map(|s| TemplateStepDef {
            name: s.name().to_string(),
            tool: s.tool().to_string(),
            description: s.description().to_string(),
            parameters: s.parameters().clone(),
            // Propagate the plan's frozen-contract approval flag so the
            // engine can pause for human sign-off.
            requires_approval: s.requires_approval(),
            // L1 (F-20260907-05): propagate the identity-gate flag so the
            // engine refuses flagged steps for unauthenticated callers.
            require_identity: s.require_identity(),
            timeout_secs: s.timeout_secs(),
            evaluate_score: s.evaluate_score(),
            // The MCP plan template has no dependency concept of its own; a caller that supplies
            // one passes it through the engine DTO (#1526). Empty here keeps the sequential
            // contract byte-identical.
            depends_on: Vec::new(),
        })
        .collect()
}

/// Convert engine TaskResult list to MCP StepResult list.
///
/// Non-JSON output (e.g. file contents) is wrapped as a JSON string
/// instead of being silently dropped.
fn task_results_to_steps(
    results: &[rigorix_engine::orchestrator::domain::record::TaskResult],
) -> Vec<StepResult> {
    results
        .iter()
        .map(|tr| {
            let output = tr.output.as_ref().map(|o| {
                // Try to parse as JSON first; if it fails, wrap as string.
                serde_json::from_str(o)
                    .ok()
                    .unwrap_or_else(|| serde_json::Value::String(o.clone()))
            });
            StepResult::new(
                tr.node_name.clone(),
                tr.status == rigorix_engine::orchestrator::domain::record::TaskStatus::Success,
                tr.error.clone(),
                output.unwrap_or(serde_json::Value::Null),
                tr.duration_ms,
            )
        })
        .collect()
}

/// Derive "owner/repo" from `git remote get-url origin` in the given repo root.
fn derive_repository(repo_root: &str) -> Option<String> {
    let output = rigorix_engine::common::process_env::git_std_command()
        .args(["-C", repo_root, "remote", "get-url", "origin"])
        .output()
        .ok()?;
    if output.status.success() {
        let url = String::from_utf8_lossy(&output.stdout).trim().to_string();
        parse_repo_from_url(&url)
    } else {
        None
    }
}

/// Derive author email from `git config user.email` in the given repo root.
fn derive_author(repo_root: &str) -> Option<String> {
    let output = rigorix_engine::common::process_env::git_std_command()
        .args(["-C", repo_root, "config", "user.email"])
        .output()
        .ok()?;
    if output.status.success() {
        let email = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if email.is_empty() { None } else { Some(email) }
    } else {
        None
    }
}

/// Normalize common git remote URL formats to "owner/repo".
fn parse_repo_from_url(url: &str) -> Option<String> {
    let stripped = url
        .trim()
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| url.strip_prefix("ssh://"))
        .unwrap_or(url);

    let path = if let Some(at_pos) = stripped.find('@') {
        if let Some(colon_pos) = stripped[at_pos..].find(':') {
            &stripped[at_pos + colon_pos + 1..]
        } else {
            stripped
        }
    } else if let Some(slash_pos) = stripped.find('/') {
        &stripped[slash_pos + 1..]
    } else {
        stripped
    };

    let path = path.strip_suffix(".git").unwrap_or(path);

    if path.split('/').count() == 2 && !path.is_empty() && !path.starts_with('/') {
        Some(path.to_string())
    } else {
        None
    }
}

fn map_orchestrator_error(err: OrchestratorError) -> EngineFacadeError {
    match &err {
        OrchestratorError::ExecutionFailed { detail, .. } => {
            EngineFacadeError::EngineError(detail.clone())
        }
        OrchestratorError::PlanningFailed { detail, .. } => {
            EngineFacadeError::Internal(format!("Planning failed: {detail}"))
        }
        // #888 OSS-C2: keep the structured orchestrator variants structured so
        // the native API can emit the ADR-0001 D6 taxonomy (denied_by_sequence
        // with rule_id + step, policy_violation, identity_required) instead of
        // flattening them into an opaque Internal string.
        OrchestratorError::SequencePolicyDenied {
            later_step,
            rule_id,
        } => EngineFacadeError::SequencePolicyDenied {
            rule_id: rule_id.clone(),
            step: later_step.clone(),
        },
        OrchestratorError::HistoryUnanchoredRefused { rule_id, step } => {
            EngineFacadeError::HistoryUnanchoredRefused {
                rule_id: rule_id.clone(),
                step: step.clone(),
            }
        }
        OrchestratorError::RequirementUnmet {
            requirement_id,
            step,
            unmet,
        } => EngineFacadeError::RequirementUnmet {
            requirement_id: requirement_id.clone(),
            step: step.clone(),
            unmet: unmet.clone(),
        },
        OrchestratorError::IdentityRequired {
            step,
            status,
            reason,
        } => EngineFacadeError::IdentityRequired {
            step: step.clone(),
            status: status.clone(),
            reason: reason.clone(),
        },
        _ => EngineFacadeError::Internal(err.to_string()),
    }
}

fn map_enforcement_error(err: EnforcementError) -> EngineFacadeError {
    match err {
        EnforcementError::BudgetExceeded {
            resource,
            used,
            limit,
        } => {
            let tool_calls_remaining = if resource == "tool_calls" {
                limit.saturating_sub(used)
            } else {
                0
            };
            let tokens_remaining = if resource == "tokens" {
                limit.saturating_sub(used)
            } else {
                0
            };
            EngineFacadeError::BudgetExceeded {
                tool_calls_remaining,
                tokens_remaining,
            }
        }
        EnforcementError::ToolBlocked { tool, .. } => {
            EngineFacadeError::EnforcementBlocked(format!("Tool blocked: {}", tool))
        }
        _ => EngineFacadeError::EnforcementBlocked(err.to_string()),
    }
}

// ── EngineFacade impl ────────────────────────────────────────────────────

#[async_trait]
impl EngineFacade for EngineFacadeImpl {
    async fn execute(
        &self,
        plan: PlanTemplate,
        repository: Option<String>,
        author: Option<String>,
        identity: Option<rigorix_engine::identity::IdentityRef>,
        verification_failure: Option<String>,
    ) -> Result<ExecutionResult, EngineFacadeError> {
        self.execute_with_receipt(
            plan,
            repository,
            author,
            identity,
            verification_failure,
            None,
        )
        .await
    }

    async fn execute_with_receipt(
        &self,
        plan: PlanTemplate,
        repository: Option<String>,
        author: Option<String>,
        identity: Option<rigorix_engine::identity::IdentityRef>,
        verification_failure: Option<String>,
        receipt: Option<crate::execution_tools::domain::receipt_input::ReceiptInput>,
    ) -> Result<ExecutionResult, EngineFacadeError> {
        // #1630: the declaration is validated *here*, before the enforcement pre-check and long before
        // the graph — through the crate's own door, so the refusal is the crate's vocabulary with the
        // crate's operands rather than a message this surface invented.
        let receipt = match receipt {
            None => None,
            Some(input) => match input.verify() {
                Ok((receipt, _)) => Some(receipt),
                Err(refusals) => {
                    return Err(EngineFacadeError::ReceiptRefused {
                        code: refusals
                            .first()
                            .map(|refusal| refusal.kind().to_string())
                            .unwrap_or_else(|| "malformed_document".to_string()),
                        detail: refusals
                            .iter()
                            .map(ToString::to_string)
                            .collect::<Vec<_>>()
                            .join("; "),
                    });
                }
            },
        };
        // Optional enforcement pre-check
        if self.config.enforcement_enabled {
            let _enforcement = self
                .enforcer
                .get_budget_status(GetBudgetStatusInput {
                    execution_id: self.instance_id.to_string(),
                    resources: None,
                })
                .await
                .map_err(map_enforcement_error)?;
        }

        // Auto-derive repository and author from git if not provided
        let repository = repository.or_else(|| derive_repository(&self.config.repo_root));
        let author = author.or_else(|| derive_author(&self.config.repo_root));

        let steps_def = plan_to_step_defs(&plan);
        let template_name = plan.name().to_string();

        let input = RunFromTemplateInput {
            steps: steps_def,
            repo_root: self.config.repo_root.clone(),
            execution_id: None, // orchestrator generates UUIDv7
            template_name,
            repository,
            author,
            identity,
            identity_verification_failure: verification_failure,
            enforcement_preset: None,
            // `None` on purpose, not unfinished wiring (#1619). This façade is the surface the MCP
            // tool, the CLI, the server and the action share, and none of them accepts a receipt in
            // its request shape: an R0 is a whole document with a workspace identity, declared
            // effects and a digest, and putting one behind a tool parameter is a contract change
            // across five published channels (and would let a caller declare its own effects).
            //
            // The crate's door for a host that *has* a receipt is
            // `rigorix_engine::receipt::run_receipt`, which runs it, seals the attestation and reads
            // it back. What the façade can honestly report is that it declared nothing — and it does:
            // #1630: the declaration the caller sent, when it sent one. `None` here is now a fact about
            // *this call* rather than about the surface, and the response names which state it is in.
            receipt: receipt.clone(),
        };

        let run_output = timeout(
            self.config.execute_timeout,
            self.orchestrator.run_from_template(input),
        )
        .await
        .map_err(|_| EngineFacadeError::Timeout {
            operation: "execute".into(),
            duration_secs: self.config.execute_timeout.as_secs(),
        })?
        .map_err(map_orchestrator_error)?;

        let record = &run_output.record;
        let steps = task_results_to_steps(&record.task_results);

        let status = match record.status {
            rigorix_engine::orchestrator::domain::record::ExecutionStatus::Completed => {
                ExecutionStatus::Completed
            }
            rigorix_engine::orchestrator::domain::record::ExecutionStatus::Failed
            | rigorix_engine::orchestrator::domain::record::ExecutionStatus::PartialFailure => {
                ExecutionStatus::Failed
            }
            rigorix_engine::orchestrator::domain::record::ExecutionStatus::Cancelled => {
                ExecutionStatus::Failed
            }
            // A run whose declared steps produced no result has not completed (#1688). The host's
            // vocabulary has no third terminal answer, and "failed" is the direction a host must
            // read it in: a settlement is not published for work that never ran.
            rigorix_engine::orchestrator::domain::record::ExecutionStatus::NothingRan => {
                ExecutionStatus::Failed
            }
            rigorix_engine::orchestrator::domain::record::ExecutionStatus::PendingApproval => {
                ExecutionStatus::PendingApproval
            }
        };

        let result = ExecutionResult::new(
            run_output.execution_id,
            status,
            steps,
            record.duration_ms,
            None,
            format!("rigorix://audit/{}", run_output.execution_id),
        )
        // #1491: the engine's evidence verdict crosses the facade. Dropping it here
        // made a lost envelope indistinguishable from a complete one at the surface.
        .with_evidence(crate::execution_tools::domain::value::EvidenceStatus::from(
            &run_output.evidence,
        ))
        // #1527: the receipt the run was admitted under crosses the facade for the same reason.
        .with_receipt_digest(run_output.receipt_digest.clone())
        // #1570: and so does the attestation, which lives in a directory the client cannot read.
        // Without this field a sealed run and an unsealed one are the same response.
        .with_attestation_digest(run_output.seal.digest().map(str::to_string))
        // #1630: the three "no digest" states are different facts, and the value a caller acts on
        // should not collapse them.
        .with_receipt_state(
            crate::execution_tools::domain::receipt_input::ReceiptState::classify(
                run_output.receipt_digest.as_deref(),
                run_output.seal.digest(),
            ),
        )
        // #1675: and *why* there is no digest crosses the facade too. `not_sealed` used to be the end
        // of the answer — three conditions collapsed into it, with the reason in a log the client does
        // not read. The engine now names the cause, so the client is no longer asked to guess that the
        // missing thing is an environment variable.
        .with_seal_cause(run_output.seal.cause());

        self.repository.save_execution(&result).await?;
        Ok(result)
    }

    async fn validate_plan(
        &self,
        plan: PlanTemplate,
        identity: Option<rigorix_engine::identity::IdentityRef>,
        verification_failure: Option<String>,
    ) -> Result<ValidationResult, EngineFacadeError> {
        let steps_def = plan_to_step_defs(&plan);
        let template_name = plan.name().to_string();

        let (author, identity) = match &identity {
            Some(id) => (None, Some(id.clone())),
            None => (None, None),
        };
        let input = PlanFromTemplateInput {
            steps: steps_def,
            repo_root: self.config.repo_root.clone(),
            template_name,
            author,
            identity,
            identity_verification_failure: verification_failure,
        };

        // R2 sequence-policy gate runs inside the orchestrator preview. A
        // matched `deny` rule REFUSES the preview with a structured
        // `SequencePolicyDenied` — surfaced here as an invalid validation
        // result with a structured finding (never a silent pass, never a raw
        // error). A matched `promote` rule returns plan-time findings that
        // the tool reports as warnings + machine-readable findings.
        let plan_output = timeout(
            self.config.validate_timeout,
            self.orchestrator.plan_from_template(input),
        )
        .await
        .map_err(|_| EngineFacadeError::Timeout {
            operation: "validate_plan".into(),
            duration_secs: self.config.validate_timeout.as_secs(),
        })?;

        let plan_output = match plan_output {
            Ok(out) => out,
            Err(OrchestratorError::SequencePolicyDenied {
                later_step,
                rule_id,
            }) => {
                let message = format!(
                    "Sequence policy denied step '{later_step}' (rule '{rule_id}'): \
                     the plan was refused before any step executed"
                );
                return Ok(ValidationResult::new(false, vec![], vec![message], None)
                    .with_findings(vec![SequencePolicyFinding {
                        rule_id,
                        later_step,
                        action: "deny".to_string(),
                    }]));
            }
            Err(OrchestratorError::RequirementUnmet {
                requirement_id,
                step,
                unmet,
            }) => {
                let message = format!(
                    "Operator requirement '{requirement_id}' refused step '{step}': missing {}",
                    unmet.join(", ")
                );
                return Ok(ValidationResult::new(false, vec![], vec![message], None)
                    .with_requirement_findings(vec![RequirementFinding {
                        requirement_id,
                        step,
                        action: "deny".to_string(),
                        unmet,
                    }]));
            }
            Err(e) => return Err(map_orchestrator_error(e)),
        };

        // Promote findings → human warnings + machine-readable findings.
        let mut findings: Vec<SequencePolicyFinding> = Vec::new();
        let mut requirement_findings: Vec<RequirementFinding> = Vec::new();
        let mut warnings: Vec<String> = Vec::new();
        for f in plan_output.sequence_findings {
            let verb = if f.action == "promote" {
                "requires approval"
            } else {
                "is denied"
            };
            findings.push(SequencePolicyFinding {
                rule_id: f.rule_id.clone(),
                later_step: f.later_step.clone(),
                action: f.action.clone(),
            });
            warnings.push(format!(
                "Sequence policy: step '{}' {} by rule '{}'",
                f.later_step, verb, f.rule_id
            ));
        }
        for f in plan_output.requirement_findings {
            let verb = if f.action == "promote" {
                "requires approval"
            } else {
                "is denied"
            };
            requirement_findings.push(RequirementFinding {
                requirement_id: f.requirement_id.clone(),
                step: f.step.clone(),
                action: f.action.clone(),
                unmet: f.unmet.clone(),
            });
            warnings.push(format!(
                "Operator requirement: step '{}' {} by requirement '{}'",
                f.step, verb, f.requirement_id
            ));
        }

        Ok(ValidationResult::new(true, warnings, vec![], None)
            .with_findings(findings)
            .with_requirement_findings(requirement_findings))
    }

    async fn check_enforcement(&self) -> Result<EnforcementStatus, EngineFacadeError> {
        let budget_status = self
            .enforcer
            .get_budget_status(GetBudgetStatusInput {
                execution_id: self.instance_id.to_string(),
                resources: None,
            })
            .await
            .map_err(map_enforcement_error)?;

        let tool_budget = budget_status
            .budgets
            .iter()
            .find(|b| b.resource == "tool_calls");
        let token_budget = budget_status
            .budgets
            .iter()
            .find(|b| b.resource == "tokens");

        Ok(EnforcementStatus::new(
            budget_status.has_exceeded_limits,
            "default".into(),
            BudgetStatus {
                tool_calls_total: tool_budget.map(|b| b.limit).unwrap_or(1000),
                tool_calls_remaining: tool_budget
                    .map(|b| b.limit.saturating_sub(b.used))
                    .unwrap_or(1000),
                tokens_total: token_budget.map(|b| b.limit).unwrap_or(100000),
                tokens_remaining: token_budget
                    .map(|b| b.limit.saturating_sub(b.used))
                    .unwrap_or(100000),
            },
            vec![],
        ))
    }

    async fn get_execution_cost(
        &self,
        execution_id: &ExecutionId,
    ) -> Result<CostBreakdown, EngineFacadeError> {
        self.repository
            .find_cost_breakdown(execution_id)
            .await?
            .ok_or_else(|| EngineFacadeError::ExecutionNotFound(*execution_id.as_uuid()))
    }

    async fn run_template(
        &self,
        template_name: &str,
        repository: Option<String>,
        author: Option<String>,
    ) -> Result<ExecutionResult, EngineFacadeError> {
        let repository = repository.or_else(|| derive_repository(&self.config.repo_root));
        let author = author.or_else(|| derive_author(&self.config.repo_root));

        let input = RunInput {
            intent: template_name.to_string(),
            config: serde_json::json!({
                "execution": {
                    "max_llm_calls": 0,
                    "max_llm_tokens": 0,
                }
            }),
            repo_root: self.config.repo_root.clone(),
            repository,
            author,
            // Identity attestation arrives with the MCP auth module (ADR-012):
            // the engine facade receives the attested claim from the auth flow.
            identity: None,
            enforcement_preset: None,
        };

        let run_output = self
            .orchestrator
            .run(input)
            .await
            .map_err(|e| EngineFacadeError::Internal(e.to_string()))?;

        let record = &run_output.record;
        let steps = task_results_to_steps(&record.task_results);

        let status = match record.status {
            rigorix_engine::orchestrator::domain::record::ExecutionStatus::Completed => {
                ExecutionStatus::Completed
            }
            rigorix_engine::orchestrator::domain::record::ExecutionStatus::Failed
            | rigorix_engine::orchestrator::domain::record::ExecutionStatus::PartialFailure => {
                ExecutionStatus::Failed
            }
            rigorix_engine::orchestrator::domain::record::ExecutionStatus::Cancelled => {
                ExecutionStatus::Failed
            }
            // A run whose declared steps produced no result has not completed (#1688). The host's
            // vocabulary has no third terminal answer, and "failed" is the direction a host must
            // read it in: a settlement is not published for work that never ran.
            rigorix_engine::orchestrator::domain::record::ExecutionStatus::NothingRan => {
                ExecutionStatus::Failed
            }
            rigorix_engine::orchestrator::domain::record::ExecutionStatus::PendingApproval => {
                ExecutionStatus::PendingApproval
            }
        };

        let result = ExecutionResult::new(
            run_output.execution_id,
            status,
            steps,
            record.duration_ms,
            None,
            format!("rigorix://audit/{}", run_output.execution_id),
        )
        // #1491: the engine's evidence verdict crosses the facade. Dropping it here
        // made a lost envelope indistinguishable from a complete one at the surface.
        .with_evidence(crate::execution_tools::domain::value::EvidenceStatus::from(
            &run_output.evidence,
        ));

        self.repository.save_execution(&result).await?;
        Ok(result)
    }

    async fn approve_execution(
        &self,
        execution_id: &ExecutionId,
        step_names: Vec<String>,
        identity: Option<crate::execution_tools::domain::value::ApprovalIdentity>,
    ) -> Result<ApprovalResult, EngineFacadeError> {
        let output = self
            .orchestrator
            .approve_execution(ApproveExecutionInput {
                execution_id: *execution_id.as_uuid(),
                step_names,
                approver_id: identity.as_ref().and_then(|i| i.approver_id.clone()),
                authority: identity.as_ref().and_then(|i| i.authority.clone()),
                token_claims_ref: identity.as_ref().and_then(|i| i.token_claims_ref.clone()),
            })
            .await
            .map_err(|e| EngineFacadeError::Internal(e.to_string()))?;

        Ok(ApprovalResult::new(
            output.execution_id,
            output.approved,
            output.not_found,
            output.still_pending,
            output.resumed,
        )
        .with_denials(
            output
                .denied_reasons
                .into_iter()
                .map(|d| crate::execution_tools::domain::value::ApprovalDenial {
                    step: d.step,
                    reason: d.reason,
                })
                .collect(),
        ))
    }

    async fn execution_state(
        &self,
        execution_id: &ExecutionId,
    ) -> Result<crate::execution_tools::domain::value::ExecutionStateInfo, EngineFacadeError> {
        let state = self
            .orchestrator
            .execution_state(*execution_id.as_uuid())
            .await
            .map_err(|e| EngineFacadeError::Internal(e.to_string()))?;

        use crate::execution_tools::domain::value::{ExecutionStateInfo, NodeExecutionStateInfo};
        let node_states = state
            .node_states
            .into_iter()
            .map(|(id, s)| {
                (
                    id,
                    NodeExecutionStateInfo {
                        node_id: id,
                        node_name: s.node_name.clone(),
                        status: s.status.as_str().to_string(),
                        last_duration_ms: s.last_duration_ms,
                        last_error: s.last_error.clone(),
                    },
                )
            })
            .collect();

        Ok(ExecutionStateInfo {
            execution_id: *execution_id.as_uuid(),
            node_states,
            completed_count: state.completed_count,
            failed_count: state.failed_count,
            skipped_count: state.skipped_count,
            total_nodes: state.total_nodes,
            paused: state.paused,
            is_complete: state.is_complete,
            total_duration_ms: state.total_duration_ms,
            started_at: state.started_at,
            completed_at: state.completed_at,
            repository: state.repository,
            author: state.author,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution_tools::domain::value::StepDefinition;
    use std::collections::HashMap;

    fn plan_with_approval_flags(approval_flags: &[bool]) -> PlanTemplate {
        let steps: Vec<StepDefinition> = approval_flags
            .iter()
            .enumerate()
            .map(|(i, flag)| {
                StepDefinition::new(
                    format!("step-{}", i),
                    "bash".into(),
                    serde_json::json!({}),
                    *flag,
                    format!("Step {}", i),
                    None,
                )
            })
            .collect();
        PlanTemplate::new(
            "approval-plan".into(),
            "test".into(),
            steps,
            None,
            HashMap::new(),
        )
        .expect("valid plan")
    }

    fn plan_with_require_identity(identity_flags: &[bool]) -> PlanTemplate {
        let steps: Vec<StepDefinition> = identity_flags
            .iter()
            .enumerate()
            .map(|(i, flag)| {
                StepDefinition::new(
                    format!("step-{}", i),
                    "bash".into(),
                    serde_json::json!({}),
                    false,
                    format!("Step {}", i),
                    None,
                )
                .with_require_identity(*flag)
            })
            .collect();
        PlanTemplate::new(
            "identity-plan".into(),
            "test".into(),
            steps,
            None,
            HashMap::new(),
        )
        .expect("valid plan")
    }

    #[test]
    fn test_plan_to_step_defs_propagates_requires_approval() {
        // Regression test: the facade previously hardcoded
        // requires_approval: false, silently dropping the plan's frozen
        // contract flag so the engine never paused for human sign-off.
        let plan = plan_with_approval_flags(&[false, true, false]);
        let defs = plan_to_step_defs(&plan);

        assert_eq!(defs.len(), 3);
        assert!(
            !defs[0].requires_approval,
            "step-0 must not require approval"
        );
        assert!(
            defs[1].requires_approval,
            "step-1 MUST propagate requires_approval"
        );
        assert!(
            !defs[2].requires_approval,
            "step-2 must not require approval"
        );
    }

    #[test]
    fn test_plan_to_step_defs_propagates_require_identity() {
        let plan = plan_with_require_identity(&[false, true]);
        let defs = plan_to_step_defs(&plan);
        assert!(
            !defs[0].require_identity,
            "step-0 must NOT require identity"
        );
        assert!(
            defs[1].require_identity,
            "step-1 MUST propagate require_identity"
        );
    }

    // ── sequence-policy AC#8: rigorix_validate_plan structured findings ────
    // The facade delegates to the orchestrator's plan_from_template (R2
    // gate). These tests drive EngineFacadeImpl.validate_plan end-to-end
    // against a stub orchestrator that reproduces the engine's two gate
    // outcomes (promote findings / deny refusal) and assert the MCP surface
    // translation: promote → valid + warning + machine finding; deny →
    // invalid + structured deny finding (never a silent pass).

    use rigorix_engine::orchestrator::application::dto::SequencePolicyFinding as EngineFinding;

    /// Orchestrator double whose `plan_from_template` reproduces the R2 gate
    /// outcomes of a real `OrchestratorServiceImpl` (which is not reachable
    /// from this crate — its service mocks are engine-internal).
    struct PlanStubOrchestrator {
        bus: rigorix_engine::event_system::application::event_bus_service_impl::EventBusServiceImpl,
        outcome: PlanOutcome,
    }

    enum PlanOutcome {
        Promote(Vec<EngineFinding>),
        Denied { later_step: String, rule_id: String },
    }

    impl PlanStubOrchestrator {
        fn promote(findings: Vec<EngineFinding>) -> Arc<dyn OrchestratorService> {
            let bus: rigorix_engine::event_system::application::event_bus_service_impl::EventBusServiceImpl =
                rigorix_engine::event_system::application::event_bus_service_impl::EventBusServiceImpl::default();
            Arc::new(Self {
                bus,
                outcome: PlanOutcome::Promote(findings),
            })
        }

        fn denied(later_step: &str, rule_id: &str) -> Arc<dyn OrchestratorService> {
            let bus: rigorix_engine::event_system::application::event_bus_service_impl::EventBusServiceImpl =
                rigorix_engine::event_system::application::event_bus_service_impl::EventBusServiceImpl::default();
            Arc::new(Self {
                bus,
                outcome: PlanOutcome::Denied {
                    later_step: later_step.to_string(),
                    rule_id: rule_id.to_string(),
                },
            })
        }
    }

    #[async_trait]
    impl OrchestratorService for PlanStubOrchestrator {
        async fn run(
            &self,
            _: rigorix_engine::orchestrator::application::dto::RunInput,
        ) -> Result<rigorix_engine::orchestrator::application::dto::RunOutput, OrchestratorError>
        {
            unimplemented!("validate_plan only exercises plan_from_template")
        }
        async fn plan_only(
            &self,
            _: rigorix_engine::orchestrator::application::dto::PlanOnlyInput,
        ) -> Result<rigorix_engine::orchestrator::application::dto::PlanOnlyOutput, OrchestratorError>
        {
            unimplemented!("validate_plan only exercises plan_from_template")
        }
        async fn cancel(
            &self,
            _: rigorix_engine::orchestrator::application::dto::CancelInput,
        ) -> Result<rigorix_engine::orchestrator::application::dto::CancelOutput, OrchestratorError>
        {
            unimplemented!("validate_plan only exercises plan_from_template")
        }
        async fn status(
            &self,
        ) -> Result<rigorix_engine::orchestrator::application::dto::StatusOutput, OrchestratorError>
        {
            unimplemented!("validate_plan only exercises plan_from_template")
        }
        async fn run_from_template(
            &self,
            _: rigorix_engine::orchestrator::application::dto::RunFromTemplateInput,
        ) -> Result<rigorix_engine::orchestrator::application::dto::RunOutput, OrchestratorError>
        {
            unimplemented!("validate_plan only exercises plan_from_template")
        }
        async fn plan_from_template(
            &self,
            _: rigorix_engine::orchestrator::application::dto::PlanFromTemplateInput,
        ) -> Result<rigorix_engine::orchestrator::application::dto::PlanOnlyOutput, OrchestratorError>
        {
            match &self.outcome {
                PlanOutcome::Promote(findings) => Ok(
                    rigorix_engine::orchestrator::application::dto::PlanOnlyOutput {
                        plan: serde_json::json!({}),
                        graph: serde_json::json!({}),
                        sequence_findings: findings.clone(),
                        requirement_findings: Vec::new(),
                    },
                ),
                PlanOutcome::Denied {
                    later_step,
                    rule_id,
                } => Err(OrchestratorError::SequencePolicyDenied {
                    later_step: later_step.clone(),
                    rule_id: rule_id.clone(),
                }),
            }
        }
        fn event_bus(&self) -> &dyn rigorix_engine::event_system::application::EventBusService {
            &self.bus
        }
        async fn approve_execution(
            &self,
            _: rigorix_engine::orchestrator::application::dto::ApproveExecutionInput,
        ) -> Result<
            rigorix_engine::orchestrator::application::dto::ApproveExecutionOutput,
            OrchestratorError,
        > {
            unimplemented!("validate_plan only exercises plan_from_template")
        }
        async fn execution_state(
            &self,
            _: Uuid,
        ) -> Result<
            rigorix_engine::execution_engine::application::dto::GetExecutionStateOutput,
            OrchestratorError,
        > {
            unimplemented!("validate_plan only exercises plan_from_template")
        }
    }

    /// Enforcer double — `validate_plan` never consults enforcement.
    struct PlanStubEnforcer;
    #[async_trait]
    impl rigorix_engine::enforcement::application::ExecutionEnforcer for PlanStubEnforcer {
        async fn evaluate_tool_call(
            &self,
            _: rigorix_engine::enforcement::application::dto::EvaluateToolCallInput,
        ) -> Result<
            rigorix_engine::enforcement::application::dto::EvaluateToolCallOutput,
            rigorix_engine::enforcement::domain::EnforcementError,
        > {
            unimplemented!()
        }
        async fn track_resource_usage(
            &self,
            _: rigorix_engine::enforcement::application::dto::TrackResourceUsageInput,
        ) -> Result<
            rigorix_engine::enforcement::application::dto::TrackResourceUsageOutput,
            rigorix_engine::enforcement::domain::EnforcementError,
        > {
            unimplemented!()
        }
        async fn get_budget_status(
            &self,
            _: rigorix_engine::enforcement::application::dto::GetBudgetStatusInput,
        ) -> Result<
            rigorix_engine::enforcement::application::dto::GetBudgetStatusOutput,
            rigorix_engine::enforcement::domain::EnforcementError,
        > {
            unimplemented!()
        }
        async fn check_execution_limits(
            &self,
            _: rigorix_engine::enforcement::application::dto::CheckExecutionLimitsInput,
        ) -> Result<
            rigorix_engine::enforcement::application::dto::CheckExecutionLimitsOutput,
            rigorix_engine::enforcement::domain::EnforcementError,
        > {
            unimplemented!()
        }
        async fn reload_config(
            &self,
        ) -> Result<
            rigorix_engine::enforcement::application::dto::ReloadConfigOutput,
            rigorix_engine::enforcement::domain::EnforcementError,
        > {
            unimplemented!()
        }
        fn has_active_warnings(&self) -> bool {
            false
        }
        fn active_warnings(
            &self,
        ) -> Vec<rigorix_engine::enforcement::application::dto::ActiveWarning> {
            Vec::new()
        }
    }

    fn validate_facade(orchestrator: Arc<dyn OrchestratorService>) -> EngineFacadeImpl {
        use crate::execution_tools::infrastructure::in_memory_repository::InMemoryExecutionRepository;
        EngineFacadeImpl::new(
            orchestrator,
            Arc::new(PlanStubEnforcer),
            Arc::new(InMemoryExecutionRepository::new()),
            EngineFacadeConfig::default(),
        )
    }

    /// AC#8 — promote: validate_plan returns valid=true, a human warning and
    /// a structured machine-readable finding BEFORE any run.
    #[tokio::test]
    async fn test_validate_plan_reports_promote_sequence_finding() {
        let finding = EngineFinding {
            rule_id: "registration-remove-then-reassign".into(),
            later_step: "registration_add".into(),
            action: "promote".into(),
        };
        let facade = validate_facade(PlanStubOrchestrator::promote(vec![finding]));

        let result = facade
            .validate_plan(plan_with_approval_flags(&[false, false]), None, None)
            .await;
        let validation = result.expect("promote plan validates");
        assert!(validation.is_valid());
        assert!(
            validation
                .warnings()
                .iter()
                .any(|w| { w.contains("registration_add") && w.contains("requires approval") }),
            "human-readable promotion warning: {:?}",
            validation.warnings()
        );
        assert_eq!(validation.findings().len(), 1);
        assert_eq!(
            validation.findings()[0].rule_id,
            "registration-remove-then-reassign"
        );
        assert_eq!(validation.findings()[0].later_step, "registration_add");
        assert_eq!(validation.findings()[0].action, "promote");
    }

    /// AC#8 — deny: validate_plan on a forbidden composition returns an
    /// INVALID result with a structured deny finding — the run is refused
    /// before anything executes, surfaced as data not as a raw error.
    #[tokio::test]
    async fn test_validate_plan_denied_sequence_is_invalid_with_finding() {
        let facade = validate_facade(PlanStubOrchestrator::denied(
            "registration_add",
            "registration-remove-then-reassign",
        ));

        let result = facade
            .validate_plan(plan_with_approval_flags(&[false, false]), None, None)
            .await;
        let validation = result.expect("deny surfaces as structured invalid result");
        assert!(!validation.is_valid(), "denied plan must not validate");
        assert!(
            validation
                .errors()
                .iter()
                .any(|e| e.contains("Sequence policy denied")),
            "structured error: {:?}",
            validation.errors()
        );
        assert_eq!(validation.findings().len(), 1);
        assert_eq!(
            validation.findings()[0].rule_id,
            "registration-remove-then-reassign"
        );
        assert_eq!(validation.findings()[0].later_step, "registration_add");
        assert_eq!(validation.findings()[0].action, "deny");
    }
}
