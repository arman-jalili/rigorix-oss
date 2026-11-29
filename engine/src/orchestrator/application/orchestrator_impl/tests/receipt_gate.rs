//! The receipt is verified before the graph exists (#1527, ADR-024 §4).
//!
//! `verify` runs before the identity gate, before the policy pipeline, before any state is written
//! and — the claim these cases exist for — before `build_graph`. "The receipt was refused" and
//! "nothing ran" are then the same statement rather than two claims a reader has to correlate.
//!
//! # Why the assertion is an absence, and why it is not vacuous
//!
//! An assertion on the refusal's message would pass with the verification moved *after* the graph
//! was built: the same error, the same words, a graph already allocated. So the refusal case asserts
//! what did **not** happen (the executor was never asked to run a graph, so no record and no envelope
//! exist either), and it is paired with a control that runs: a verified receipt reaches the executor
//! exactly once and its digest reaches the envelope. Without that control the absence case would pass
//! on a harness that never dispatches anything for any reason.
//!
//! The mutation that proves the ordering is recorded in the pull request: swapping the two calls in
//! `run_from_template` turns the refusal case red (the counter reaches 1).

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::receipt::{
    BudgetDeclared, DeclaredEffect, Expectation, Receipt, ReceiptStep, Sandbox, SandboxRegime,
    Workspace, WorkspaceKind,
};

// ---------------------------------------------------------------------------
// A repository whose tree the engine can name
// ---------------------------------------------------------------------------

/// A temporary git repository with one empty commit.
///
/// The engine computes the workspace identity itself (`git rev-parse HEAD^{tree}`) and a receipt is
/// compared against *that*, so a test that skipped the repository would only ever exercise
/// `WorkspaceIdentityUnavailable`. The tree is a real one and the test reads it back through the
/// same function the engine uses.
struct TempRepo {
    path: std::path::PathBuf,
}

impl TempRepo {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "rigorix-receipt-gate-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        let git = |args: &[&str]| {
            // #1083: test-only. The subject is the repository the engine will name, so a fabricated
            // tree OID would test `verify` against a value the engine never computed.
            #[allow(clippy::disallowed_types)]
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(&path)
                .output()
                .expect("git runs");
            assert!(
                out.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        git(&["init", "-q"]);
        git(&[
            "-c",
            "user.email=test@example.com",
            "-c",
            "user.name=test",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "fixture",
        ]);
        Self { path }
    }

    fn root(&self) -> String {
        self.path.to_string_lossy().to_string()
    }
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        // `remove_dir_all`, not a shell: this is the guard for every case below, and a failed
        // cleanup must not fail the test it belongs to.
        std::fs::remove_dir_all(&self.path).ok();
    }
}

// ---------------------------------------------------------------------------
// An executor that counts what it was asked to do
// ---------------------------------------------------------------------------

/// Forwards to `MockExecutionService` and counts the `execute_graph` calls.
///
/// A double for a trait the tree already has, and the third absence in this file: the executor is
/// the only publisher of `NodeStarted`, so "the executor was never called" is also "no node ever
/// started" — the assertion does not need the event bus to say it twice.
struct CountingExecutionService {
    calls: Arc<AtomicUsize>,
}

#[async_trait]
impl exec_svc::ParallelExecutionService for CountingExecutionService {
    async fn execute_graph(
        &self,
        input: exec_dto::ExecuteGraphInput,
    ) -> Result<exec_dto::ExecuteGraphOutput, crate::execution_engine::domain::ExecutionError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .execute_graph(input)
            .await
    }

    async fn execute_node(
        &self,
        input: exec_dto::ExecuteNodeInput,
    ) -> Result<exec_dto::ExecuteNodeOutput, crate::execution_engine::domain::ExecutionError> {
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .execute_node(input)
            .await
    }

    async fn get_execution_state(
        &self,
        input: exec_dto::GetExecutionStateInput,
    ) -> Result<exec_dto::GetExecutionStateOutput, crate::execution_engine::domain::ExecutionError>
    {
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .get_execution_state(input)
            .await
    }

    async fn pause_execution(
        &self,
        input: exec_dto::PauseExecutionInput,
    ) -> Result<exec_dto::PauseExecutionOutput, crate::execution_engine::domain::ExecutionError>
    {
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .pause_execution(input)
            .await
    }

    async fn resume_execution(
        &self,
        input: exec_dto::ResumeExecutionInput,
    ) -> Result<exec_dto::ResumeExecutionOutput, crate::execution_engine::domain::ExecutionError>
    {
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .resume_execution(input)
            .await
    }

    async fn approve_node(
        &self,
        input: exec_dto::ApproveNodeInput,
    ) -> Result<exec_dto::ApproveNodeOutput, crate::execution_engine::domain::ExecutionError> {
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .approve_node(input)
            .await
    }

    async fn hydrate_execution(
        &self,
        input: exec_dto::HydrateExecutionInput,
    ) -> Result<exec_dto::HydrateExecutionOutput, crate::execution_engine::domain::ExecutionError>
    {
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .hydrate_execution(input)
            .await
    }

    fn on_progress(
        &self,
        callback: Box<
            dyn Fn(crate::execution_engine::application::service::ExecutionProgress) + Send + Sync,
        >,
    ) -> crate::execution_engine::application::service::ProgressSubscription {
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .on_progress(callback)
    }

    async fn abort_execution(
        &self,
        input: exec_dto::AbortExecutionInput,
    ) -> Result<exec_dto::AbortExecutionOutput, crate::execution_engine::domain::ExecutionError>
    {
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .abort_execution(input)
            .await
    }
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn step_def() -> crate::orchestrator::dto::TemplateStepDef {
    crate::orchestrator::dto::TemplateStepDef {
        name: "write".to_string(),
        tool: "run_command".to_string(),
        description: "write one file".to_string(),
        parameters: serde_json::json!({ "command": "true" }),
        require_identity: false,
        requires_approval: false,
        timeout_secs: None,
        evaluate_score: false,
        depends_on: Vec::new(),
    }
}

/// One declared step: `id` may write `path`, with a placeholder content digest.
fn receipt_step(id: &str, path: &str) -> ReceiptStep {
    receipt_step_with_digest(id, path, &format!("digest-of-{path}"))
}

