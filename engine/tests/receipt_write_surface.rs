#![cfg(not(feature = "portable"))]
//! What a receipt that writes can say about the write (#1686, #1689 — epic #1684).
//!
//! Two tests, and the second is why the first is not vacuous:
//!
//! 1. **the effect is the write.** One `file_write` step in the named tree. The record must carry the
//!    path with a content digest read from the file, attributed to that step, and its met claim must
//!    agree with the file system — with exactly one task result behind it.
//! 2. **the effect is not the prose.** One step whose *output* names a path it did not write. No
//!    effect may be recorded. Before #1686 this was the shape of every observation: `file_write`
//!    reported `"Wrote N bytes to <path>"`, and the engine parsed that sentence — with an extension
//!    list that has no `.txt` and no right-hand boundary, so `notes.cpp` was recorded as `notes.c`.
//!
//! The first test sets the process CWD to the workspace, because that is where `file_write` resolves
//! a relative path today (`write_base()`, `execution_engine/.../tools.rs:1175`; the base decision is
//! ADR-027, parked, and this file does not touch it). The second uses absolute paths and never
//! depends on the CWD, so the two can run in either order and in the same process.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use rigorix_engine::permission::domain::PermissionMode;
use rigorix_engine::receipt::{
    BudgetDeclared, DeclaredEffect, Expectation, Receipt, ReceiptStep, RunReceiptConfig,
    Sandbox, SandboxRegime, Workspace, WorkspaceKind, run_receipt,
};

const MARKER: &str = "marker.txt";
const CONTENT: &str = "written by the receipt\n";
/// A sentence of the shape `file_write` itself emits, in a file that only gets read.
const PROSE: &str = "Wrote 25 bytes to phantom.rs\n";

