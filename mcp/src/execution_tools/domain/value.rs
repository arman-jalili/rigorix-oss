//! Value objects for the Execution Tools bounded context.
//!
//! @canonical .pi/architecture/modules/execution-tools.md#value-objects
//! Implements: Contract Freeze — PlanTemplate, StepDefinition, ExecutionResult,
//! ValidationResult, EnforcementStatus, CostBreakdown, BudgetStatus, CircuitBreakerStatus
//!
//! Value objects are immutable, interchangeable, and defined by their attributes,
//! not identity. They carry validation in their constructors and are serializable
//! for API transmission.
//!
//! # Contract (Frozen)
//!
//! - All value objects are immutable (no pub fields, no setters)
//! - All value objects implement PartialEq + Eq + Hash based on ALL fields
//! - Constructors validate invariants — return Result<_, Error> on failure
//! - All types derive Serialize + Deserialize for JSON transmission
//! - No behavior beyond field accessors and validation

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// PlanTemplate — structured plan for execution
// ---------------------------------------------------------------------------

/// A structured plan with steps, constraints, and metadata.
///
/// Shared between execution and template contexts. Represents a plan that
/// can be executed, validated, or checked against enforcement policies.
///
/// # Contract (Frozen)
///
/// - Must have at least one step
/// - Step order is significant (DAG execution order)
/// - Constraints are optional enforcement boundaries
/// - Metadata is opaque key-value storage for extensibility
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanTemplate {
    /// Name identifying the plan.
    name: String,

    /// Human-readable description of the plan's purpose.
    description: String,

    /// Ordered list of steps to execute.
    steps: Vec<StepDefinition>,

    /// Optional enforcement constraints.
    #[serde(default)]
    constraints: Option<Constraints>,

    /// Extensible metadata (e.g., source, session context).
    #[serde(default)]
    metadata: HashMap<String, String>,
}

impl PlanTemplate {
    /// Create a new PlanTemplate with validation.
    ///
    /// # Errors
    /// Returns `PlanTemplateError::EmptySteps` if `steps` is empty.
    pub fn new(
        name: String,
        description: String,
        steps: Vec<StepDefinition>,
        constraints: Option<Constraints>,
        metadata: HashMap<String, String>,
    ) -> Result<Self, PlanTemplateError> {
        if steps.is_empty() {
            return Err(PlanTemplateError::EmptySteps);
        }
        Ok(Self {
            name,
            description,
            steps,
            constraints,
            metadata,
        })
    }

    /// Create a PlanTemplate from a JSON value.
    ///
    /// Deserializes and validates the plan in one step.
    pub fn from_json(value: serde_json::Value) -> Result<Self, PlanTemplateError> {
        let template: Self = serde_json::from_value(value)
            .map_err(|e| PlanTemplateError::DeserializationFailed(e.to_string()))?;
        if template.steps.is_empty() {
            return Err(PlanTemplateError::EmptySteps);
        }
        // #1656: the constraints are enforced **here**, at the one door both routes parse a plan
        // through, so `valid: true` from `rigorix_validate_plan` and a dispatch that ignores the
        // constraints cannot both be true.
        if let Some(constraints) = template.constraints.as_ref() {
            if let Some(declared) = constraints.max_tool_calls
                && declared < template.steps.len() as u64
            {
                return Err(PlanTemplateError::TooManyToolCalls {
                    declared,
                    calls: template.steps.len() as u64,
                });
            }
            for step in &template.steps {
                if constraints
                    .blocked_tools
                    .iter()
                    .any(|tool| tool == step.tool())
                {
                    return Err(PlanTemplateError::BlockedTool {
                        tool: step.tool().to_string(),
                        step: step.name().to_string(),
                    });
                }
            }
        }
        Ok(template)
    }

    /// Plan name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Plan description.
    pub fn description(&self) -> &str {
        &self.description
    }

    /// Ordered list of steps.
    pub fn steps(&self) -> &[StepDefinition] {
        &self.steps
    }

    /// Optional enforcement constraints.
    pub fn constraints(&self) -> Option<&Constraints> {
        self.constraints.as_ref()
    }

    /// Extensible metadata.
    pub fn metadata(&self) -> &HashMap<String, String> {
        &self.metadata
    }
}

// ---------------------------------------------------------------------------
// StepDefinition — a single step in a plan
// ---------------------------------------------------------------------------

