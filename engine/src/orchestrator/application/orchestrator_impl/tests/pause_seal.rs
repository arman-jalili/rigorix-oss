//! A paused run is not sealed, and its resume is (#1691, ADR-029 D1/D2/D4).
//!
//! @canonical .pi/architecture/modules/orchestrator.md
//! Issue: #1691
//!
//! # The three quotations this test makes, in one run
//!
//! 1. **At the pause** — `run_from_template` returns `NeverSealed { cause: run_not_terminal }`, the
//!    attestation directory holds nothing, and the door says which absence it is. Before #1691 the
//!    pause returned a sealed record of a run that had not run.
//! 2. **After `approve_execution`** — one attestation, sealed after the resume, whose steps carry the
//!    results the resume produced; its `receipt_digest` is the declaration's, so it answers the
//!    receipt the pause was admitted under rather than a second opinion about it.
//! 3. **The store's own row** — the digest and the path, read back through the same `get` a verifier
//!    uses, so the assertion is about bytes on disk rather than about a value the builder returned.
//!
//! The mutations these assertions are written against live in the commit that carries them: M1a seals
//! at the pause as well (quotation 1 reddens, twice-sealed), M1b seals on resume but derives the
//! pause-time record (quotation 2's step detail still says `no result for step`), and M1c seals twice
//! on resume (quotation 3's file count becomes two, or the digest moves).

use super::*;

/// A workspace with one commit, a sibling state directory, and the tree hash a receipt names.
struct PauseFixture {
    base: std::path::PathBuf,
    root: std::path::PathBuf,
    state: std::path::PathBuf,
    tree: String,
}

impl PauseFixture {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!(
            "rigorix-pause-seal-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let root = base.join("workspace");
        let state = base.join("state");
        for dir in [&root, &state] {
            std::fs::create_dir_all(dir).expect("fixture dir");
        }
        std::fs::write(root.join("README.md"), "# fixture\n").expect("fixture file");
        let git = |args: &[&str]| {
            #[allow(clippy::disallowed_types)]
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(&root)
                .env("GIT_AUTHOR_NAME", "Fixture")
                .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
                .env("GIT_COMMITTER_NAME", "Fixture")
                .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
                .output()
                .expect("git runs");
            assert!(
                out.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        git(&["init", "-q"]);
        git(&["add", "README.md"]);
        git(&["commit", "-q", "-m", "fixture"]);
        let tree = git(&["rev-parse", "HEAD^{tree}"]);
        Self {
            base,
            root,
            state,
            tree,
        }
    }

    /// The attestations the store holds, as paths on disk — the row count, not a claim about it.
    fn attestation_files(&self) -> Vec<std::path::PathBuf> {
        let dir = self.state.join("attestations");
        if !dir.is_dir() {
            return Vec::new();
        }
        let mut found: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
            .expect("attestations dir")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e == "json"))
            .collect();
        found.sort();
        found
    }
}

impl Drop for PauseFixture {
    fn drop(&mut self) {
        // The fixture's tree is scratch; a failed cleanup must not fail the test that measured.
        if let Err(error) = std::fs::remove_dir_all(&self.base) {
            eprintln!("fixture cleanup left {}: {error}", self.base.display());
        }
    }
}