struct Fixture {
    base: PathBuf,
    root: PathBuf,
    state_dir: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!(
            "rigorix-write-surface-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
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
                .output()
                .expect("git runs");
            assert!(
                out.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        git(&["init", "-q"]);
        git(&["add", "README.md"]);
        git(&[
            "-c",
            "user.email=test@example.com",
            "-c",
            "user.name=test",
            "commit",
            "-q",
            "-m",
            "fixture",
        ]);
        Self {
            base,
            root,
            state_dir,
        }
    }

    fn tree(&self) -> String {
        #[allow(clippy::disallowed_types)]
        let out = std::process::Command::new("git")
            .args(["rev-parse", "HEAD^{tree}"])
            .current_dir(&self.root)
            .output()
            .expect("git runs");
        assert!(out.status.success(), "rev-parse failed");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn root(&self) -> &Path {
        &self.root
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn config(fixture: &Fixture) -> RunReceiptConfig {
    RunReceiptConfig {
        state_dir: fixture.state_dir.clone(),
        audit_key: Some("receipt-write-key".to_string()),
        permission_mode: PermissionMode::WorkspaceWrite,
    }
}

fn step(id: &str, tool: &str, parameters: serde_json::Value, declared: &str) -> ReceiptStep {
    ReceiptStep {
        id: id.to_string(),
        tool: tool.to_string(),
        parameters,
        depends_on: Vec::new(),
        declared_effects: DeclaredEffect {
            paths: vec![declared.to_string()],
            content_digests: vec![rigorix_engine::receipt::sha256_hex(CONTENT.as_bytes())],
        },
        expectation: Expectation {
            description: format!("{id} touches {declared}"),
            quality_level: None,
        },
        requires_approval: false,
        timeout_secs: None,
    }
}

fn receipt(tree: &str, execution_id: uuid::Uuid, steps: Vec<ReceiptStep>) -> Receipt {
    Receipt::new(
        execution_id,
        Workspace {
            kind: WorkspaceKind::CommitTree,
            value: tree.to_string(),
        },
        Sandbox {
            regime: SandboxRegime::Container,
            image_digest: "sha256:1686".to_string(),
        },
        steps,
        BudgetDeclared {
            max_iterations: 4,
            max_tokens: 100,
        },
        rigorix_engine::quality_gates::domain::level::QualityLevel::MergeReady,
    )
    .expect("the fixture carries no credentials")
}

/// The four assertions the epic's surface test was missing (#1689 AC1), plus the attribution #1686
/// AC1 asks for.
#[tokio::test]
async fn a_receipt_that_writes_observes_the_file_it_declared() {
    let fixture = Fixture::new();
    let execution_id = uuid::Uuid::now_v7();
    let receipt = receipt(
        &fixture.tree(),
        execution_id,
        vec![step(
            "write",
            "file_write",
            serde_json::json!({ "path": MARKER, "content": CONTENT }),
            MARKER,
        )],
    );

    // The write resolves against the process CWD; the base decision is ADR-027's and stays parked.
    // One test in this file flips it, and it is this one.
    std::env::set_current_dir(fixture.root()).expect("CWD is settable");

    let output = run_receipt(fixture.root(), &receipt, config(&fixture))
        .await
        .expect("a receipt over this workspace must be accepted");

    // 1 · the file, with the declared content. The record is checked against the file system, not
    //     against its own claim.
    let written = std::fs::read_to_string(fixture.root().join(MARKER))
        .expect("the step declared this file and the run says it succeeded");
    assert_eq!(written, CONTENT, "the file holds what the step declared");

    // 2 · exactly one task result for that step. The attestation's `observed_iterations` is the
    //     count the builder was given (`AttestationBuilder::build(task_results.len(), …)`), so this
    //     is the record's own statement, not a second reading of the file system.
    assert_eq!(
        output.attestation.budget().observed_iterations,
        1,
        "one declared step, one task result — the number the record carries"
    );
    assert_eq!(
        output.attestation.steps().len(),
        1,
        "and exactly one observed step"
    );

    let observed = &output.attestation.steps()[0];
    assert_eq!(observed.step_id, "write");

    // 3 · the met claim equals what the file system says.
    assert!(
        observed.expectation_met,
        "the declared effect is in the named tree: {:?}",
        observed.expectation_detail
    );

    // 4 · the observed effect names the path, with a digest taken from the file.
    assert_eq!(
        observed
            .observed_effects
            .iter()
            .map(|e| e.path.as_str())
            .collect::<Vec<_>>(),
        vec![MARKER],
        "the step's own set carries the path it wrote (#1686 AC1)"
    );
    assert_eq!(
        observed.observed_effects[0].content_digest,
        rigorix_engine::receipt::sha256_hex(CONTENT.as_bytes()),
        "and the digest is the bytes that are there, not a digest of the step's sentence"
    );
    // The run-level set says the same thing, so a consumer reading either agrees.
    assert_eq!(
        output
            .attestation
            .observed_effects()
            .iter()
            .map(|e| e.path.as_str())
            .collect::<Vec<_>>(),
        vec![MARKER],
        "the run's set carries the path too"
    );
    assert!(
        output.attestation.undeclared_writes().is_empty(),
        "the declaration covered everything the run touched: {:?}",
        output.attestation.undeclared_writes()
    );
}

/// The negative control (#1686 AC2, #1689 AC2): a step whose **output** names a path it did not
/// write records no effect, and its expectation is not met.
///
/// This is #1680's phantom row turned into an assertion. The prose here is the exact sentence
/// `file_write` emits, in a file that is only read, so any engine that parses output can be caught:
/// before #1686 the audit envelope's `file_paths` was a regex over that sentence and no effect was
/// ever attributed; the two must never trade places again.
#[tokio::test]
async fn a_step_whose_prose_names_a_path_it_did_not_write_records_no_effect() {
    let fixture = Fixture::new();
    let prose = fixture.root().join("prose.txt");
    std::fs::write(&prose, PROSE).expect("the prose file");
    // Absolute, so this test does not depend on the process CWD the other test sets.
    let prose_path = prose.to_string_lossy().to_string();

    let execution_id = uuid::Uuid::now_v7();
    let mut declared = step(
        "read",
        "file_read",
        serde_json::json!({ "path": prose_path }),
        "phantom.rs",
    );
    // The declared digest is irrelevant here: the file it names is not supposed to exist at all.
    declared.declared_effects.content_digests = vec![rigorix_engine::receipt::sha256_hex(b"never")];
    let receipt = receipt(&fixture.tree(), execution_id, vec![declared]);

    let output = run_receipt(fixture.root(), &receipt, config(&fixture))
        .await
        .expect("a receipt over this workspace must be accepted");

    assert!(
        !fixture.root().join("phantom.rs").exists(),
        "the fixture must not write the path its prose names"
    );


    let observed = &output.attestation.steps()[0];

    // The signed envelope beside the attestation must not carry the sentence either. Its `file_paths`
    // was a regex over `task_results[].output` until #1686, so this file's prose became a claim about
    // what the run wrote, in a record that is signed and shipped (#1680).
    let envelope = std::fs::read_to_string(
        fixture
            .state_dir
            .join("audit")
            .join(format!("{execution_id}.json")),
    )
    .expect("the run's audit envelope is written beside its attestation");
    let value: serde_json::Value = serde_json::from_str(&envelope).expect("the envelope is json");
    // Absent and empty are the same claim here — the envelope skips an empty list — and both are
    // "this run listed no paths", which is the fact. What must not appear is a path.
    let listed = value
        .get("file_paths")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        listed.is_empty(),
        "the envelope lists no paths for a step that wrote none: {listed:?}"
    );
    assert!(
        !envelope.contains("phantom.rs"),
        "and the prose it read is not in the signed record: {envelope}"
    );

    assert_eq!(
        observed.observed_effects,
        vec![],
        "prose is not an effect: the step wrote nothing, so the record says nothing was written"
    );
    assert_eq!(
        output.attestation.observed_effects(),
        &[],
        "and the run's set does not inherit the sentence either"
    );
    // The claim is #1687's rule: still what this test exists to keep true.
    assert!(
        !observed.expectation_met,
        "a declared effect that is not in the tree is not a met expectation: {observed:?}"
    );
    // And the reason must be the declaration, not a tool that never ran: the sentence names the tree
    // it looked in, which is the only thing that lets a caller act on it (#1687 AC1).
    let detail = observed.expectation_detail.clone().unwrap_or_default();
    assert!(
        detail.contains(&fixture.root().to_string_lossy().to_string()),
        "the detail names the tree the receipt named: {detail:?}"
    );
}