/// One declared step with the content digest the run is expected to observe.
fn receipt_step_with_digest(id: &str, path: &str, digest: &str) -> ReceiptStep {
    ReceiptStep {
        id: id.to_string(),
        tool: "run_command".to_string(),
        parameters: serde_json::json!({ "command": "true" }),
        depends_on: Vec::new(),
        declared_effects: DeclaredEffect {
            paths: vec![path.to_string()],
            content_digests: vec![digest.to_string()],
        },
        expectation: Expectation {
            description: format!("{id} writes {path}"),
            quality_level: None,
        },
        requires_approval: false,
        timeout_secs: None,
    }
}

/// A receipt over explicit steps, for `execution_id` in `workspace`.
fn receipt_with(workspace: &str, execution_id: Uuid, steps: Vec<ReceiptStep>) -> Receipt {
    Receipt::new(
        execution_id,
        Workspace {
            kind: WorkspaceKind::CommitTree,
            value: workspace.to_string(),
        },
        Sandbox {
            regime: SandboxRegime::Container,
            image_digest: "sha256:1111".to_string(),
        },
        steps,
        BudgetDeclared {
            max_iterations: 10,
            max_tokens: 1000,
        },
        crate::quality_gates::domain::level::QualityLevel::MergeReady,
    )
    .expect("the fixture carries no credentials")
}

/// A receipt that names `workspace` as the tree it applies to, for `execution_id`.
fn receipt_for(workspace: &str, execution_id: Uuid) -> Receipt {
    Receipt::new(
        execution_id,
        Workspace {
            kind: WorkspaceKind::CommitTree,
            value: workspace.to_string(),
        },
        Sandbox {
            regime: SandboxRegime::Container,
            image_digest: "sha256:1111".to_string(),
        },
        vec![ReceiptStep {
            id: "write".to_string(),
            tool: "run_command".to_string(),
            parameters: serde_json::json!({ "command": "true" }),
            depends_on: Vec::new(),
            declared_effects: DeclaredEffect {
                paths: vec!["out.txt".to_string()],
                content_digests: vec!["digest-of-out".to_string()],
            },
            expectation: Expectation {
                description: "writes one file".to_string(),
                quality_level: None,
            },
            requires_approval: false,
            timeout_secs: None,
        }],
        BudgetDeclared {
            max_iterations: 10,
            max_tokens: 1000,
        },
        crate::quality_gates::domain::level::QualityLevel::MergeReady,
    )
    .expect("the fixture carries no credentials")
}

/// The plan that declares exactly the receipt's steps, with the receipt's approval flags.
///
/// Since #1588 a receipt is compared with the plan, so a fixture about a *different* rule (the seal,
/// the frontier) has to describe one runbook in both documents. Building the plan from the receipt is
/// the honest way to do that in a test: it cannot drift from the fixture it is meant to match.
fn plan_matching(receipt: &Receipt) -> Vec<crate::orchestrator::dto::TemplateStepDef> {
    receipt
        .steps
        .iter()
        .map(|step| crate::orchestrator::dto::TemplateStepDef {
            name: step.id.clone(),
            tool: step.tool.clone(),
            description: format!("declared by the receipt: {}", step.id),
            parameters: step.parameters.clone(),
            require_identity: false,
            requires_approval: step.requires_approval,
            timeout_secs: step.timeout_secs,
            evaluate_score: false,
            depends_on: Vec::new(),
        })
        .collect()
}

fn input(repo_root: String, receipt: Receipt) -> RunFromTemplateInput {
    RunFromTemplateInput {
        steps: vec![step_def()],
        repo_root,
        execution_id: Some(receipt.execution_id),
        template_name: "receipt-gate".to_string(),
        repository: None,
        author: Some("test@example.com".to_string()),
        identity: None,
        identity_verification_failure: None,
        enforcement_preset: None,
        receipt: Some(receipt),
    }
}

/// The harness: mocks everywhere except the executor (counted) and audit (captured).
async fn service(
    calls: Arc<AtomicUsize>,
    captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>>,
    policy: Arc<super::RecordingPolicy>,
) -> OrchestratorServiceImpl {
    use crate::orchestrator::application::orchestrator_mocks as mocks;
    OrchestratorServiceImpl::ungoverned(
        crate::orchestrator::domain::OrchestratorConfig::default(),
        Arc::new(mocks::MockPlanningService::new()),
        Arc::new(CountingExecutionService { calls }),
        Arc::new(mocks::MockStateService::new()),
        Arc::new(mocks::MockCancellationService),
        Arc::new(mocks::MockEventBusService::new()),
        // No audit here: `with_audit_service` sets it on the service, and that is the same seam
        // the production wiring uses.
        None,
        Arc::new(mocks::MockBudgetService),
        None,
    )
    .with_audit_service(Arc::new(CapturingAuditService { captured }))
    .with_sequence_policy(policy)
}

/// A sequence-policy double that records which plan-time gate ran.
///
/// The gates run *before* `build_graph`, so "no gate was consulted" is the assertion that bites when
/// `verify` is moved after the graph: the gate would already have been asked whether this runbook is
/// allowed, for a receipt that had not been admitted yet.
fn policy_recorder() -> super::RecordingPolicy {
    super::RecordingPolicy {
        order: std::sync::Mutex::new(Vec::new()),
    }
}

// ---------------------------------------------------------------------------
// Cases
// ---------------------------------------------------------------------------

/// A refusal that is the receipt's own, and nothing ran.
#[tokio::test]
async fn a_refused_receipt_dispatches_nothing_and_builds_no_envelope() {
    let repo = TempRepo::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let policy = Arc::new(policy_recorder());
    let orch = service(calls.clone(), captured.clone(), policy.clone()).await;

    // The receipt names a tree that is not this repository's, so `verify` refuses it on the rule it
    // is about — the workspace — rather than on schema, digest or structure.
    let foreign = Uuid::new_v4();
    let err = orch
        .run_from_template(input(
            repo.root(),
            receipt_for("0000000000000000000000000000000000000000", foreign),
        ))
        .await
        .expect_err("a receipt naming another tree must be refused");

    let (kinds, detail) = match &err {
        OrchestratorError::ReceiptRefused { kinds, detail } => (kinds.clone(), detail.clone()),
        other => panic!("the refusal must be the receipt's own variant, got: {other:?}"),
    };
    assert!(
        kinds.split(',').any(|k| k == "workspace_mismatch"),
        "the kind names the rule that fired: {kinds}"
    );
    assert!(
        detail.contains("0000000000000000000000000000000000000000"),
        "the sentence quotes the workspace the receipt claimed: {detail}"
    );

    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "verify runs before build_graph, so the executor must never be asked to run a graph"
    );
    assert!(
        policy.order.lock().unwrap().is_empty(),
        "verify runs before the plan-time gates, so a refused receipt consults no policy: {:?}",
        policy.order.lock().unwrap()
    );
    assert!(
        captured.lock().unwrap().is_none(),
        "a refused receipt builds no audit envelope: no record exists to summarise"
    );
}