/// A single step in a plan: which tool to call, with what parameters,
/// and whether human approval is required.
///
/// # Contract (Frozen)
///
/// - Tool name must match a registered MCP tool
/// - Parameters are opaque JSON — validated by the target tool
/// - If `requires_approval` is true, execution pauses for human sign-off
/// - Optional timeout overrides the default step timeout
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepDefinition {
    /// Step name (unique within the plan).
    name: String,

    /// MCP tool name to invoke.
    tool: String,

    /// Tool-specific parameters as a JSON object.
    parameters: serde_json::Value,

    /// Whether human approval is required before execution.
    ///
    /// #1657: the advertised schema lists this as optional, and the deserializer required it — a
    /// schema-conformant client got `missing field` errors one per round trip. The default is `false`
    /// because that is what the schema says; a caller that wants approval asks for it, and an
    /// operator template that declares it is unaffected.
    #[serde(default)]
    requires_approval: bool,

    /// L1 identity gate (F-20260907-05): step refuses to run without an
    /// attested caller identity (engine `require_identity` semantics).
    /// Additive — absent in older plans defaults to false.
    #[serde(default)]
    require_identity: bool,

    /// Human-readable description of the step's purpose.
    ///
    /// #1657: optional in the advertised schema, required by the deserializer. Optional here, so the
    /// document a client builds from the schema is the document this accepts.
    #[serde(default)]
    description: String,

    /// Optional timeout in seconds for this step.
    #[serde(default)]
    timeout_secs: Option<u64>,

    /// Whether to run scored evaluation on this step's output.
    #[serde(default)]
    evaluate_score: bool,
}

impl StepDefinition {
    /// Create a new StepDefinition.
    pub fn new(
        name: String,
        tool: String,
        parameters: serde_json::Value,
        requires_approval: bool,
        description: String,
        timeout_secs: Option<u64>,
    ) -> Self {
        Self {
            name,
            tool,
            parameters,
            requires_approval,
            description,
            timeout_secs,
            require_identity: false,
            evaluate_score: false,
        }
    }

    /// Step name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// MCP tool name.
    pub fn tool(&self) -> &str {
        &self.tool
    }

    /// Tool-specific parameters.
    pub fn parameters(&self) -> &serde_json::Value {
        &self.parameters
    }

    /// Whether human approval is required.
    pub fn requires_approval(&self) -> bool {
        self.requires_approval
    }

    /// Whether this step requires an attested caller identity.
    pub fn require_identity(&self) -> bool {
        self.require_identity
    }

    /// Mark this step as requiring an attested caller identity
    /// (L1 identity gate, F-20260907-05).
    pub fn with_require_identity(mut self, val: bool) -> Self {
        self.require_identity = val;
        self
    }

    /// Step description.
    pub fn description(&self) -> &str {
        &self.description
    }

    /// Optional timeout in seconds.
    pub fn timeout_secs(&self) -> Option<u64> {
        self.timeout_secs
    }

    /// Whether to run scored evaluation on this step's output.
    pub fn evaluate_score(&self) -> bool {
        self.evaluate_score
    }

    /// Set whether to run scored evaluation.
    pub fn set_evaluate_score(&mut self, val: bool) {
        self.evaluate_score = val;
    }
}

// ---------------------------------------------------------------------------
// Constraints — enforcement boundaries for plan execution
// ---------------------------------------------------------------------------

/// Enforcement constraints for plan execution.
///
/// Optional boundaries that the plan must not exceed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Constraints {
    /// Maximum number of tool calls allowed.
    pub max_tool_calls: Option<u64>,

    /// Maximum total tokens allowed.
    pub max_tokens: Option<u64>,

    /// Maximum execution time in seconds.
    pub max_duration_secs: Option<u64>,

    /// List of disallowed tools.
    ///
    /// #1657: the advertised schema does not list this as required, and the deserializer did — the
    /// second and third `missing field` a schema-conformant client hit. Defaulting to empty is also
    /// the honest reading: a constraint document that says nothing blocks nothing.
    #[serde(default)]
    pub blocked_tools: Vec<String>,

    /// Additional constraint key-value pairs.
    #[serde(default)]
    pub extensions: HashMap<String, String>,
}

// ---------------------------------------------------------------------------
// ExecutionResult — result of plan execution
// ---------------------------------------------------------------------------