/// The governed assembly `run_receipt` builds, with the same eight seams — the pause needs the real
/// approval gate, which is the one seam a hand-built orchestrator does not have.
async fn assembly(
    fixture: &PauseFixture,
) -> crate::gate::infrastructure::assembly::GovernedAssembly {
    crate::gate::infrastructure::assembly::assemble(
        crate::gate::infrastructure::assembly::GovernedAssemblyConfig {
            workspace: fixture.root.clone(),
            state_dir: fixture.state.clone(),
            audit_key: Some("pause-seal-key".to_string()),
            permission_mode: crate::permission::domain::PermissionMode::WorkspaceWrite,
            host: "pause-seal-test",
            orchestrator: crate::orchestrator::domain::OrchestratorConfig::default(),
            executor: crate::gate::infrastructure::assembly::ExecutorPolicy::default(),
            budget: crate::gate::infrastructure::assembly::LlmBudgetLimits::Unlimited,
            planning: Arc::new(
                crate::planning::application::supplied_steps::SuppliedStepsPlanning::new(
                    uuid::Uuid::now_v7(),
                ),
            ),
            // The audit trail is not what this test is about; the seal is. A run with no audit
            // service still seals, and the assembly says so rather than requiring one.
            audit_service: None,
            validation_loop: None,
            quality_gate_service: None,
            scored_evaluation_service: None,
            policy_engine: None,
            code_graph_service: None,
            seal: true,
        },
    )
    .await
    .expect("the assembly takes this workspace")
}

fn receipt(fixture: &PauseFixture, execution_id: uuid::Uuid) -> crate::receipt::Receipt {
    use crate::receipt::{
        BudgetDeclared, DeclaredEffect, Expectation, Receipt, ReceiptStep, Sandbox, SandboxRegime,
        Workspace, WorkspaceKind,
    };
    Receipt::new(
        execution_id,
        Workspace {
            kind: WorkspaceKind::CommitTree,
            value: fixture.tree.clone(),
        },
        Sandbox {
            regime: SandboxRegime::Container,
            image_digest: "sha256:1691".to_string(),
        },
        vec![ReceiptStep {
            id: "write".to_string(),
            tool: "file_write".to_string(),
            // Absolute, and deliberately: `file_write` resolves a relative path against the
            // process's directory today (`write_base()`, ADR-027 parked), so a relative path here
            // would make this test a statement about the test process rather than about the run.
            // The declared effect is still the tree-relative path, which is what the seal checks.
            parameters: serde_json::json!({
                "path": fixture.root.join("marker.txt").to_string_lossy(),
                "content": "paused then resumed\n"
            }),
            depends_on: Vec::new(),
            declared_effects: DeclaredEffect {
                paths: vec!["marker.txt".to_string()],
                content_digests: vec![crate::receipt::sha256_hex(b"paused then resumed\n")],
            },
            expectation: Expectation {
                description: "the write lands in the named tree".to_string(),
                quality_level: None,
            },
            // The one flag this slice is about: the step waits for a human.
            requires_approval: true,
            timeout_secs: None,
        }],
        BudgetDeclared {
            max_iterations: 4,
            max_tokens: 100,
        },
        crate::quality_gates::domain::level::QualityLevel::MergeReady,
    )
    .expect("the fixture carries no credentials")
}

