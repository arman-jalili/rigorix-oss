#![cfg(not(feature = "portable"))]
//! The published door says *not yet*, and writes no record (AC1 of #1691, ADR-029 D1).
//!
//! A run paused for approval used to seal: `execute_graph` returned `approval_pending: true` with an
//! empty `node_results`, and `run_from_template` sealed anyway, so `run_receipt` — the crate's one
//! documented run surface — returned an observation of a run that had not run, with
//! `expectation_met false`, `no result for step 'write'` and `observed_iterations 0`.
//!
//! This asserts the two halves of the new answer from **outside** the crate: the error is
//! `NotSealed` with the cause `run_not_terminal` (so a host that branches on a code gets one that
//! means "resume it"), and no attestation was written — the absence is checked on the file system,
//! because a door that says it wrote nothing and a store that holds a record would be the same
//! defect in a second place.

use std::path::{Path, PathBuf};

use rigorix_engine::permission::domain::PermissionMode;
use rigorix_engine::receipt::{
    BudgetDeclared, DeclaredEffect, Expectation, Receipt, ReceiptStep, RunReceiptConfig,
    RunReceiptError, Sandbox, SandboxRegime, Workspace, WorkspaceKind, run_receipt,
};

struct Fixture {
    base: PathBuf,
    root: PathBuf,
    state_dir: PathBuf,
    tree: String,
}

impl Fixture {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!(
            "rigorix-paused-door-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let root = base.join("workspace");
        let state_dir = base.join("state");
        for dir in [&root, &state_dir] {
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
            state_dir,
            tree,
        }
    }

    fn root(&self) -> &Path {
        &self.root
    }

    /// Every attestation the store holds, as file names. Zero is the assertion.
    fn attestations(&self) -> Vec<String> {
        let dir = self.state_dir.join("attestations");
        if !dir.is_dir() {
            return Vec::new();
        }
        std::fs::read_dir(&dir)
            .expect("attestations dir")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

#[tokio::test]
async fn a_receipt_that_pauses_is_not_sealed_and_says_why() {
    let fixture = Fixture::new();
    let execution_id = uuid::Uuid::now_v7();
    let receipt = Receipt::new(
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
            parameters: serde_json::json!({
                "path": fixture.root().join("marker.txt").to_string_lossy(),
                "content": "paused\n"
            }),
            depends_on: Vec::new(),
            declared_effects: DeclaredEffect {
                paths: vec!["marker.txt".to_string()],
                content_digests: vec![rigorix_engine::receipt::sha256_hex(b"paused\n")],
            },
            expectation: Expectation {
                description: "the write lands in the named tree".to_string(),
                quality_level: None,
            },
            requires_approval: true,
            timeout_secs: None,
        }],
        BudgetDeclared {
            max_iterations: 4,
            max_tokens: 100,
        },
        rigorix_engine::quality_gates::domain::level::QualityLevel::MergeReady,
    )
    .expect("the fixture carries no credentials");

    let error = run_receipt(
        fixture.root(),
        &receipt,
        RunReceiptConfig {
            state_dir: fixture.state_dir.clone(),
            audit_key: Some("paused-door-key".to_string()),
            permission_mode: PermissionMode::WorkspaceWrite,
        },
    )
    .await
    .expect_err("a paused run has no observation to return");

    // The door's answer is a *state*, not a probe of a sentence: a host branches on the code.
    match error {
        RunReceiptError::NotSealed {
            execution_id: reported,
            cause,
        } => {
            assert_eq!(
                reported,
                execution_id.to_string(),
                "the refusal names the run that is not sealed"
            );
            assert_eq!(
                cause.code(),
                "run_not_terminal",
                "a pause is not a failure: {cause}"
            );
            assert!(
                cause.sentence().contains("PendingApproval"),
                "the sentence names the state the run stopped in: {}",
                cause.sentence()
            );
            assert!(
                cause.sentence().contains("ADR-029"),
                "and it names the rule that put it there: {}",
                cause.sentence()
            );
        }
        other => panic!("a paused receipt must answer NotSealed, got {other:?}"),
    }

    // The absence, checked where a verifier checks it.
    assert!(
        fixture.attestations().is_empty(),
        "the door wrote an attestation for a run that had not run: {:?}",
        fixture.attestations()
    );
}