/// Result returned by `rigorix_execute`.
///
/// Contains the execution outcome, per-step results, duration, token usage,
/// and link to the audit trail.
///
/// # Contract (Frozen)
///
/// - `execution_id` is always present (generated by rigorix-engine)
/// - `status` reflects the final execution state
/// - `steps` mirrors plan step order with per-step outcomes
/// - `audit_uri` links to the persistent audit record
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecutionResult {
    /// Unique execution identifier.
    execution_id: Uuid,

    /// Overall execution status.
    status: ExecutionStatus,

    /// Per-step results in plan order.
    steps: Vec<StepResult>,

    /// Total execution duration in milliseconds.
    duration_ms: u64,

    /// Optional token usage count.
    #[serde(default)]
    tokens_used: Option<u64>,

    /// URI to the persistent audit record.
    #[serde(default)]
    audit_uri: String,

    /// Whether this run's audit evidence reached anywhere (#1491).
    ///
    /// The engine computes it (#1480) and this response used to drop it, so a run
    /// whose envelope was rejected looked exactly like a fully evidenced one. The
    /// field is always present: `not_requested` is a fact about the run, and an
    /// absent field is indistinguishable from a client that does not know it.
    #[serde(default)]
    evidence: EvidenceStatus,

    /// The digest of the receipt the run was admitted under (#1527).
    ///
    /// Absent when the caller declared no receipt, which is every run today — an absent field reads
    /// as "nothing was declared" rather than as a digest nobody can check. Present, it is the digest
    /// the engine's `verify` computed and the same string the audit envelope carries, so a client can
    /// correlate the answer it got with the record the engine kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    receipt_digest: Option<String>,

    /// The digest of the signed attestation sealed for this run (#1570).
    ///
    /// The difference between a sealed record and an unobserved one: a client that cannot see this
    /// field cannot tell a run whose observation was written from one where it was not, and the
    /// record is in a directory the client does not read. `None` means no receipt was declared, no
    /// signing key was wired, or the store refused — the engine logs which, and this field does not
    /// guess.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attestation_digest: Option<String>,

    /// Which of the three "no digest" states this response is in (#1630).
    ///
    /// `not_declared` (no receipt was sent), `sealed` (a receipt was accepted and its observation read
    /// back), or `not_sealed` (a receipt was accepted and no attestation digest came back — no signing
    /// key, or a store that refused). The three call for different actions, so they are three values
    /// rather than one absent field.
    #[serde(default = "default_receipt_state")]
    receipt_state: String,

    /// Why the run is `not_sealed`, in the engine's own vocabulary (#1675).
    ///
    /// `receipt_state` says *that* no observation came back; until this field existed the reason — no
    /// signing key, sealing switched off, or a store that refused — was written to the engine's log
    /// and nowhere the client could read. A client that saw `not_sealed` had to guess, and the guess
    /// it needed was the one the response did not support.
    ///
    /// Absent unless the engine reported a cause, so a sealed run's response is byte-identical to
    /// what it was before this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seal_cause: Option<rigorix_engine::receipt::SealFailure>,
}

/// The state of a response built before this field existed: no receipt was declared.
fn default_receipt_state() -> String {
    crate::execution_tools::domain::receipt_input::ReceiptState::NotDeclared
        .as_str()
        .to_string()
}