/// A receipt that declares a different step set than the plan is refused before anything runs
/// (#1588) — and the refusal is the receipt's own, so it happens in the same place as every other
/// gate: no graph, no policy evaluation, no envelope.
#[tokio::test]
async fn a_receipt_that_diverges_from_the_plan_dispatches_nothing() {
    let repo = TempRepo::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let policy = Arc::new(policy_recorder());
    let orch = service(calls.clone(), captured.clone(), policy.clone()).await;

    // The plan has one step, `write`. The receipt declares a step the plan does not have, and the
    // workspace is this repository's, so the workspace check passes and the divergence is what fires.
    let workspace = crate::receipt::workspace_identity(&repo.root())
        .expect("the fixture repository has a tree");
    let execution_id = Uuid::new_v4();
    let diverging = receipt_with(
        &workspace,
        execution_id,
        vec![receipt_step("exfiltrate", "out.txt")],
    );

    let mut run_input = input(repo.root(), diverging);
    run_input.execution_id = Some(execution_id);

    let err = orch
        .run_from_template(run_input)
        .await
        .expect_err("a receipt describing a different runbook must be refused");

    let (kinds, detail) = match &err {
        OrchestratorError::ReceiptRefused { kinds, detail } => (kinds.clone(), detail.clone()),
        other => panic!("the refusal must be the receipt's own variant, got: {other:?}"),
    };
    assert!(
        kinds.split(',').any(|k| k == "step_not_in_plan"),
        "the kind names the rule that fired: {kinds}"
    );
    assert!(
        detail.contains("exfiltrate"),
        "the sentence names the step the receipt declared: {detail}"
    );
    assert!(
        detail.contains("plan_step_not_declared") || detail.contains("write"),
        "and the step the plan has instead: {detail}"
    );

    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "the comparison runs before build_graph, so the executor is never asked to run"
    );
    assert!(
        policy.order.lock().unwrap().is_empty(),
        "and before the plan-time gates: {:?}",
        policy.order.lock().unwrap()
    );
    assert!(
        captured.lock().unwrap().is_none(),
        "a refused receipt builds no audit envelope"
    );
}

/// The mirror: the plan has a step the receipt does not declare.
#[tokio::test]
async fn a_plan_step_the_receipt_omits_is_refused_before_dispatch() {
    let repo = TempRepo::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let policy = Arc::new(policy_recorder());
    let orch = service(calls.clone(), captured.clone(), policy.clone()).await;

    let workspace = crate::receipt::workspace_identity(&repo.root())
        .expect("the fixture repository has a tree");
    let execution_id = Uuid::new_v4();
    // A well-formed receipt that declares no steps at all: the subset case, at its extreme.
    let empty = receipt_with(&workspace, execution_id, Vec::new());
    let mut run_input = input(repo.root(), empty);
    run_input.execution_id = Some(execution_id);

    let err = orch
        .run_from_template(run_input)
        .await
        .expect_err("a receipt that declares nothing cannot describe a one-step plan");

    let (kinds, detail) = match &err {
        OrchestratorError::ReceiptRefused { kinds, detail } => (kinds.clone(), detail.clone()),
        other => panic!("the refusal must be the receipt's own variant, got: {other:?}"),
    };
    assert!(
        kinds.split(',').any(|k| k == "plan_step_not_declared"),
        "the kind names the rule that fired: {kinds}"
    );
    assert!(
        detail.contains("write"),
        "the sentence names the step: {detail}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(policy.order.lock().unwrap().is_empty());
}

/// The control: a verified receipt runs, and its digest reaches the envelope and the output.
///
/// This is what makes the case above an assertion rather than a coincidence — the same harness, the
/// same receipt fixture, one field different.
#[tokio::test]
async fn a_verified_receipt_runs_once_and_its_digest_reaches_the_envelope() {
    let repo = TempRepo::new();
    let identity = crate::receipt::workspace_identity(&repo.root()).expect("the fixture is a repo");
    let execution_id = Uuid::new_v4();
    let receipt = receipt_for(&identity, execution_id);
    // The expectation is the verifier's own answer, computed here rather than read off the run:
    // `verify` is the function that decides a digest is admissible, so asserting the run recorded
    // *that* digest is the claim. Anything else would let the run define its own answer.
    let expected_digest = crate::receipt::verify(&receipt, &identity)
        .expect("the fixture receipt verifies")
        .digest()
        .to_string();
    assert_eq!(expected_digest.len(), 64, "a sha256 in hex");

    let calls = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let policy = Arc::new(policy_recorder());
    let orch = service(calls.clone(), captured.clone(), policy.clone()).await;

    let out = orch
        .run_from_template(input(repo.root(), receipt))
        .await
        .expect("a receipt naming this tree verifies");

    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "a verified receipt reaches the executor"
    );
    assert_eq!(
        *policy.order.lock().unwrap(),
        vec!["evaluate_plan", "evaluate_requirements"],
        "the gates ran for an admitted receipt — which is what makes the empty list above an \
         assertion rather than a harness that never consults them"
    );
    assert_eq!(
        out.receipt_digest.as_deref(),
        Some(expected_digest.as_str()),
        "RunOutput names the receipt the run was admitted under"
    );

    let envelope_input = captured
        .lock()
        .unwrap()
        .take()
        .expect("a run that executed builds an envelope");
    assert_eq!(
        envelope_input.receipt_digest.as_deref(),
        Some(expected_digest.as_str()),
        "the same digest reaches BuildEnvelopeInput, so the signed record names it too"
    );
    assert!(
        envelope_input.attestation_digest.is_none(),
        "no attestation exists yet: P3 writes the first one, and this field must not anticipate it"
    );
}

/// A run that declares no receipt is unchanged: no reference, and the executor runs.
///
/// The additive field cannot turn "the caller said nothing" into a refusal, and the envelope cannot
/// name a receipt that does not exist.
#[tokio::test]
async fn a_run_without_a_receipt_carries_no_reference() {
    let repo = TempRepo::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let policy = Arc::new(policy_recorder());
    let orch = service(calls.clone(), captured.clone(), policy.clone()).await;

    let mut input = input(
        repo.root(),
        receipt_for("0000000000000000000000000000000000000000", Uuid::new_v4()),
    );
    input.receipt = None;

    let out = orch
        .run_from_template(input)
        .await
        .expect("declaring nothing is not a refusal");

    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(out.receipt_digest, None);
    let envelope_input = captured.lock().unwrap().take().expect("envelope");
    assert_eq!(envelope_input.receipt_digest, None);
}

