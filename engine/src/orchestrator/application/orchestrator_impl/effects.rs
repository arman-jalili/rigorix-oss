//! What the run wrote, observed while it ran (#1570, ADR-024 §4).
//!
//! The receipt declares, per step, the paths it may touch and their content digests. This module
//! collects the other half: the paths that actually changed, and a digest of what was there when the
//! record was sealed.
//!
//! # Two sets, because one of them is always sound
//!
//! - **The run's set** is taken around the whole execution: a snapshot before `execute_graph` and one
//!   after. It answers "what did this run write" with no attribution claim, which is what settles a
//!   dispute.
//! - **A step's set** is taken from its own window — the interval between the `Running` and terminal
//!   transitions the executor publishes — and it is exact **only** when that window intersects no
//!   other step's. On a frontier (`depends_on`, #1526) the windows overlap, and what the engine can
//!   honestly say is that the paths in the overlap belong to the steps that shared it. Those steps
//!   carry the union and name the overlap, rather than one of them being credited with another's
//!   writes.
//!
//! # The oracle is the tree's, and its limits are the ones it documents
//!
//! `GitDiffEffectOracle` reports **paths**, not content, and its baseline is per snapshot rather than
//! per commit (`approval/infrastructure/effect_scope.rs:48-67`). The content digests here are taken
//! by this module, on the paths the oracle found, at seal time.
//!
//! # Cost
//!
//! Each snapshot is three `git` invocations, and the callback runs inside the dispatch loop. A
//! sequential runbook pays two snapshots per step; a frontier pays them concurrently, which is why
//! the callback does no I/O beyond the snapshot itself.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::approval::infrastructure::effect_scope::{ChangeSnapshot, GitDiffEffectOracle};
use crate::execution_engine::application::service::ExecutionProgress;
use crate::execution_engine::domain::parallel_executor::NodeStatus;
use crate::receipt::ObservedEffect;

/// One node's observation window.
#[derive(Debug)]
struct Window {
    name: String,
    start: Instant,
    end: Option<Instant>,
    opened: Option<ChangeSnapshot>,
    paths: Vec<String>,
}

/// What the run wrote, per step and as a whole.
#[derive(Debug, Default)]
pub(super) struct Observations {
    /// The run's net changed paths, with a digest of each file's bytes at seal time.
    pub run: Vec<ObservedEffect>,
    /// Per step id: the paths attributable to it, and the steps it shared its window with.
    pub per_step: BTreeMap<String, StepObservation>,
}

/// One step's observed set, and whether it is exact.
#[derive(Debug, Default, Clone)]
pub(super) struct StepObservation {
    /// The paths attributable to the step — exact when `concurrent_with` is empty.
    pub paths: Vec<String>,
    /// The steps whose windows intersected this one's, so the set above is a union. Empty means the
    /// attribution is exact.
    pub concurrent_with: Vec<String>,
}

/// Records effect snapshots while the graph runs.
pub(super) struct EffectRecorder {
    root: PathBuf,
    execution_id: uuid::Uuid,
    oracle: GitDiffEffectOracle,
    before: ChangeSnapshot,
    windows: Mutex<Vec<Window>>,
}

impl EffectRecorder {
    /// Take the baseline snapshot and start recording `execution_id`.
    ///
    /// A repository that `git` cannot read yields an empty baseline: the run is not failed over an
    /// effect observation, but the observation then says nothing rather than inventing a clean tree.
    pub(super) fn new(root: impl Into<PathBuf>, execution_id: uuid::Uuid) -> Self {
        let root = root.into();
        let oracle = GitDiffEffectOracle;
        let before = oracle.snapshot(&root).unwrap_or_default();
        Self {
            root,
            execution_id,
            oracle,
            before,
            windows: Mutex::new(Vec::new()),
        }
    }

    /// The callback the executor publishes each node's transitions to.
    ///
    /// Progress for another execution is ignored: `on_progress` has no removal, so a long-lived host
    /// accumulates callbacks, and the cheap thing to do about that is to make each one a no-op for
    /// every run but its own.
    pub(super) fn callback(self: &Arc<Self>) -> Box<dyn Fn(ExecutionProgress) + Send + Sync> {
        let recorder = Arc::clone(self);
        Box::new(move |progress: ExecutionProgress| {
            if progress.dag_id != recorder.execution_id {
                return;
            }
            recorder.record(progress);
        })
    }