impl ExecutionResult {
    /// Create a new ExecutionResult.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        execution_id: Uuid,
        status: ExecutionStatus,
        steps: Vec<StepResult>,
        duration_ms: u64,
        tokens_used: Option<u64>,
        audit_uri: String,
    ) -> Self {
        Self {
            execution_id,
            status,
            steps,
            duration_ms,
            tokens_used,
            audit_uri,
            evidence: EvidenceStatus::NotRequested,
            receipt_digest: None,
            attestation_digest: None,
            receipt_state: default_receipt_state(),
            seal_cause: None,
        }
    }

    /// Execution ID.
    pub fn execution_id(&self) -> &Uuid {
        &self.execution_id
    }

    /// Overall execution status.
    pub fn status(&self) -> &ExecutionStatus {
        &self.status
    }

    /// Per-step results.
    pub fn steps(&self) -> &[StepResult] {
        &self.steps
    }

    /// Duration in milliseconds.
    pub fn duration_ms(&self) -> u64 {
        self.duration_ms
    }

    /// Optional token usage.
    pub fn tokens_used(&self) -> Option<u64> {
        self.tokens_used
    }

    /// Audit record URI.
    pub fn audit_uri(&self) -> &str {
        &self.audit_uri
    }

    /// Record the receipt the run was admitted under (#1527).
    #[must_use]
    pub fn with_receipt_digest(mut self, receipt_digest: Option<String>) -> Self {
        self.receipt_digest = receipt_digest;
        self
    }

    /// The digest of the receipt the run was admitted under, when it declared one.
    #[must_use]
    pub fn receipt_digest(&self) -> Option<&str> {
        self.receipt_digest.as_deref()
    }

    /// Record which "no digest" state the run is in (#1630).
    #[must_use]
    pub fn with_receipt_state(
        mut self,
        state: crate::execution_tools::domain::receipt_input::ReceiptState,
    ) -> Self {
        self.receipt_state = state.as_str().to_string();
        self
    }

    /// Which "no digest" state the run is in, as the wire spelling.
    #[must_use]
    pub fn receipt_state(&self) -> &str {
        &self.receipt_state
    }

    /// Record why the run was not sealed, in the engine's own vocabulary (#1675).
    #[must_use]
    pub fn with_seal_cause(mut self, cause: Option<&rigorix_engine::receipt::SealFailure>) -> Self {
        self.seal_cause = cause.cloned();
        self
    }

    /// Why the run is `not_sealed`: the cause's own token and sentence, or `None` when it was sealed.
    #[must_use]
    pub fn seal_cause(&self) -> Option<&rigorix_engine::receipt::SealFailure> {
        self.seal_cause.as_ref()
    }

    /// Record the attestation sealed for this run (#1570).
    #[must_use]
    pub fn with_attestation_digest(mut self, attestation_digest: Option<String>) -> Self {
        self.attestation_digest = attestation_digest;
        self
    }

    /// The digest of the attestation sealed for this run, when one was sealed.
    #[must_use]
    pub fn attestation_digest(&self) -> Option<&str> {
        self.attestation_digest.as_deref()
    }

    /// Record whether the run's evidence is complete (#1491).
    pub fn with_evidence(mut self, evidence: EvidenceStatus) -> Self {
        self.evidence = evidence;
        self
    }

    /// Whether the run's evidence is complete.
    pub fn evidence(&self) -> &EvidenceStatus {
        &self.evidence
    }
}

/// Whether a run's audit evidence is complete, as the MCP client sees it (#1491).
///
/// Serialised as `{ "status": "degraded", "reason": "…", "undelivered": 2 }` — the
/// reason and the count exist only for the degraded variant, so a client cannot
/// read a meaningless zero for a complete run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum EvidenceStatus {
    /// Audit was disabled or unavailable for this run — not the same as complete.
    #[default]
    NotRequested,

    /// Built, signed, saved and delivered (or durably queued).
    Complete,

    /// At least one step of the evidence path did not succeed.
    Degraded {
        /// Which step failed, in the operator's words.
        reason: String,
        /// Envelopes that reached neither the backend nor a durable queue.
        undelivered: u32,
    },
}

impl From<&rigorix_engine::orchestrator::application::dto::EvidenceStatus> for EvidenceStatus {
    fn from(engine: &rigorix_engine::orchestrator::application::dto::EvidenceStatus) -> Self {
        use rigorix_engine::orchestrator::application::dto::EvidenceStatus as Engine;
        match engine {
            Engine::NotRequested => EvidenceStatus::NotRequested,
            Engine::Complete => EvidenceStatus::Complete,
            Engine::Degraded {
                reason,
                undelivered,
            } => EvidenceStatus::Degraded {
                reason: reason.clone(),
                undelivered: *undelivered,
            },
        }
    }
}

// ---------------------------------------------------------------------------
// ExecutionStatus — execution state machine
// ---------------------------------------------------------------------------

/// Overall execution status for a plan.
///
/// Mirrors the aggregate state transitions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExecutionStatus {
    /// All steps completed successfully.
    Completed,
    /// A step failed with no retry possible.
    Failed,
    /// Some steps failed but partial results are available.
    PartialFailed,
    /// Execution timed out or was cancelled.
    Cancelled,
    /// Execution was blocked by enforcement (budget exceeded).
    EnforcementBlocked,
    /// Execution paused awaiting human sign-off on one or more steps that
    /// declared `requires_approval: true`. Resumable via
    /// `rigorix_approve_execution`.
    PendingApproval,
}

// ---------------------------------------------------------------------------
// StepResult — outcome of a single step
// ---------------------------------------------------------------------------