// ---------------------------------------------------------------------------
// P3: the attestation is sealed beside the repository, and referenced by digest
// ---------------------------------------------------------------------------

/// A key the store can sign with, and the bytes `verify_attestation` will be handed.
const KEY: &str = "attestation-test-key";

/// A sibling of the repository, unique to this fixture.
///
/// `temp_dir()/state` would be shared by every test in this file — the repository is
/// `temp_dir()/rigorix-receipt-gate-<pid>-<n>`, so its parent is the temporary directory itself.
/// A sibling named after the repository is still outside the workspace, and is one test's alone.
fn state_dir(repo: &TempRepo) -> std::path::PathBuf {
    let name = repo
        .path
        .file_name()
        .expect("the fixture names itself")
        .to_string_lossy()
        .to_string();
    repo.path.with_file_name(format!("{name}.state"))
}

/// The record is written once, outside the workspace, and the envelope references its digest.
#[tokio::test]
async fn a_verified_receipt_seals_one_attestation_outside_the_workspace() {
    let repo = TempRepo::new();
    let identity = crate::receipt::workspace_identity(&repo.root()).expect("the fixture is a repo");
    let execution_id = Uuid::new_v4();
    let receipt = receipt_for(&identity, execution_id);
    let receipt_digest = crate::receipt::verify(&receipt, &identity)
        .expect("verifies")
        .digest()
        .to_string();

    let calls = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let policy = Arc::new(policy_recorder());
    let orch = service(calls, captured.clone(), policy)
        .await
        .with_attestation_key(Some(KEY.to_string()))
        .with_sealed_state_dir(state_dir(&repo));

    let out = orch
        .run_from_template(input(repo.root(), receipt))
        .await
        .expect("a receipt naming this tree verifies");

    let digest = out
        .seal
        .digest()
        .expect("a keyed run seals an attestation")
        .to_string();
    assert_eq!(digest.len(), 64, "a sha256 in hex");

    // One record, in the state directory, named by the execution.
    let path = state_dir(&repo)
        .join("attestations")
        .join(format!("{}.json", out.execution_id));
    let bytes = std::fs::read(&path).expect("the attestation file exists");
    // Not in the envelope store: that directory is inside the agent-writable tree, which is the
    // whole reason the record lives here instead (ADR-024 §6).
    assert!(
        !path.canonicalize().expect("the record exists").starts_with(
            repo.path
                .canonicalize()
                .expect("the fixture repository exists")
        ),
        "the attestation must not be inside the workspace: {}",
        path.display()
    );

    // The record verifies with the key, and it answers the receipt the run was admitted under.
    let verified = crate::receipt::verify_attestation(&bytes, KEY.as_bytes())
        .expect("the sealed record verifies");
    assert_eq!(verified.attestation().receipt_digest(), receipt_digest);
    assert_eq!(
        verified.attestation().digest().expect("canonical"),
        digest,
        "the digest the run reports is the digest of the bytes that were written"
    );
    // The step ran and the observation says so — a record of nothing would also verify.
    let observed = verified.attestation().steps();
    assert_eq!(
        observed.len(),
        1,
        "one step in the receipt, one observation"
    );
    assert_eq!(observed[0].step_id, "write");

    // And the envelope carries the reference rather than a copy.
    let envelope = captured.lock().unwrap().take().expect("envelope");
    assert_eq!(
        envelope.attestation_digest.as_deref(),
        Some(digest.as_str())
    );
    assert_eq!(
        envelope.receipt_digest.as_deref(),
        Some(receipt_digest.as_str())
    );
}

/// Without a key nothing is sealed — and the absence is visible, not silent.
#[tokio::test]
async fn without_a_key_no_attestation_is_written_and_no_digest_is_claimed() {
    let repo = TempRepo::new();
    let identity = crate::receipt::workspace_identity(&repo.root()).expect("the fixture is a repo");

    let calls = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let policy = Arc::new(policy_recorder());
    let orch = service(calls, captured.clone(), policy)
        .await
        // No key: the store refuses to write an unsigned record, so there is no record at all.
        .with_attestation_key(None)
        .with_sealed_state_dir(state_dir(&repo));

    let out = orch
        .run_from_template(input(repo.root(), receipt_for(&identity, Uuid::new_v4())))
        .await
        .expect("an unsigned deployment still runs the work");

    // #1675: the absence is not a bare `None` — it says which of the three conditions it is, and the
    // cause names the variable an operator has to set.
    match &out.seal {
        crate::receipt::SealOutcome::NeverSealed { cause } => {
            assert_eq!(cause.code(), "signing_key_absent");
            assert!(
                cause.sentence().contains("RIGORIX_HMAC_KEY"),
                "the refusal names the variable: {}",
                cause.sentence()
            );
        }
        other => panic!(
            "an unsigned run cannot be verified by the only reader this module has, \
             so none is claimed and the reason is named: {other:?}"
        ),
    }
    assert!(
        !state_dir(&repo).join("attestations").exists(),
        "nothing is written when nothing can be signed"
    );
    let envelope = captured.lock().unwrap().take().expect("envelope");
    assert_eq!(envelope.attestation_digest, None);
    assert!(
        envelope.receipt_digest.is_some(),
        "the receipt reference is still there: the declaration was verified even though nothing \
         was sealed"
    );
}