    fn record(&self, progress: ExecutionProgress) {
        let name = progress.state.node_name.clone();
        let Ok(mut windows) = self.windows.lock() else {
            return;
        };
        match progress.state.status {
            NodeStatus::Running => {
                // A retry re-enters Running: keep the earliest start and the latest snapshot, so the
                // window covers everything the step did rather than only its last attempt.
                if let Some(window) = windows.iter_mut().find(|w| w.name == name) {
                    window.opened = self
                        .oracle
                        .snapshot(&self.root)
                        .ok()
                        .or(window.opened.take());
                    return;
                }
                windows.push(Window {
                    name,
                    start: Instant::now(),
                    end: None,
                    opened: self.oracle.snapshot(&self.root).ok(),
                    paths: Vec::new(),
                });
            }
            // Every non-`Running` status closes the window. The set is listed rather than caught by
            // a wildcard so a new lifecycle value is a compile error here instead of a window that
            // never closes and a step with no observation.
            NodeStatus::Completed
            | NodeStatus::Failed
            | NodeStatus::Skipped
            | NodeStatus::AwaitingApproval
            | NodeStatus::IntentMismatch
            | NodeStatus::Pending
            | NodeStatus::Ready => {
                let Some(window) = windows.iter_mut().find(|w| w.name == name) else {
                    return;
                };
                window.end = Some(Instant::now());
                if let (Some(opened), Ok(after)) =
                    (window.opened.take(), self.oracle.snapshot(&self.root))
                {
                    window.paths = self.oracle.diff(&opened, &after);
                }
            }
        }
    }

    /// Close the observation: the run's set, the per-step sets, and who shared a window with whom.
    pub(super) fn finish(&self, receipt: &crate::receipt::Receipt) -> Observations {
        let after = self.oracle.snapshot(&self.root).unwrap_or_default();
        let run_paths = self.oracle.diff(&self.before, &after);

        let windows = self
            .windows
            .lock()
            .map(|w| {
                w.iter()
                    .map(|window| {
                        (
                            window.name.clone(),
                            window.start,
                            window.end.unwrap_or_else(Instant::now),
                            window.paths.clone(),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let digests = self.content_digests(&run_paths);

        let mut per_step: BTreeMap<String, StepObservation> = BTreeMap::new();
        for (index, (name, start, end, paths)) in windows.iter().enumerate() {
            let mut concurrent = Vec::new();
            let mut union: BTreeSet<String> = paths.iter().cloned().collect();
            for (other_index, (other_name, other_start, other_end, other_paths)) in
                windows.iter().enumerate()
            {
                if other_index == index {
                    continue;
                }
                if other_start <= end && start <= other_end {
                    concurrent.push(other_name.clone());
                    union.extend(other_paths.iter().cloned());
                }
            }
            concurrent.sort();
            per_step.insert(
                name.clone(),
                StepObservation {
                    paths: union.into_iter().collect(),
                    concurrent_with: concurrent,
                },
            );
        }

        let run = run_paths
            .iter()
            .map(|path| ObservedEffect {
                path: path.clone(),
                content_digest: digests.get(path).cloned().unwrap_or_default(),
            })
            .collect();

        // A receipt step whose node never ran has no window; its set is empty and the expectation is
        // reported by the caller, which is where "no result for this step" already lives.
        for step in &receipt.steps {
            per_step.entry(step.id.clone()).or_default();
        }

        Observations { run, per_step }
    }

    /// A digest per path, read through the same discipline the engine's writers use.
    ///
    /// An empty digest means the file could not be read at seal time — deleted since the snapshot, or
    /// reached through a symlinked component, which is refused rather than followed. It never means
    /// "the digest of empty bytes", because that would be a fact the engine did not observe.
    fn content_digests(&self, paths: &[String]) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for path in paths {
            if let Ok(bytes) = read_without_following_links(&self.root, path) {
                out.insert(path.clone(), crate::receipt::sha256_hex(&bytes));
            }
        }
        out
    }
}

/// A declared effect that the tree the receipt named does not show (#1687).
///
/// The declaration says "after this step, this path holds this digest". Whether that is true is a fact
/// about the **named tree**, and it is not the same fact as "the recorder saw a change": a step can
/// write a file that was already there with the content it declared (no delta, still satisfied), and a
/// step can report success and write nothing at all (a delta of zero, not satisfied). The delta answers
/// "what changed"; this answers "what the declaration promised".
#[derive(Debug, Clone)]
pub(super) struct DeclaredGap {
    /// The declared path.
    pub path: String,
    /// The declared digest, when the receipt gave one.
    pub declared_digest: Option<String>,
    /// The digest in the named tree, when the path is there at all.
    pub observed_digest: Option<String>,
    /// Where the path was found instead — the process's own base, when it is not the tree.
    ///
    /// The engine reports it and does not follow it: the write landed there because `write_base()` is
    /// the process CWD, which is ADR-027's question (parked), not this record's.
    pub elsewhere: Option<std::path::PathBuf>,
}

impl DeclaredGap {
    /// The sentence a caller can act on: the tree that was looked in, the path, and where it is.
    pub(super) fn sentence(&self, tree: &Path) -> String {
        let head = format!(
            "declared effect '{}' was not observed in the tree this receipt named ({})",
            self.path,
            tree.display()
        );
        match (&self.observed_digest, &self.elsewhere) {
            (Some(observed), _) => format!(
                "{head}: {} is there with digest {observed}, not the declared {}",
                self.path,
                self.declared_digest.as_deref().unwrap_or("(none)")
            ),
            (None, Some(path)) => format!("{head}; it is at {}, outside that tree", path.display()),
            (None, None) => format!("{head}; it is not in that tree"),
        }
    }
}

/// Which declared effects the named tree does not satisfy.
///
/// A declared path that is absolute and outside `root` can never be observed in the tree, so it is
/// always a gap: the receipt names one tree and the declaration names a file in another.
pub(super) fn declared_gaps(
    root: &Path,
    declared: &crate::receipt::DeclaredEffect,
) -> Vec<DeclaredGap> {
    let cwd = std::env::current_dir().ok();
    let mut gaps = Vec::new();
    for (index, path) in declared.paths.iter().enumerate() {
        let declared_digest = declared
            .content_digests
            .get(index)
            .filter(|d| !d.is_empty())
            .cloned();
        let as_path = Path::new(path);
        let relative_to_tree = if as_path.is_absolute() {
            as_path.strip_prefix(root).ok().map(|p| p.to_path_buf())
        } else {
            Some(as_path.to_path_buf())
        };
        let observed = relative_to_tree.as_deref().and_then(|relative| {
            let relative = relative.to_string_lossy().to_string();
            read_without_following_links(root, &relative)
                .ok()
                .map(|bytes| crate::receipt::sha256_hex(&bytes))
        });
        let satisfied = match (&observed, &declared_digest) {
            (Some(observed), Some(declared)) => observed == declared,
            (Some(_), None) => true,
            (None, _) => false,
        };
        if satisfied {
            continue;
        }
        let elsewhere = cwd.as_ref().and_then(|cwd| {
            if cwd == root {
                return None;
            }
            let candidate = if as_path.is_absolute() {
                as_path.to_path_buf()
            } else {
                cwd.join(as_path)
            };
            (candidate != root.join(as_path) && candidate.exists()).then_some(candidate)
        });
        gaps.push(DeclaredGap {
            path: path.clone(),
            declared_digest,
            observed_digest: observed,
            elsewhere,
        });
    }
    gaps
}

/// Read `relative` under `root`, refusing a symlinked component.
///
/// The write path uses `fs_at`'s handle-relative walk; this is the read that answers "what is in the
/// file the run left", and it must not follow a link out of the workspace to do it.
fn read_without_following_links(root: &Path, relative: &str) -> std::io::Result<Vec<u8>> {
    let relative = Path::new(relative);
    let mut current = root.to_path_buf();
    let components: Vec<_> = relative.components().collect();
    for (index, component) in components.iter().enumerate() {
        current.push(component.as_os_str());
        let metadata = std::fs::symlink_metadata(&current)?;
        if metadata.file_type().is_symlink() && index + 1 < components.len() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("{} is a symlinked component", current.display()),
            ));
        }
    }
    std::fs::read(&current)
}

/// What one step of the declaration did, as the caller measured it (#1691).
///
/// The fresh path has task results and the resume path has node states. Both answer the same two
/// questions — did the step run, and did it succeed — and the seal has to be indifferent to which
/// door the answer came through, or one run gets two records. So the shape they agree on is this
/// one, and the seal is written against it.
pub(super) struct StepOutcome<'a> {
    /// The step's id, as the declaration spells it.
    pub name: &'a str,
    /// What the engine recorded for it.
    pub status: crate::orchestrator::domain::record::TaskStatus,
    /// The failure's own words, when there is a failure.
    pub error: Option<&'a str>,
}