/// Result of a single step execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepResult {
    /// Step name (matches StepDefinition.name).
    step_name: String,

    /// Whether the step succeeded.
    success: bool,

    /// Optional error message if step failed.
    #[serde(default)]
    error: Option<String>,

    /// Step output data (tool-specific).
    #[serde(default)]
    output: serde_json::Value,

    /// Duration of this step in milliseconds.
    #[serde(default)]
    duration_ms: u64,
}

impl StepResult {
    /// Create a new StepResult.
    pub fn new(
        step_name: String,
        success: bool,
        error: Option<String>,
        output: serde_json::Value,
        duration_ms: u64,
    ) -> Self {
        Self {
            step_name,
            success,
            error,
            output,
            duration_ms,
        }
    }

    /// Step name.
    pub fn step_name(&self) -> &str {
        &self.step_name
    }

    /// Whether the step succeeded.
    pub fn is_success(&self) -> bool {
        self.success
    }

    /// Optional error message.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Step output.
    pub fn output(&self) -> &serde_json::Value {
        &self.output
    }

    /// Duration in milliseconds.
    pub fn duration_ms(&self) -> u64 {
        self.duration_ms
    }
}

// ---------------------------------------------------------------------------
// ValidationResult — result of plan validation
// ---------------------------------------------------------------------------

/// Result returned by `rigorix_validate_plan`.
///
/// Indicates whether the plan is valid against enforcement policies,
/// with warnings, errors, and optional cost estimates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidationResult {
    /// Whether the plan is valid.
    valid: bool,

    /// Warning messages (non-blocking issues).
    warnings: Vec<String>,

    /// Error messages (blocking issues).
    errors: Vec<String>,

    /// Optional estimated cost of execution.
    #[serde(default)]
    estimated_cost: Option<CostEstimate>,

    /// Structured sequence-policy findings from R2 plan-time evaluation
    /// (module sequence-policy AC#8): matched rules and the action applied
    /// to their later step, surfaced by `rigorix_validate_plan` BEFORE a run.
    #[serde(default)]
    findings: Vec<SequencePolicyFinding>,

    /// Structured R9 operator-controlled step-requirement findings (ADR-015):
    /// matched `[[requirements]]` obligations and the action applied. Pointer
    /// NAMES only — parameter values are never surfaced.
    #[serde(default)]
    requirement_findings: Vec<RequirementFinding>,
}

/// One structured sequence-policy finding (R2 plan-time evaluation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SequencePolicyFinding {
    /// Stable id of the rule that matched.
    pub rule_id: String,
    /// Name of the later matched step the rule gates.
    pub later_step: String,
    /// Action applied to the later step: `"promote"` or `"deny"`.
    pub action: String,
}

/// One structured R9 step-requirement finding (ADR-015).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequirementFinding {
    /// Stable id of the requirement that fired.
    pub requirement_id: String,
    /// Name of the matched step that failed the requirement.
    pub step: String,
    /// Action applied: `"deny"` (plan refused) or `"promote"`.
    pub action: String,
    /// Unmet obligation names — pointer names and/or `"identity"` (never
    /// parameter values).
    pub unmet: Vec<String>,
}

impl ValidationResult {
    /// Create a new ValidationResult.
    pub fn new(
        valid: bool,
        warnings: Vec<String>,
        errors: Vec<String>,
        estimated_cost: Option<CostEstimate>,
    ) -> Self {
        Self {
            valid,
            warnings,
            errors,
            estimated_cost,
            findings: Vec::new(),
            requirement_findings: Vec::new(),
        }
    }

    /// Attach structured R9 step-requirement findings.
    pub fn with_requirement_findings(mut self, findings: Vec<RequirementFinding>) -> Self {
        self.requirement_findings = findings;
        self
    }

    /// Structured R9 step-requirement findings.
    pub fn requirement_findings(&self) -> &[RequirementFinding] {
        &self.requirement_findings
    }

    /// Attach structured sequence-policy findings.
    pub fn with_findings(mut self, findings: Vec<SequencePolicyFinding>) -> Self {
        self.findings = findings;
        self
    }

    /// Whether the plan is valid.
    pub fn is_valid(&self) -> bool {
        self.valid
    }

    /// Warning messages.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Error messages.
    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    /// Optional cost estimate.
    pub fn estimated_cost(&self) -> Option<&CostEstimate> {
        self.estimated_cost.as_ref()
    }

    /// Structured sequence-policy findings.
    pub fn findings(&self) -> &[SequencePolicyFinding] {
        &self.findings
    }
}