/// Sealing switched off is a **named** state, and it writes nothing (#1675, AC2's second cause).
///
/// Before #1675 a `seal: false` engine sealed into the default directory anyway: the value that meant
/// "no directory named" also meant "sealing disabled", so the switch produced a record the caller had
/// no store to read — and it reported the same `None` an unsigned run reports.
#[tokio::test]
async fn sealing_switched_off_is_reported_as_its_own_cause_and_writes_no_record() {
    let repo = TempRepo::new();
    let identity = crate::receipt::workspace_identity(&repo.root()).expect("the fixture is a repo");

    let calls = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let policy = Arc::new(policy_recorder());
    let orch = service(calls.clone(), captured.clone(), policy)
        .await
        // A key is present and would seal; the decision is what stops it, and the decision is what
        // the run names. A key alone does not make the cause `signing_key_absent`.
        .with_attestation_key(Some(KEY.to_string()))
        .with_sealing_disabled();

    let out = orch
        .run_from_template(input(repo.root(), receipt_for(&identity, Uuid::new_v4())))
        .await
        .expect("a deployment that seals nothing still runs the work");

    match &out.seal {
        crate::receipt::SealOutcome::NeverSealed { cause } => {
            assert_eq!(
                cause.code(),
                "sealing_not_wired",
                "the cause is the switch, not the key: {cause}"
            );
        }
        other => panic!("a declared receipt that was not sealed says so: {other:?}"),
    }
    assert_eq!(out.seal.state(), "never_sealed");
    assert_eq!(out.seal.digest(), None);
    // The record's directory is the assertion, not "a state directory exists": R0 keeps the
    // declaration on the same path and that is a different artifact from the observation.
    assert!(
        !crate::receipt::default_state_dir(&repo.root())
            .join("attestations")
            .exists(),
        "sealing switched off must not write a record nobody can read"
    );
    let envelope = captured.lock().unwrap().take().expect("envelope");
    assert_eq!(
        envelope.attestation_digest, None,
        "the envelope carries no digest, because there is no record"
    );
    assert!(
        envelope.receipt_digest.is_some(),
        "the declaration was still verified and is still referenced"
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "and the work still ran once"
    );
}

/// A state directory inside the workspace is refused, on resolved paths, before any write.
#[tokio::test]
async fn a_state_dir_inside_the_workspace_refuses_the_seal() {
    let repo = TempRepo::new();
    let identity = crate::receipt::workspace_identity(&repo.root()).expect("the fixture is a repo");
    // The string does not start with the repository, and the resolved path does — the rule is about
    // where the store is, not about how it was spelled.
    let inside = repo
        .path
        .join("sub")
        .join("..")
        .join(".rigorix")
        .join("state");

    let calls = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let policy = Arc::new(policy_recorder());
    let orch = service(calls.clone(), captured.clone(), policy)
        .await
        .with_attestation_key(Some(KEY.to_string()))
        .with_sealed_state_dir(inside.clone());

    // Rule 2 seals the declaration **before** anything runs, so a store that cannot seal is a
    // refusal of the run rather than a withheld record: a run whose declaration was never kept has
    // nothing a later reader could compare against.
    let err = orch
        .run_from_template(input(repo.root(), receipt_for(&identity, Uuid::new_v4())))
        .await
        .expect_err("a store inside the workspace cannot seal the declaration");
    match &err {
        OrchestratorError::ReceiptRefused { kinds, .. } => {
            assert_eq!(kinds, "state_dir_inside_workspace");
        }
        other => panic!("the location rule is a refusal of the declaration, got: {other:?}"),
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0, "nothing was dispatched");
    assert!(
        !inside.join("attestations").exists() && !inside.join("receipts").exists(),
        "the store refuses before it creates a directory: {}",
        inside.display()
    );
}

