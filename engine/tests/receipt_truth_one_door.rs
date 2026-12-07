#![cfg(not(feature = "portable"))]
//! One door, four sentences (#1685, epic #1684).
//!
//! `receipt::run_receipt` is the published door a host knocks on. Three different attestation
//! sentences were measured through it on three different machines (#1676, the harness's store, and
//! #1680), and no test in this repository ran a **write** through it at all — which is why all three
//! shipped. This file runs one and prints what the record says.
//!
//! The process CWD is the variable the first two cases turn: `file_write` resolves a caller path
//! against `write_base()`, which is the process CWD (`execution_engine/.../tools.rs:1175`), not the
//! workspace the receipt named. This file therefore holds **exactly one test**: a second `#[test]` in
//! the same binary would race the `set_current_dir` below.
//!
//! What this file asserts is the epic's rule, not today's behaviour: the record may claim only what
//! it observed in the tree the receipt named. It is red on the day it is written, and the failure
//! names which of the sentences it produced.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use rigorix_engine::permission::domain::PermissionMode;
use rigorix_engine::receipt::{
    BudgetDeclared, DeclaredEffect, Expectation, Receipt, ReceiptStep, RunReceiptConfig,
    Sandbox, SandboxRegime, Workspace, WorkspaceKind, run_receipt,
};

const MARKER: &str = "marker.txt";
const CONTENT: &str = "written by the receipt\n";