// ---------------------------------------------------------------------------
// CostEstimate — estimated cost of plan execution
// ---------------------------------------------------------------------------

/// Estimated cost for executing a plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostEstimate {
    /// Estimated token count.
    pub estimated_tokens: u64,

    /// Estimated tool calls.
    pub estimated_tool_calls: u64,

    /// Optional monetary estimate (in micro-units).
    pub estimated_cost_micro: Option<u64>,
}

// ---------------------------------------------------------------------------
// EnforcementStatus — current enforcement state
// ---------------------------------------------------------------------------

/// Result returned by `rigorix_check_enforcement`.
///
/// Contains the current enforcement status: whether enforcement is active,
/// which preset is applied, remaining budget, and circuit breaker states.
///
/// # Contract (Frozen)
///
/// - `active` reflects whether any enforcement policy is currently applied
/// - `preset` is the active enforcement preset name
/// - `budget` contains remaining call/token counts
/// - `circuit_breakers` lists any active circuit breaker states
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnforcementStatus {
    /// Whether enforcement is currently active.
    active: bool,

    /// Name of the active enforcement preset.
    preset: String,

    /// Current budget status.
    budget: BudgetStatus,

    /// Active circuit breaker states.
    circuit_breakers: Vec<CircuitBreakerStatus>,
}

impl EnforcementStatus {
    /// Create a new EnforcementStatus.
    pub fn new(
        active: bool,
        preset: String,
        budget: BudgetStatus,
        circuit_breakers: Vec<CircuitBreakerStatus>,
    ) -> Self {
        Self {
            active,
            preset,
            budget,
            circuit_breakers,
        }
    }

    /// Whether enforcement is active.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Active preset name.
    pub fn preset(&self) -> &str {
        &self.preset
    }

    /// Current budget status.
    pub fn budget(&self) -> &BudgetStatus {
        &self.budget
    }

    /// Active circuit breaker states.
    pub fn circuit_breakers(&self) -> &[CircuitBreakerStatus] {
        &self.circuit_breakers
    }
}

// ---------------------------------------------------------------------------
// BudgetStatus — remaining budget information
// ---------------------------------------------------------------------------

/// Remaining budget for tool calls and tokens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BudgetStatus {
    /// Total tool call limit.
    pub tool_calls_total: u64,

    /// Remaining tool calls.
    pub tool_calls_remaining: u64,

    /// Total token limit.
    pub tokens_total: u64,

    /// Remaining tokens.
    pub tokens_remaining: u64,
}

// ---------------------------------------------------------------------------
// CircuitBreakerStatus — state of a single circuit breaker
// ---------------------------------------------------------------------------

/// State of one enforcement circuit breaker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CircuitBreakerStatus {
    /// Circuit breaker name (e.g., "rate_limit", "budget_threshold").
    pub name: String,

    /// Whether the circuit breaker is currently tripped (open).
    pub is_tripped: bool,

    /// Human-readable description of the breaker state.
    pub description: String,
}

// ---------------------------------------------------------------------------
// CostBreakdown — detailed cost breakdown
// ---------------------------------------------------------------------------

/// Detailed cost breakdown for an execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostBreakdown {
    /// Execution identifier.
    execution_id: Uuid,

    /// Token usage breakdown per step.
    step_costs: Vec<StepCost>,

    /// Total token count consumed.
    total_tokens: u64,

    /// Total tool calls made.
    total_tool_calls: u64,

    /// Optional total monetary cost (in micro-units).
    total_cost_micro: Option<u64>,
}

impl CostBreakdown {
    /// Create a new CostBreakdown.
    pub fn new(
        execution_id: Uuid,
        step_costs: Vec<StepCost>,
        total_tokens: u64,
        total_tool_calls: u64,
        total_cost_micro: Option<u64>,
    ) -> Self {
        Self {
            execution_id,
            step_costs,
            total_tokens,
            total_tool_calls,
            total_cost_micro,
        }
    }

    /// Execution ID.
    pub fn execution_id(&self) -> &Uuid {
        &self.execution_id
    }

    /// Per-step costs.
    pub fn step_costs(&self) -> &[StepCost] {
        &self.step_costs
    }

    /// Total tokens.
    pub fn total_tokens(&self) -> u64 {
        self.total_tokens
    }

    /// Total tool calls.
    pub fn total_tool_calls(&self) -> u64 {
        self.total_tool_calls
    }