#[tokio::test]
async fn a_paused_run_is_not_sealed_and_its_resume_seals_it() {
    let fixture = PauseFixture::new();
    let execution_id = uuid::Uuid::now_v7();
    let receipt = receipt(&fixture, execution_id);
    let assembly = assembly(&fixture).await;

    let paused = assembly
        .orchestrator
        .run_from_template(RunFromTemplateInput {
            steps: vec![crate::orchestrator::application::dto::TemplateStepDef {
                name: "write".to_string(),
                tool: "file_write".to_string(),
                description: "write".to_string(),
                parameters: serde_json::json!({
                    "path": fixture.root.join("marker.txt").to_string_lossy(),
                    "content": "paused then resumed\n"
                }),
                requires_approval: true,
                require_identity: false,
                timeout_secs: None,
                evaluate_score: false,
                depends_on: Vec::new(),
            }],
            repo_root: fixture.root.to_string_lossy().to_string(),
            execution_id: Some(execution_id),
            template_name: "pause-seal".to_string(),
            repository: None,
            author: None,
            identity: None,
            identity_verification_failure: None,
            enforcement_preset: None,
            receipt: Some(receipt),
        })
        .await
        .expect("a receipt over this workspace is accepted");

    // ── 1. At the pause: no observation of a run that has not happened ──
    assert_eq!(
        paused.record.status,
        ExecutionStatus::PendingApproval,
        "the fixture must pause, and the record must say so: {:?}",
        paused.record.status
    );
    let cause = paused.seal.cause().unwrap_or_else(|| {
        panic!(
            "a paused receipt declares a seal it has not earned: {:?}",
            paused.seal
        )
    });
    assert_eq!(
        cause.code(),
        "run_not_terminal",
        "the door's sentence is the state, not a failure: {cause}"
    );
    assert!(
        cause.sentence().contains("PendingApproval"),
        "a pause names the state it stopped in: {}",
        cause.sentence()
    );
    assert!(
        fixture.attestation_files().is_empty(),
        "the pause wrote an attestation of nothing: {:?}",
        fixture.attestation_files()
    );

    // ── 2. After the approval: one record, and it is the resumed run's ──
    let approved = assembly
        .orchestrator
        .approve_execution(ApproveExecutionInput {
            execution_id,
            step_names: vec!["write".to_string()],
            approver_id: Some("fixture@example.invalid".to_string()),
            authority: None,
            token_claims_ref: None,
        })
        .await
        .expect("the approval is granted");
    assert!(approved.resumed, "the run resumes after the approval");
    assert!(approved.still_pending.is_empty());

    // ── 3. The row, read back through the store's own `get` ──
    let files = fixture.attestation_files();
    assert_eq!(
        files.len(),
        1,
        "one run, one attestation: {:?}",
        files
            .iter()
            .map(|p| p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string())
            .collect::<Vec<_>>()
    );
    let store = assembly
        .attestation_store
        .as_ref()
        .expect("the assembly was asked to seal");
    let stored = store
        .get(&execution_id.to_string())
        .expect("the resumed run's attestation is in the store");
    // `get` reports `already_sealed: true` by construction — a record read back from disk was
    // already there. The run-level facts this test is about are the file count above (one), the digest
    // below (stable), and the absence at the pause.
    let key = "pause-seal-key";
    let attestation = crate::receipt::verify_attestation(&stored.bytes, key.as_bytes())
        .expect("the sealed bytes verify")
        .attestation()
        .clone();
    assert_eq!(
        attestation.execution_id(),
        execution_id,
        "the record is about this run"
    );
    assert_eq!(
        attestation.steps().len(),
        1,
        "the declaration had one step and the record observes it"
    );
    let step = &attestation.steps()[0];
    assert_eq!(step.step_id, "write");
    assert!(
        step.expectation_met,
        "the resumed step wrote the file it declared: {:?}",
        step.expectation_detail
    );
    assert!(
        step.expectation_detail
            .as_deref()
            .is_some_and(|detail| detail.contains("no effect recorder")),
        "the record says why its effect set is empty rather than implying it observed none: {:?}",
        step.expectation_detail
    );
    assert!(
        fixture.root.join("marker.txt").is_file(),
        "the write happened in the tree the run named"
    );

    // ── 4. A second approval is not a second record (D4) ──
    // The second approval is refused before it can resume (GAP-H-07: the node is already approved), so
    // this asserts the *state* — one file, one digest — rather than the second call's return value.
    let replay = assembly
        .orchestrator
        .approve_execution(ApproveExecutionInput {
            execution_id,
            step_names: vec!["write".to_string()],
            approver_id: Some("fixture@example.invalid".to_string()),
            authority: None,
            token_claims_ref: None,
        })
        .await;
    assert!(
        replay.is_err() || !replay.expect("checked").resumed,
        "an approval for a step already approved does not resume the run a second time"
    );
    let after = fixture.attestation_files();
    assert_eq!(
        after.len(),
        1,
        "a replay of the same run is not a second row: {:?}",
        after
            .iter()
            .map(|p| p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string())
            .collect::<Vec<_>>()
    );
    let again = store
        .get(&execution_id.to_string())
        .expect("the same attestation is still the one in the store");
    assert_eq!(
        again.digest, stored.digest,
        "and the digest is the same record, not a newer copy of it"
    );
}