/// A temp git workspace with a state directory beside it, plus a third directory to stand in for
/// "the wrong tree".
struct Fixture {
    base: PathBuf,
    root: PathBuf,
    state_dir: PathBuf,
    elsewhere: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!(
            "rigorix-one-door-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let root = base.join("workspace");
        let state_dir = base.join("state");
        let elsewhere = base.join("elsewhere");
        for dir in [&root, &state_dir, &elsewhere] {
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
            elsewhere,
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
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // Guardian blocks `rm -rf`; delete contents, then the directories.
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// One receipt with one `file_write` step that declares the file it writes.
fn receipt_for(
    tree: &str,
    execution_id: uuid::Uuid,
    path: &str,
    requires_approval: bool,
) -> Receipt {
    Receipt::new(
        execution_id,
        Workspace {
            kind: WorkspaceKind::CommitTree,
            value: tree.to_string(),
        },
        Sandbox {
            regime: SandboxRegime::Container,
            image_digest: "sha256:1684".to_string(),
        },
        vec![ReceiptStep {
            id: "write".to_string(),
            tool: "file_write".to_string(),
            parameters: serde_json::json!({ "path": path, "content": CONTENT }),
            depends_on: Vec::new(),
            declared_effects: DeclaredEffect {
                paths: vec![path.to_string()],
                content_digests: vec![rigorix_engine::receipt::sha256_hex(CONTENT.as_bytes())],
            },
            expectation: Expectation {
                description: "writes the marker".to_string(),
                quality_level: None,
            },
            requires_approval,
            timeout_secs: None,
        }],
        BudgetDeclared {
            max_iterations: 4,
            max_tokens: 100,
        },
        rigorix_engine::quality_gates::domain::level::QualityLevel::MergeReady,
    )
    .expect("the fixture carries no credentials")
}

fn config(fixture: &Fixture) -> RunReceiptConfig {
    RunReceiptConfig {
        state_dir: fixture.state_dir.clone(),
        audit_key: Some("receipt-truth-key".to_string()),
        permission_mode: PermissionMode::WorkspaceWrite,
    }
}

/// What the record said, verbatim, for one run.
struct Sentence {
    label: &'static str,
    met: bool,
    detail: Option<String>,
    effects: Vec<String>,
    status: String,
    in_named_tree: bool,
    in_process_cwd: bool,
}

impl Sentence {
    fn render(&self) -> String {
        format!(
            "{}: expectation_met={} detail={:?} observed_effects={:?} status={} \
             file_in_named_tree={} file_in_process_cwd={}",
            self.label,
            self.met,
            self.detail,
            self.effects,
            self.status,
            self.in_named_tree,
            self.in_process_cwd
        )
    }
}

/// Read the terminal status the run persisted (`<state_dir>/<execution_id>.json`).
fn persisted_status(state_dir: &Path, execution_id: uuid::Uuid) -> String {
    let path = state_dir.join(format!("{execution_id}.json"));
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("the run wrote no state at {}: {e}", path.display()));
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("state is json");
    value["status"].as_str().unwrap_or("<none>").to_string()
}

#[tokio::test]
async fn one_door_says_what_it_observed_in_the_tree_the_receipt_named() {
    let fixture = Fixture::new();
    let tree = fixture.tree();
    let mut sentences: Vec<Sentence> = Vec::new();

    // ── A · the write step from a process CWD that is NOT the workspace (#1676's shape) ──
    std::env::set_current_dir(&fixture.elsewhere).expect("CWD is settable");
    let id_a = uuid::Uuid::now_v7();
    let receipt_a = receipt_for(&tree, id_a, MARKER, false);
    let out_a = run_receipt(&fixture.root, &receipt_a, config(&fixture))
        .await
        .expect("a receipt over this workspace must be accepted");
    let step_a = out_a
        .attestation
        .steps()
        .iter()
        .find(|s| s.step_id == "write")
        .expect("the attestation answers the step it was given");
    sentences.push(Sentence {
        label: "A · CWD ≠ workspace",
        met: step_a.expectation_met,
        detail: step_a.expectation_detail.clone(),
        effects: step_a
            .observed_effects
            .iter()
            .map(|e| e.path.clone())
            .collect(),
        status: persisted_status(&fixture.state_dir, id_a),
        in_named_tree: fixture.root.join(MARKER).exists(),
        in_process_cwd: fixture.elsewhere.join(MARKER).exists(),
    });

    // ── B · the control: the same receipt, the process CWD IS the workspace ──
    std::env::set_current_dir(&fixture.root).expect("CWD is settable");
    let id_b = uuid::Uuid::now_v7();
    let receipt_b = receipt_for(&tree, id_b, MARKER, false);
    let out_b = run_receipt(&fixture.root, &receipt_b, config(&fixture))
        .await
        .expect("a receipt over this workspace must be accepted");
    let step_b = out_b
        .attestation
        .steps()
        .iter()
        .find(|s| s.step_id == "write")
        .expect("the attestation answers the step it was given");
    sentences.push(Sentence {
        label: "B · CWD == workspace",
        met: step_b.expectation_met,
        detail: step_b.expectation_detail.clone(),
        effects: step_b
            .observed_effects
            .iter()
            .map(|e| e.path.clone())
            .collect(),
        status: persisted_status(&fixture.state_dir, id_b),
        in_named_tree: fixture.root.join(MARKER).exists(),
        in_process_cwd: fixture.root.join(MARKER).exists(),
    });

    // ── C · the harness probe's shape: an absolute path outside the named tree ──
    // The harness ran `file_write /workspace/probe-abs.txt` from a process whose CWD was not
    // `/workspace`. Resolved against the CWD that is an absolute path *outside* the base, which the
    // permission enforcer decides on (#1493).
    let outside = fixture.elsewhere.join("probe-abs.txt");
    let id_c = uuid::Uuid::now_v7();
    let receipt_c = receipt_for(&tree, id_c, &outside.to_string_lossy(), false);
    let run_c = run_receipt(&fixture.root, &receipt_c, config(&fixture)).await;
    match run_c {
        Ok(out_c) => {
            let step_c = out_c
                .attestation
                .steps()
                .iter()
                .find(|s| s.step_id == "write")
                .expect("the attestation answers the step it was given");
            sentences.push(Sentence {
                label: "C · absolute path outside the named tree",
                met: step_c.expectation_met,
                detail: step_c.expectation_detail.clone(),
                effects: step_c
                    .observed_effects
                    .iter()
                    .map(|e| e.path.clone())
                    .collect(),
                status: persisted_status(&fixture.state_dir, id_c),
                in_named_tree: fixture.root.join("probe-abs.txt").exists(),
                in_process_cwd: outside.exists(),
            });
        }
        Err(error) => {
            println!("C · absolute path outside the named tree: refused — {error}");
        }
    }

    // ── D · the step requires approval: what does the door answer before anything ran? ──
    let id_d = uuid::Uuid::now_v7();
    let receipt_d = receipt_for(&tree, id_d, "approved.txt", true);
    let run_d = run_receipt(&fixture.root, &receipt_d, config(&fixture)).await;
    match run_d {
        Ok(out_d) => {
            let step_d = out_d
                .attestation
                .steps()
                .iter()
                .find(|s| s.step_id == "write")
                .expect("the attestation answers the step it was given");
            sentences.push(Sentence {
                label: "D · requires_approval",
                met: step_d.expectation_met,
                detail: step_d.expectation_detail.clone(),
                effects: step_d
                    .observed_effects
                    .iter()
                    .map(|e| e.path.clone())
                    .collect(),
                status: persisted_status(&fixture.state_dir, id_d),
                in_named_tree: fixture.root.join("approved.txt").exists(),
                in_process_cwd: fixture.root.join("approved.txt").exists(),
            });
        }
        Err(error) => {
            println!("D · requires_approval: refused — {error}");
        }
    }

    for sentence in &sentences {
        println!("{}", sentence.render());
    }

    // The sealed bytes, as any verifier reads them — not the value the builder returned.
    for (label, id) in [
        ("A", id_a),
        ("B", id_b),
        ("C", id_c),
        ("D", id_d),
    ] {
        let path = fixture
            .state_dir
            .join("attestations")
            .join(format!("{id}.json"));
        match std::fs::read_to_string(&path) {
            Ok(bytes) => println!("{label} · sealed bytes: {bytes}"),
            Err(e) => println!("{label} · no sealed bytes at {}: {e}", path.display()),
        }
    }

    // ── The measurement this phase exists for ──
    // The two runs differ in something the record can see, so the CWD is the variable that matters
    // for the sentence a host reads after a write.
    assert_ne!(
        sentences[0].effects, sentences[1].effects,
        "the two runs must not record the same effects; if they do, the CWD is not the variable\n\
         A: {}\nB: {}",
        sentences[0].render(),
        sentences[1].render()
    );

    // ── The epic's rule, which is what this test is for ──
    // A · the write landed in the process CWD. The tree the receipt named is empty. The record may
    // not report a met expectation, and the detail has to name the tree so a caller can act.
    let a = &sentences[0];
    println!("A · the file is in the process CWD: {}", a.in_process_cwd);
    assert!(
        !a.in_named_tree,
        "the fixture is meant to reproduce the wrong-tree write: {}",
        a.render()
    );
    assert!(
        !a.met,
        "a declared effect that was not observed in the named tree must not be a met expectation\n{}",
        a.render()
    );
    let detail = a.detail.clone().unwrap_or_default();
    assert!(
        detail.contains(&fixture.root.to_string_lossy().to_string()),
        "the detail must name the tree it looked in, so a caller can act: {detail:?}"
    );
    // B · the control: the same receipt with the CWD in the tree still says what it did.
    let b = &sentences[1];
    assert!(
        b.met,
        "the control must stay met, or the claim is vacuous in the other direction\n{}",
        b.render()
    );
    assert_eq!(
        b.effects,
        vec![MARKER.to_string()],
        "the write observed in the named tree is recorded there\n{}",
        b.render()
    );
}