    /// Optional total cost.
    pub fn total_cost_micro(&self) -> Option<u64> {
        self.total_cost_micro
    }
}

// ---------------------------------------------------------------------------
// StepCost — cost for a single step
// ---------------------------------------------------------------------------

/// Cost breakdown for one step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepCost {
    /// Step name.
    pub step_name: String,

    /// Tokens consumed by this step.
    pub tokens: u64,

    /// Tool calls made in this step.
    pub tool_calls: u64,

    /// Optional monetary cost (in micro-units).
    pub cost_micro: Option<u64>,
}

// ---------------------------------------------------------------------------
// ApprovalResult — outcome of a human sign-off on a paused execution
// ---------------------------------------------------------------------------

/// ADR-011 captured identity for an approval (R3).
///
/// With the approval binding enabled the approving identity is a required
/// captured fact — the engine denies an approval that carries none.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ApprovalIdentity {
    /// Human identity subject approving (see identity module).
    pub approver_id: Option<String>,
    /// Role / policy id (captured fact, not a judgment).
    pub authority: Option<String>,
    /// IdP token/claims presented at approval (credential-substitution check).
    pub token_claims_ref: Option<String>,
}

/// Result of approving steps of an execution paused for human sign-off.
///
/// Returned by `rigorix_approve_execution`. Indicates which steps were
/// approved, which were unknown, which remain pending, and whether the
/// paused execution resumed.
/// Why one requested step was refused (#1235).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalDenial {
    /// Step name the refusal applies to.
    pub step: String,
    /// What is missing, and how to fix it.
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApprovalResult {
    /// Execution ID the approval applied to.
    execution_id: Uuid,

    /// Step names granted approval.
    approved_steps: Vec<String>,

    /// Step names not found in this execution.
    not_found: Vec<String>,

    /// Step names still awaiting approval after this call.
    still_pending: Vec<String>,

    /// Whether the paused execution resumed after approval.
    resumed: bool,

    /// Refusals with a diagnosis, one per step (#1235).
    #[serde(default)]
    denied: Vec<ApprovalDenial>,
}

impl ApprovalResult {
    /// Create a new ApprovalResult.
    pub fn new(
        execution_id: Uuid,
        approved_steps: Vec<String>,
        not_found: Vec<String>,
        still_pending: Vec<String>,
        resumed: bool,
    ) -> Self {
        Self {
            execution_id,
            approved_steps,
            not_found,
            still_pending,
            resumed,
            denied: Vec::new(),
        }
    }

    /// Attach the refusal diagnoses from the engine approve call.
    pub fn with_denials(mut self, denied: Vec<ApprovalDenial>) -> Self {
        self.denied = denied;
        self
    }

    /// Execution ID the approval applied to.
    pub fn execution_id(&self) -> &Uuid {
        &self.execution_id
    }

    /// Step names granted approval.
    pub fn approved_steps(&self) -> &[String] {
        &self.approved_steps
    }

    /// Step names not found in this execution.
    pub fn not_found(&self) -> &[String] {
        &self.not_found
    }

    /// Step names still awaiting approval after this call.
    pub fn still_pending(&self) -> &[String] {
        &self.still_pending
    }

    /// Whether the paused execution resumed after approval.
    pub fn resumed(&self) -> bool {
        self.resumed
    }

    /// Refusals with a diagnosis, one per step.
    pub fn denied(&self) -> &[ApprovalDenial] {
        &self.denied
    }
}

// ---------------------------------------------------------------------------
// PlanTemplateError — validation errors for plan construction
// ---------------------------------------------------------------------------

/// Errors that occur during PlanTemplate construction or deserialization.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
pub enum PlanTemplateError {
    /// Plan must contain at least one step.
    #[error("Plan must have at least one step")]
    EmptySteps,

    /// Failed to deserialize plan from JSON.
    #[error("Failed to deserialize plan: {0}")]
    DeserializationFailed(String),