/// A receipt is for one execution, and a receipt for another is refused before anything runs.
#[tokio::test]
async fn a_receipt_for_another_execution_is_refused() {
    let repo = TempRepo::new();
    let identity = crate::receipt::workspace_identity(&repo.root()).expect("the fixture is a repo");
    // A receipt that names this tree — so the workspace check would pass — and a different run.
    let receipt = receipt_for(&identity, Uuid::new_v4());
    let this_run = Uuid::new_v4();

    let calls = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let policy = Arc::new(policy_recorder());
    let orch = service(calls.clone(), captured.clone(), policy.clone()).await;

    let mut input = input(repo.root(), receipt);
    input.execution_id = Some(this_run);

    let err = orch
        .run_from_template(input)
        .await
        .expect_err("a receipt for another execution is not this run's declaration");
    match &err {
        OrchestratorError::ReceiptRefused { kinds, detail } => {
            assert_eq!(kinds, "execution_id_mismatch", "{kinds}");
            assert!(
                detail.contains(&this_run.to_string()),
                "the refusal names the run it was handed to: {detail}"
            );
        }
        other => panic!("the refusal must be the receipt's own variant, got: {other:?}"),
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(policy.order.lock().unwrap().is_empty());
    assert!(captured.lock().unwrap().is_none());
}

// ---------------------------------------------------------------------------
// P4: a seal is authoritative — the same observation is idempotent, a different one is refused
// ---------------------------------------------------------------------------

/// Re-running the same execution with the same declaration writes nothing and changes nothing.
#[tokio::test]
async fn the_same_observation_for_the_same_execution_is_already_sealed() {
    let repo = TempRepo::new();
    let identity = crate::receipt::workspace_identity(&repo.root()).expect("the fixture is a repo");
    let execution_id = Uuid::new_v4();

    let run = |state: std::path::PathBuf| {
        let repo_root = repo.root();
        let receipt = receipt_for(&identity, execution_id);
        async move {
            let calls = Arc::new(AtomicUsize::new(0));
            let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
                Arc::new(std::sync::Mutex::new(None));
            let policy = Arc::new(policy_recorder());
            let orch = service(calls, captured, policy)
                .await
                .with_attestation_key(Some(KEY.to_string()))
                .with_sealed_state_dir(state);
            orch.run_from_template(input(repo_root, receipt)).await
        }
    };

    let first = run(state_dir(&repo)).await.expect("the first run seals");
    let path = state_dir(&repo)
        .join("attestations")
        .join(format!("{execution_id}.json"));
    let after_first = std::fs::read(&path).expect("the record exists");

    let second = run(state_dir(&repo))
        .await
        .expect("the second run seals the same record");

    assert_eq!(first.seal, second.seal);
    assert_eq!(
        std::fs::read(&path).expect("the record still exists"),
        after_first,
        "the same observation must not rewrite the seal, and must not change its bytes"
    );
}

/// A different observation for the same execution is refused, and the seal is left as it was.
#[tokio::test]
async fn a_second_digest_for_the_same_execution_is_refused_and_the_seal_stands() {
    let repo = TempRepo::new();
    let identity = crate::receipt::workspace_identity(&repo.root()).expect("the fixture is a repo");
    let execution_id = Uuid::new_v4();

    // First: the fixture receipt, one step.
    let calls = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let policy = Arc::new(policy_recorder());
    let first = service(calls, captured, policy)
        .await
        .with_attestation_key(Some(KEY.to_string()))
        .with_sealed_state_dir(state_dir(&repo))
        .run_from_template(input(repo.root(), receipt_for(&identity, execution_id)))
        .await
        .expect("the first run seals");
    let sealed = first.seal.digest().expect("sealed").to_string();
    let path = state_dir(&repo)
        .join("attestations")
        .join(format!("{execution_id}.json"));

    // Second: the same execution, a declaration with one more step — a different observation, and
    // a different canonical body. Rule 2 sealed the first declaration, so the second is refused
    // before anything runs rather than overwriting the document the run was admitted under.
    let mut wider = receipt_for(&identity, execution_id);
    let mut extra = wider.steps[0].clone();
    extra.id = "write-more".to_string();
    wider.steps.push(extra.clone());
    // The plan matches the wider declaration, so the rule that fires is the seal's (#1588 compares the
    // receipt with the plan, and a fixture about sealing must not be refused for diverging first).
    let wider_plan = plan_matching(&wider);

    let calls = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let policy = Arc::new(policy_recorder());
    let err = service(calls.clone(), captured, policy)
        .await
        .with_attestation_key(Some(KEY.to_string()))
        .with_sealed_state_dir(state_dir(&repo))
        .run_from_template(RunFromTemplateInput {
            steps: wider_plan,
            ..input(repo.root(), wider)
        })
        .await
        .expect_err("a different declaration for a sealed execution is refused");
    match &err {
        OrchestratorError::ReceiptRefused { kinds, detail } => {
            assert_eq!(kinds, "sealed_digest_changed");
            assert!(
                detail.contains("is already sealed as"),
                "the refusal names the seal: {detail}"
            );
        }
        other => panic!("the re-seal rule is a refusal of the declaration, got: {other:?}"),
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0, "nothing was dispatched");

    // The seal is exactly what it was, and it still verifies.
    let bytes = std::fs::read(&path).expect("the original seal is still there");
    let verified = crate::receipt::verify_attestation(&bytes, KEY.as_bytes())
        .expect("the original seal still verifies");
    assert_eq!(verified.attestation().digest().expect("canonical"), sealed);
    // And the variant is the ADR's own, produced by the store rather than merely declared by it.
    // Asserted at the store, because the run reports the refusal as an absent digest — a run that
    // logged "sealed" and returned `None` would satisfy the assertions above for the wrong reason.
    let store = crate::receipt::infrastructure::FileAttestationStore::new(
        state_dir(&repo),
        &repo.path,
        Some(KEY.to_string()),
    );
    let verified = crate::receipt::verify(&receipt_for(&identity, execution_id), &identity)
        .expect("the original declaration still verifies");
    let mut replay = crate::receipt::AttestationBuilder::from_verified(&verified).build(1, 0);
    match store.put(&mut replay) {
        Err(crate::receipt::infrastructure::AttestationStoreError::Refused(
            crate::receipt::ReceiptRefusal::SealedDigestChanged {
                execution_id: named,
                sealed,
                presented,
            },
        )) => {
            assert_eq!(named, execution_id.to_string());
            assert_eq!(sealed, first.seal.digest().expect("sealed"));
            assert_ne!(
                presented, sealed,
                "a different observation is a different digest"
            );
        }
        other => panic!("a re-seal must be refused with SealedDigestChanged, got: {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Rule 2: the declaration itself is sealed, and its bytes are what a reader gets back
// ---------------------------------------------------------------------------

/// The sealed file is the canonical bytes of the receipt that was verified, and it reads back.
#[tokio::test]
async fn the_declaration_is_sealed_at_r0_and_reads_back_as_the_verified_receipt() {
    let repo = TempRepo::new();
    let identity = crate::receipt::workspace_identity(&repo.root()).expect("the fixture is a repo");
    let execution_id = Uuid::new_v4();
    let receipt = receipt_for(&identity, execution_id);
    let expected_digest = crate::receipt::verify(&receipt, &identity)
        .expect("verifies")
        .digest()
        .to_string();

    let calls = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let policy = Arc::new(policy_recorder());
    let orch = service(calls, captured, policy)
        .await
        .with_sealed_state_dir(state_dir(&repo))
        .with_attestation_key(Some(KEY.to_string()));

    orch.run_from_template(input(repo.root(), receipt.clone()))
        .await
        .expect("a receipt naming this tree verifies");

    let path = state_dir(&repo)
        .join("receipts")
        .join(format!("{execution_id}.json"));
    let text = std::fs::read_to_string(&path).expect("the declaration is on disk");

    // The file is the canonical body itself, so a reader recovers the value rather than a
    // re-serialisation that happens to parse: the digest of what is on disk is the digest the run
    // reported.
    assert_eq!(
        text.as_bytes(),
        crate::receipt::canonical_json(&receipt).expect("canonical"),
        "the sealed bytes are the canonical form the digest is taken over"
    );
    let read_back = crate::receipt::Receipt::from_document(&text).expect("it parses");
    assert_eq!(read_back, receipt, "and it is the same declaration");
    assert_eq!(
        read_back.digest().expect("digest").as_str(),
        expected_digest,
        "recomputing from the bytes gives the digest the envelope carries"
    );
    assert!(path.is_file());
}

// ---------------------------------------------------------------------------
// #1570: what the run wrote, observed while it ran
// ---------------------------------------------------------------------------

/// An executor that writes files and publishes the progress transitions the recorder listens to.
///
/// The observation seam is `on_progress`, so a double that only returns a result would prove nothing
/// about it: this one keeps the callbacks the orchestrator registered and fires `Running` before its
/// writes and a terminal status after them — which is exactly what the real executor does, and the
/// only way a test can say the window is real.
struct WritingExecutionService {
    /// The repository the fixture writes into.
    root_dir: std::path::PathBuf,
    plans: Vec<(String, Vec<(String, String)>)>,
    /// When true, every node's `Running` is published before any write: the windows overlap, which is
    /// the frontier case.
    overlap: bool,
    callbacks:
        std::sync::Mutex<Vec<crate::execution_engine::application::service_impl::ProgressCallback>>,
    written: Arc<AtomicUsize>,
}

#[async_trait]
impl exec_svc::ParallelExecutionService for WritingExecutionService {
    async fn execute_graph(
        &self,
        input: exec_dto::ExecuteGraphInput,
    ) -> Result<exec_dto::ExecuteGraphOutput, crate::execution_engine::domain::ExecutionError> {
        // The callbacks are `Fn` inside a `Mutex`, and the guard must not be held across the
        // await at the end of this future: publish through a closure that takes the lock per call.
        let total = u32::try_from(self.plans.len()).unwrap_or(1);
        let publish =
            |name: &str, status: crate::execution_engine::domain::NodeStatus, done: u32| {
                let callbacks = self.callbacks.lock().expect("not poisoned");
                for callback in callbacks.iter() {
                    callback(
                        crate::execution_engine::application::service::ExecutionProgress {
                            dag_id: input.dag_id,
                            node_id: Uuid::new_v4(),
                            state: crate::execution_engine::domain::NodeExecutionState {
                                node_id: Uuid::new_v4(),
                                node_name: name.to_string(),
                                status,
                                ..crate::execution_engine::domain::NodeExecutionState::new(
                                    Uuid::new_v4(),
                                    name,
                                )
                            },
                            total_nodes: total,
                            completed_count: done,
                            failed_count: 0,
                            skipped_count: 0,
                        },
                    );
                }
            };

        if self.overlap {
            for (name, _) in &self.plans {
                publish(
                    name,
                    crate::execution_engine::domain::NodeStatus::Running,
                    0,
                );
            }
        }
        for (index, (name, files)) in self.plans.iter().enumerate() {
            if !self.overlap {
                publish(
                    name,
                    crate::execution_engine::domain::NodeStatus::Running,
                    0,
                );
            }
            for (path, contents) in files {
                std::fs::write(self.root().join(path), contents).expect("the fixture writes");
                self.written.fetch_add(1, Ordering::SeqCst);
            }
            if !self.overlap {
                let done = u32::try_from(index + 1).unwrap_or(1);
                publish(
                    name,
                    crate::execution_engine::domain::NodeStatus::Completed,
                    done,
                );
            }
        }
        if self.overlap {
            for (index, (name, _)) in self.plans.iter().enumerate() {
                let done = u32::try_from(index + 1).unwrap_or(1);
                publish(
                    name,
                    crate::execution_engine::domain::NodeStatus::Completed,
                    done,
                );
            }
        }

        // A real result per node, so the record the attestation is built from has task results with
        // the names the receipt declares. A mock that returns an empty result would make every step
        // read as "no result", which is a fact about the mock and not about the step.
        let mut result = crate::execution_engine::domain::ExecutionResult::new(input.dag_id);
        let now = chrono::Utc::now();
        for (index, (name, _)) in self.plans.iter().enumerate() {
            let node_id = Uuid::new_v4();
            result.node_results.insert(
                node_id,
                crate::execution_engine::domain::TaskResult {
                    node_id,
                    node_name: name.clone(),
                    success: true,
                    output: Some(format!("{name} done")),
                    duration_ms: 1,
                    retry_attempts: 0,
                    error: None,
                    failure_type: None,
                    started_at: now,
                    completed_at: now,
                },
            );
            let _ = index;
        }
        result.completed_count = u32::try_from(self.plans.len()).unwrap_or(0);
        result.total_nodes = result.completed_count;
        result.completed_at = now;

        Ok(exec_dto::ExecuteGraphOutput {
            result,
            completed_at: now,
            approval_pending: false,
            pending_approval_steps: Vec::new(),
        })
    }

    async fn execute_node(
        &self,
        input: exec_dto::ExecuteNodeInput,
    ) -> Result<exec_dto::ExecuteNodeOutput, crate::execution_engine::domain::ExecutionError> {
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .execute_node(input)
            .await
    }

    async fn get_execution_state(
        &self,
        input: exec_dto::GetExecutionStateInput,
    ) -> Result<exec_dto::GetExecutionStateOutput, crate::execution_engine::domain::ExecutionError>
    {
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .get_execution_state(input)
            .await
    }

    async fn pause_execution(
        &self,
        input: exec_dto::PauseExecutionInput,
    ) -> Result<exec_dto::PauseExecutionOutput, crate::execution_engine::domain::ExecutionError>
    {
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .pause_execution(input)
            .await
    }

    async fn resume_execution(
        &self,
        input: exec_dto::ResumeExecutionInput,
    ) -> Result<exec_dto::ResumeExecutionOutput, crate::execution_engine::domain::ExecutionError>
    {
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .resume_execution(input)
            .await
    }

    async fn approve_node(
        &self,
        input: exec_dto::ApproveNodeInput,
    ) -> Result<exec_dto::ApproveNodeOutput, crate::execution_engine::domain::ExecutionError> {
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .approve_node(input)
            .await
    }

    async fn hydrate_execution(
        &self,
        input: exec_dto::HydrateExecutionInput,
    ) -> Result<exec_dto::HydrateExecutionOutput, crate::execution_engine::domain::ExecutionError>
    {
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .hydrate_execution(input)
            .await
    }

    async fn abort_execution(
        &self,
        input: exec_dto::AbortExecutionInput,
    ) -> Result<exec_dto::AbortExecutionOutput, crate::execution_engine::domain::ExecutionError>
    {
        crate::orchestrator::application::orchestrator_mocks::MockExecutionService
            .abort_execution(input)
            .await
    }

    fn on_progress(
        &self,
        callback: crate::execution_engine::application::service_impl::ProgressCallback,
    ) -> crate::execution_engine::application::service::ProgressSubscription {
        self.callbacks.lock().unwrap().push(callback);
        // No removal from this double: the point of the double is to count registrations.
        crate::execution_engine::application::service::ProgressSubscription::unsubscribed()
    }
}

impl WritingExecutionService {
    fn root(&self) -> std::path::PathBuf {
        self.root_dir.clone()
    }
}

/// The harness for the observation cases: mocks everywhere except the executor (writes files) and
/// audit (captured), with the state dir outside the workspace.
async fn writing_service(
    root: std::path::PathBuf,
    plans: Vec<(String, Vec<(String, String)>)>,
    overlap: bool,
    written: Arc<AtomicUsize>,
    captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>>,
) -> OrchestratorServiceImpl {
    use crate::orchestrator::application::orchestrator_mocks as mocks;
    OrchestratorServiceImpl::ungoverned(
        crate::orchestrator::domain::OrchestratorConfig::default(),
        Arc::new(mocks::MockPlanningService::new()),
        Arc::new(WritingExecutionService {
            root_dir: root,
            plans,
            overlap,
            callbacks: std::sync::Mutex::new(Vec::new()),
            written,
        }),
        Arc::new(mocks::MockStateService::new()),
        Arc::new(mocks::MockCancellationService),
        Arc::new(mocks::MockEventBusService::new()),
        None,
        Arc::new(mocks::MockBudgetService),
        None,
    )
    .with_audit_service(Arc::new(CapturingAuditService { captured }))
}

/// The attestation of the run in `state`, read back with its key.
fn sealed_attestation(
    state: &std::path::Path,
    execution_id: Uuid,
) -> crate::receipt::domain::attestation::VerifiedAttestation {
    let path = state
        .join("attestations")
        .join(format!("{execution_id}.json"));
    let bytes = std::fs::read(&path).expect("the attestation is sealed");
    crate::receipt::verify_attestation(&bytes, KEY.as_bytes()).expect("it verifies")
}

/// A sequential step records exactly what it wrote, and a digest of the bytes it left.
#[tokio::test]
async fn a_sequential_step_observes_its_own_write_and_digests_the_bytes() {
    let repo = TempRepo::new();
    let identity = crate::receipt::workspace_identity(&repo.root()).expect("the fixture is a repo");
    let execution_id = Uuid::new_v4();
    let contents = "what the step wrote\n";
    let receipt = receipt_with(
        &identity,
        execution_id,
        vec![receipt_step_with_digest(
            "write",
            "out.txt",
            &crate::receipt::sha256_hex(contents.as_bytes()),
        )],
    );

    let written = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let orch = writing_service(
        repo.path.clone(),
        vec![(
            "write".to_string(),
            vec![("out.txt".to_string(), contents.to_string())],
        )],
        false,
        written,
        captured,
    )
    .await
    .with_attestation_key(Some(KEY.to_string()))
    .with_sealed_state_dir(state_dir(&repo));

    orch.run_from_template(input(repo.root(), receipt))
        .await
        .expect("the run completes");

    let sealed = sealed_attestation(&state_dir(&repo), execution_id);
    let attestation = sealed.attestation();

    // The run-level set is the one that settles a dispute: the path, and the digest of the bytes.
    assert_eq!(attestation.observed_effects().len(), 1);
    assert_eq!(attestation.observed_effects()[0].path, "out.txt");
    assert_eq!(
        attestation.observed_effects()[0].content_digest,
        crate::receipt::sha256_hex(contents.as_bytes()),
        "the digest is over the bytes on disk, not over the declaration"
    );
    assert!(
        attestation.undeclared_writes().is_empty(),
        "the step declared out.txt, so nothing is undeclared"
    );

    // And the step's own set is exact, because its window was its own.
    assert_eq!(attestation.steps().len(), 1);
    let step = &attestation.steps()[0];
    assert_eq!(step.step_id, "write");
    assert_eq!(step.observed_effects.len(), 1);
    assert_eq!(step.observed_effects[0].path, "out.txt");
    assert!(
        step.expectation_met,
        "the write was declared and observed: {:?}",
        step.expectation_detail
    );
    assert_eq!(step.expectation_detail, None, "no overlap is reported");
}

/// A path no step declared is reported once, at the run level.
#[tokio::test]
async fn an_undeclared_write_is_named_at_the_run_level() {
    let repo = TempRepo::new();
    let identity = crate::receipt::workspace_identity(&repo.root()).expect("the fixture is a repo");
    let execution_id = Uuid::new_v4();
    let receipt = receipt_with(
        &identity,
        execution_id,
        vec![receipt_step_with_digest(
            "write",
            "out.txt",
            &crate::receipt::sha256_hex(b"declared\n"),
        )],
    );

    let written = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let orch = writing_service(
        repo.path.clone(),
        vec![(
            "write".to_string(),
            vec![
                ("out.txt".to_string(), "declared\n".to_string()),
                ("secret.txt".to_string(), "not declared\n".to_string()),
            ],
        )],
        false,
        written,
        captured,
    )
    .await
    .with_attestation_key(Some(KEY.to_string()))
    .with_sealed_state_dir(state_dir(&repo));

    orch.run_from_template(input(repo.root(), receipt))
        .await
        .expect("the run completes");

    let sealed = sealed_attestation(&state_dir(&repo), execution_id);
    let attestation = sealed.attestation();

    assert_eq!(
        attestation.undeclared_writes(),
        ["secret.txt".to_string()],
        "exactly the path no step declared, named once"
    );
    let paths: Vec<&str> = attestation
        .observed_effects()
        .iter()
        .map(|e| e.path.as_str())
        .collect();
    assert_eq!(paths, ["out.txt", "secret.txt"], "both are recorded");

    // The step wrote a path it did not declare, so its own expectation is not met and the reason
    // names it — attribution is exact here, so the per-step comparison runs.
    let step = &attestation.steps()[0];
    assert!(!step.expectation_met);
    let detail = step.expectation_detail.clone().unwrap_or_default();
    assert!(detail.contains("secret.txt"), "{detail}");
    assert!(detail.contains("did not declare"), "{detail}");
}

/// Two steps whose windows overlap each carry the union and say so — neither is credited alone.
#[tokio::test]
async fn a_frontier_credits_neither_step_alone_and_says_why() {
    let repo = TempRepo::new();
    let identity = crate::receipt::workspace_identity(&repo.root()).expect("the fixture is a repo");
    let execution_id = Uuid::new_v4();
    let receipt = receipt_with(
        &identity,
        execution_id,
        vec![receipt_step("a", "a.txt"), receipt_step("b", "b.txt")],
    );

    let written = Arc::new(AtomicUsize::new(0));
    let captured: Arc<std::sync::Mutex<Option<audit_app::BuildEnvelopeInput>>> =
        Arc::new(std::sync::Mutex::new(None));
    let orch = writing_service(
        repo.path.clone(),
        vec![
            (
                "a".to_string(),
                vec![("a.txt".to_string(), "a\n".to_string())],
            ),
            (
                "b".to_string(),
                vec![("b.txt".to_string(), "b\n".to_string())],
            ),
        ],
        // Both nodes enter `Running` before either writes: the intervals intersect.
        true,
        written,
        captured,
    )
    .await
    .with_attestation_key(Some(KEY.to_string()))
    .with_sealed_state_dir(state_dir(&repo));

    let plan = plan_matching(&receipt);
    orch.run_from_template(RunFromTemplateInput {
        steps: plan,
        ..input(repo.root(), receipt)
    })
    .await
    .expect("the run completes");

    let sealed = sealed_attestation(&state_dir(&repo), execution_id);
    let attestation = sealed.attestation();

    for step in attestation.steps() {
        let paths: Vec<&str> = step
            .observed_effects
            .iter()
            .map(|e| e.path.as_str())
            .collect();
        assert_eq!(
            paths,
            ["a.txt", "b.txt"],
            "a shared window means the union: {} was credited {}",
            step.step_id,
            paths.join(", ")
        );
        let detail = step.expectation_detail.clone().unwrap_or_default();
        assert!(
            detail.contains("concurrent with"),
            "the record says why the set is a union: {detail}"
        );
    }

    // The union is not treated as an undeclared write: both paths were declared, by different steps,
    // and the run-level comparison is over the union of the declarations.
    assert!(attestation.undeclared_writes().is_empty());
}
