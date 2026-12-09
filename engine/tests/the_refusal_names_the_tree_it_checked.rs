#![cfg(not(feature = "portable"))]
//! A refusal names the tree it checked (AC1 of #1692, ADR-029 D6).
//!
//! `tools.rs` pre-checked a write with `enforcer.check_file_write(path, ".", None)`, and the enforcer
//! renders that argument into its refusal: `path '…' is outside workspace root '.'`. The decision was
//! right and the sentence was about the caller's shell — a host that reads a record has no shell, and
//! the receipt had named a tree.
//!
//! # The two mutations this is written against
//!
//! - **M2a** — keep `"."`. The refusal says `workspace root '.'`, which this test refuses twice: the
//!   sentence must contain the fixture's own absolute tree, and must not contain `root '.'`.
//! - **M2b** — pass the process's directory instead of the declared workspace. The fixture sets its
//!   CWD to a directory that is **not** the workspace, so naming the CWD reddens the same assertion:
//!   the sentence has to carry `…/workspace`, not `…/elsewhere`.
//!
//! The CWD is set deliberately and inside its own test binary, because `file_write` still resolves a
//! relative path against it (`write_base()`, ADR-027 parked). This test does not fix that and does not
//! depend on it: the declared path is absolute and outside both trees.

use std::path::PathBuf;

use rigorix_engine::permission::domain::PermissionMode;
use rigorix_engine::receipt::{
    BudgetDeclared, DeclaredEffect, Expectation, Receipt, ReceiptStep, RunReceiptConfig, Sandbox,
    SandboxRegime, Workspace, WorkspaceKind, run_receipt,
};

struct Fixture {
    base: PathBuf,
    root: PathBuf,
    elsewhere: PathBuf,
    state_dir: PathBuf,
    tree: String,
    outside: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!(
            "rigorix-refusal-tree-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let root = base.join("workspace");
        let elsewhere = base.join("elsewhere");
        let state_dir = base.join("state");
        for dir in [&root, &elsewhere, &state_dir] {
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
        let outside = elsewhere.join("probe-outside.txt");
        Self {
            base,
            root,
            elsewhere,
            state_dir,
            tree,
            outside,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

#[tokio::test]
async fn the_refusal_names_the_tree_the_run_declared() {
    let fixture = Fixture::new();

    // The CWD is a tree of its own, and not the workspace. Nothing in this test needs it to be either:
    // it is set so that "the tree that got named" cannot be the CWD by accident (M2b).
    std::env::set_current_dir(&fixture.elsewhere).expect("CWD is settable");

    let execution_id = uuid::Uuid::now_v7();
    let outside = fixture.outside.to_string_lossy().to_string();
    let receipt = Receipt::new(
        execution_id,
        Workspace {
            kind: WorkspaceKind::CommitTree,
            value: fixture.tree.clone(),
        },
        Sandbox {
            regime: SandboxRegime::Container,
            image_digest: "sha256:1692".to_string(),
        },
        vec![ReceiptStep {
            id: "write".to_string(),
            tool: "file_write".to_string(),
            parameters: serde_json::json!({ "path": outside.clone(), "content": "outside\n" }),
            depends_on: Vec::new(),
            declared_effects: DeclaredEffect {
                paths: vec![outside.clone()],
                content_digests: vec![rigorix_engine::receipt::sha256_hex(b"outside\n")],
            },
            expectation: Expectation {
                description: "the write lands outside the named tree".to_string(),
                quality_level: None,
            },
            requires_approval: false,
            timeout_secs: None,
        }],
        BudgetDeclared {
            max_iterations: 4,
            max_tokens: 100,
        },
        rigorix_engine::quality_gates::domain::level::QualityLevel::MergeReady,
    )
    .expect("the fixture carries no credentials");

    let output = run_receipt(
        &fixture.root,
        &receipt,
        RunReceiptConfig {
            state_dir: fixture.state_dir.clone(),
            audit_key: Some("refusal-tree-key".to_string()),
            permission_mode: PermissionMode::WorkspaceWrite,
        },
    )
    .await
    .expect("a refusal inside the run is a record, not an error from the door");

    let step = &output.attestation.steps()[0];
    assert!(
        !step.expectation_met,
        "a write outside the declared tree met nothing: {:?}",
        step.expectation_detail
    );
    let detail = step
        .expectation_detail
        .as_deref()
        .expect("a refused step says why");

    // 1 · the tree the run declared, absolutely, and as *the workspace root*.
    let declared_tree = fixture.root.to_string_lossy().to_string();
    assert!(
        detail.contains(&format!("workspace root '{declared_tree}'")),
        "the refusal names the tree it checked ({declared_tree}): {detail}"
    );
    // 2 · the path that was refused.
    assert!(
        detail.contains(&outside),
        "and the path it refused ({outside}): {detail}"
    );
    // 3 · not the caller's directory, in either spelling.
    assert!(
        !detail.contains("workspace root '.'"),
        "the refusal is about a tree, not about a dot: {detail}"
    );
    assert!(
        !detail.contains(&format!(
            "workspace root '{}'",
            fixture.elsewhere.to_string_lossy()
        )),
        "and the root it names is not the process's directory ({}): {detail}",
        fixture.elsewhere.display()
    );
    assert!(
        !fixture.outside.is_file(),
        "the refused write did not happen"
    );
    let _ = std::env::set_current_dir(env!("CARGO_MANIFEST_DIR"));
}