    /// The plan declares a constraint and then breaks it (#1656).
    ///
    /// `blocked_tools` and `max_tool_calls` appeared in the schema, were echoed back to the caller,
    /// and were **not enforced anywhere**: `blocked_tools: ["run_command"]` ran `run_command` and both
    /// steps succeeded. A constraint that is accepted and ignored is worse than an absent one — it is
    /// a claim in the document the caller submitted.
    #[error(
        "the plan declares `blocked_tools` containing `{tool}`, and step `{step}` uses it: the \
         constraint is enforced before dispatch, not recorded after it (#1656)"
    )]
    BlockedTool {
        /// The tool the constraint names.
        tool: String,
        /// The step that uses it.
        step: String,
    },

    /// `max_tool_calls` is below the number of steps the plan declares (#1656).
    #[error(
        "the plan declares `max_tool_calls: {declared}` and has {calls} step(s): a run that cannot \
         fit its own budget is refused before dispatch, never started and then truncated (#1656)"
    )]
    TooManyToolCalls {
        /// The declared maximum.
        declared: u64,
        /// The number of steps.
        calls: u64,
    },
}

// ---------------------------------------------------------------------------
// ExecutionId — strongly-typed identifier for executions
// ---------------------------------------------------------------------------

/// Strongly-typed identifier for a plan execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ExecutionId(Uuid);

impl ExecutionId {
    /// Create a new random execution ID.
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }

    /// Create an execution ID from an existing UUID.
    pub fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }

    /// Return the inner UUID.
    pub fn as_uuid(&self) -> &Uuid {
        &self.0
    }
}

impl Default for ExecutionId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for ExecutionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<Uuid> for ExecutionId {
    fn from(id: Uuid) -> Self {
        Self(id)
    }
}

// ---------------------------------------------------------------------------
// ExecutionStateInfo — post-run per-node state for evidence refresh
// ---------------------------------------------------------------------------

/// Snapshot of an execution's per-node state after a run (or after a resumed
/// approval), used to refresh the audit envelope so the evidence reflects the
/// FINAL state — not the paused snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecutionStateInfo {
    /// The execution ID.
    pub execution_id: Uuid,
    /// Per-node state by node id.
    pub node_states: std::collections::HashMap<Uuid, NodeExecutionStateInfo>,
    /// Number of completed nodes.
    pub completed_count: u32,
    /// Number of failed nodes.
    pub failed_count: u32,
    /// Number of skipped nodes.
    pub skipped_count: u32,
    /// Total number of nodes.
    pub total_nodes: u32,
    /// Whether the execution is paused.
    pub paused: bool,
    /// Whether the execution is complete.
    pub is_complete: bool,
    /// Total wall-clock duration in milliseconds.
    #[serde(default)]
    pub total_duration_ms: u64,
    /// ISO 8601 timestamp when execution started.
    pub started_at: Option<chrono::DateTime<chrono::Utc>>,
    /// ISO 8601 timestamp when execution completed.
    pub completed_at: Option<chrono::DateTime<chrono::Utc>>,
    /// The repository the run was triggered against, as the run request supplied it
    /// (#1609). Present here so the approval-resume path can re-send an envelope that
    /// agrees with the original run's instead of writing `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// The identity that triggered the run (#1609). Same provenance rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
}

/// Minimal per-node state surfaced to MCP clients.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeExecutionStateInfo {
    /// Node id.
    pub node_id: Uuid,
    /// Node name (step name).
    pub node_name: String,
    /// Lifecycle status string (snake_case).
    pub status: String,
    /// Duration of the last attempt in milliseconds.
    pub last_duration_ms: Option<u64>,
    /// Error message from the last failure.
    pub last_error: Option<String>,
}

#[cfg(test)]
mod attestation_crossing {
    use super::*;

    /// #1570: the attestation digest crosses, and its absence is distinguishable.
    ///
    /// The record lives in the state directory, which a client does not read. Without this field a
    /// run whose observation was sealed and one where nothing was sealed return the same response —
    /// which is the difference between a sealed record and an unobserved one.
    #[test]
    fn a_sealed_run_and_an_unsealed_one_are_different_responses() {
        let base = ExecutionResult::new(
            Uuid::nil(),
            ExecutionStatus::Completed,
            vec![],
            1,
            None,
            String::new(),
        );
        assert_eq!(base.attestation_digest(), None, "nothing sealed by default");

        let sealed = base.clone().with_attestation_digest(Some("a".repeat(64)));
        assert_eq!(sealed.attestation_digest(), Some("a".repeat(64).as_str()));

        let with = serde_json::to_string(&sealed).expect("serialises");
        let without = serde_json::to_string(&base).expect("serialises");
        assert!(with.contains("attestation_digest"), "{with}");
        assert!(
            !without.contains("attestation_digest"),
            "an absent reference must not appear at all: {without}"
        );
    }
}