/// What the seal may say about effects, and — importantly — what it may not (#1691).
///
/// A `None` here used to mean two different things: "the recorder measured nothing" and "there was no
/// recorder". A record cannot tell those apart and a reader cannot ask, so a resumed run would have
/// shown a met step beside an empty set with nothing to explain it — #1676's shape. The variant names
/// which it is, and the second carries the sentence the record must repeat.
pub(super) enum EffectObservation<'a> {
    /// A recorder measured the run's windows.
    Recorded(&'a Observations),
    /// No recorder saw this run: the record carries no effect sets, and says why.
    NotRecorded {
        /// The sentence this step's record repeats, so the absence is named where it is read.
        reason: &'static str,
    },
}

impl EffectObservation<'_> {
    /// The run-level set. Empty when nothing observed it, which the `reason` explains.
    pub(super) fn run_set(&self) -> Vec<crate::receipt::ObservedEffect> {
        match self {
            Self::Recorded(o) => o.run.clone(),
            Self::NotRecorded { .. } => Vec::new(),
        }
    }

    /// The paths attributable to one step.
    pub(super) fn per_step(&self, step_id: &str) -> Vec<String> {
        match self {
            Self::Recorded(o) => o
                .per_step
                .get(step_id)
                .map(|step| step.paths.clone())
                .unwrap_or_default(),
            Self::NotRecorded { .. } => Vec::new(),
        }
    }

    /// The steps one step's window was shared with, so its set is a union.
    pub(super) fn concurrent_with(&self, step_id: &str) -> Vec<String> {
        match self {
            Self::Recorded(o) => o
                .per_step
                .get(step_id)
                .map(|step| step.concurrent_with.clone())
                .unwrap_or_default(),
            Self::NotRecorded { .. } => Vec::new(),
        }
    }

    /// Why there is no effect set, when there is none.
    pub(super) fn reason(&self) -> Option<&'static str> {
        match self {
            Self::Recorded(_) => None,
            Self::NotRecorded { reason } => Some(reason),
        }
    }
}
