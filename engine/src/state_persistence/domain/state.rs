//! ExecutionState, NodeState, ExecutionStatus, and NodeStatus domain entities.
//!
//! @canonical .pi/architecture/modules/state-persistence.md#state
//! Implements: Contract Freeze — ExecutionState aggregate with node_states
//! Issue: issue-contract-freeze
//!
//! Defines the serializable snapshot of an entire execution: overall status,
//! timing, per-node state (status, output, errors, retries, duration), and
//! a symbol graph hash for replay determinism.
//!
//! # Contract (Frozen)
//! - `ExecutionState` is the root aggregate for execution snapshots
//! - `NodeState` tracks individual DAG node lifecycle
//! - `NodeStatus` and `ExecutionStatus` enums define the lifecycle state machine
//! - All fields are public for direct access by application services
//! - Construction happens via constructors or StateManager initialisation

use chrono::{DateTime, Utc};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::error::StateError;

// ---------------------------------------------------------------------------
// Execution Status
// ---------------------------------------------------------------------------

/// Overall status of an execution.
///
/// Represents the lifecycle state of the entire execution:
/// - `Pending`: Execution created but not yet started
/// - `Running`: Execution is actively running nodes
/// - `Completed`: All nodes completed successfully
/// - `Failed`: Execution terminated with an unrecoverable error
/// - `Cancelled`: Execution was cancelled (user-initiated or graceful shutdown)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ExecutionStatus {
    /// Execution created but not yet started.
    #[default]
    Pending,
    /// Execution is actively running nodes.
    Running,
    /// All nodes completed successfully.
    Completed,
    /// Execution terminated with an unrecoverable error.
    Failed,
    /// Execution was cancelled (user-initiated or graceful shutdown).
    Cancelled,
}

impl ExecutionStatus {
    /// Returns true if this status represents a terminal state.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            ExecutionStatus::Completed | ExecutionStatus::Failed | ExecutionStatus::Cancelled
        )
    }

    /// Returns true if this status represents an error/failure condition.
    pub fn is_error(&self) -> bool {
        matches!(self, ExecutionStatus::Failed)
    }

    /// Returns the canonical snake_case name of this status variant.
    pub fn as_str(&self) -> &'static str {
        match self {
            ExecutionStatus::Pending => "pending",
            ExecutionStatus::Running => "running",
            ExecutionStatus::Completed => "completed",
            ExecutionStatus::Failed => "failed",
            ExecutionStatus::Cancelled => "cancelled",
        }
    }
}

// ---------------------------------------------------------------------------
// Per-Node Status
// ---------------------------------------------------------------------------

/// Status of an individual DAG node during execution.
///
/// Represents the lifecycle state of a single node:
/// - `Pending`: Node created but not yet started
/// - `InProgress`: Node is currently executing
/// - `Completed`: Node finished successfully
/// - `Failed`: Node failed (may be retried depending on policy)
/// - `Skipped`: Node was skipped (dependency failed or policy decision)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum NodeStatus {
    /// Node created but not yet started.
    #[default]
    Pending,
    /// Node is currently executing.
    InProgress,
    /// The write-ahead intent is durable and the effect has been sent, but no
    /// terminal outcome is known yet. Non-terminal (ADR-019).
    Dispatched,
    /// The effect outcome is unknown (lost response, timeout, crash). Retained
    /// until a resolver presents provider evidence. Non-terminal; fences
    /// dependents and retry (ADR-019).
    Ambiguous,
    /// Node finished successfully.
    Completed,
    /// Node failed (may be retried depending on policy).
    Failed,
    /// Node was skipped (dependency failed or policy decision).
    Skipped,
}

impl NodeStatus {
    /// Returns true if this status represents a terminal node state.
    ///
    /// `Dispatched` and `Ambiguous` are deliberately excluded: the first has no
    /// outcome yet, and the second exists to be resolved by external evidence
    /// (ADR-019).
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            NodeStatus::Completed | NodeStatus::Failed | NodeStatus::Skipped
        )
    }

    /// Returns true if this status represents a running/in-flight node.
    pub fn is_active(&self) -> bool {
        matches!(self, NodeStatus::InProgress | NodeStatus::Dispatched)
    }

    /// Returns true if the effect has been sent but not settled.
    pub fn is_unsettled(&self) -> bool {
        matches!(self, NodeStatus::Dispatched | NodeStatus::Ambiguous)
    }

    /// Returns true if the effect outcome is unknown.
    pub fn is_ambiguous(&self) -> bool {
        matches!(self, NodeStatus::Ambiguous)
    }

    /// Returns the canonical snake_case name of this status variant.
    pub fn as_str(&self) -> &'static str {
        match self {
            NodeStatus::Pending => "pending",
            NodeStatus::InProgress => "in_progress",
            NodeStatus::Dispatched => "dispatched",
            NodeStatus::Ambiguous => "ambiguous",
            NodeStatus::Completed => "completed",
            NodeStatus::Failed => "failed",
            NodeStatus::Skipped => "skipped",
        }
    }
}

// ---------------------------------------------------------------------------
// ExecutionState — Root Aggregate
// ---------------------------------------------------------------------------

/// Serializable snapshot of an entire execution.
///
/// Captures the full state of an execution at a point in time, including
/// overall status, timing, per-node states, and the symbol graph hash
/// for replay determinism.
///
/// Persisted atomically by `StateManager` using write-rename:
/// `{execution_id}.json.tmp` → `{execution_id}.json`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionState {
    /// Globally unique execution identifier.
    pub execution_id: Uuid,

    /// Overall execution status.
    pub status: ExecutionStatus,

    /// ISO 8601 timestamp when the execution started.
    pub started_at: DateTime<Utc>,

    /// ISO 8601 timestamp when the execution completed, failed, or was cancelled.
    /// `None` while the execution is still running.
    pub completed_at: Option<DateTime<Utc>>,

    /// Per-node states keyed by node UUID — **derived view** (GAP-M-15).
    ///
    /// Not persisted: `exec_node_states` is the single persisted node-state
    /// representation. On hydrate this map is rebuilt from `exec_node_states`
    /// (`derive_node_states_from_exec`); legacy pre-GAP-3 files that carry
    /// `node_states` in JSON (and no `exec_node_states`) still deserialize
    /// into it for backward compatibility.
    #[serde(skip_serializing, default)]
    pub node_states: IndexMap<Uuid, NodeState>,

    /// SHA-256 hash of the symbol graph state at execution start.
    ///
    /// Used for replay determinism — two executions with the same
    /// symbol_graph_hash on the same template should produce the same plan.
    pub symbol_graph_hash: String,

    /// The TaskGraph for an approval-paused execution, persisted so a
    /// DIFFERENT process (fresh MCP/CLI session) can resume the run via
    /// `approve_execution`. `None` for non-resumable states.
    /// Additive field — absent in pre-GAP-3 state files, defaults to `None`.
    #[serde(default)]
    pub graph: Option<crate::dag_engine::domain::TaskGraph>,

    /// Node IDs already granted human approval (for resumed runs).
    /// Additive field — absent in pre-GAP-3 state files, defaults to empty.
    #[serde(default)]
    pub approved: Vec<Uuid>,

    /// The execution-engine per-node states (name, status, durations, errors)
    /// for an approval-paused execution. Persisted so a DIFFERENT process can
    /// hydrate the session and resolve step names → node ids for approval.
    /// Additive field — absent in pre-GAP-3 state files, defaults to `None`.
    #[serde(default)]
    pub exec_node_states: Option<
        std::collections::HashMap<Uuid, crate::execution_engine::domain::NodeExecutionState>,
    >,

    /// The repository the run was triggered against, as the host supplied it on
    /// the run request (#1609).
    ///
    /// Recorded here because a resume re-sends an envelope for the **same**
    /// execution: the attribution is a fact about the run, not about whoever
    /// resumes it. Re-deriving it at resume time (`git config user.email`)
    /// would answer "who is running this process now", which after a handoff is
    /// a different person from the one who triggered the run — and the envelope
    /// is evidence about the trigger. Additive and serde-defaulted: absent in
    /// state files written before this field existed, where `None` means the run
    /// recorded nothing, which is exactly what a resume must report rather than
    /// invent.
    #[serde(default)]
    pub repository: Option<String>,

    /// The identity that triggered the run, recorded from the host's run
    /// request (#1609). Same provenance rule as `repository`.
    #[serde(default)]
    pub author: Option<String>,

    /// The tree the run named, recorded at an approval pause (#1691, ADR-029 D2).
    ///
    /// The resume path is asked for an execution id and a step list: it has no workspace, and the
    /// seal it owes the run has to name the tree the run was admitted under rather than the
    /// process's own directory (#1676's sentence, one layer up). Recorded here for the same reason
    /// `repository` and `author` are — it is a fact about the run, not about whoever resumes it —
    /// and read back by the resume. Additive and serde-defaulted: absent in state files written
    /// before this field existed, where `None` means the pause recorded no workspace, which the
    /// resume reports as a cause rather than inventing a path.
    #[serde(default)]
    pub repo_root: Option<String>,
}

impl ExecutionState {
    /// Create a new ExecutionState for the given execution.
    ///
    /// Initialises all fields with the execution running.
    /// `node_states` is empty — nodes are added via `init_node_states`.
    pub fn new(execution_id: Uuid, symbol_graph_hash: String) -> Self {
        Self {
            execution_id,
            status: ExecutionStatus::Pending,
            started_at: Utc::now(),
            completed_at: None,
            node_states: IndexMap::new(),
            symbol_graph_hash,
            graph: None,
            approved: Vec::new(),
            exec_node_states: None,
            repository: None,
            author: None,
            repo_root: None,
        }
    }

    /// GAP-M-01 migration rule: approvals persisted under the LEGACY scheme
    /// (pre-GAP-3 — no `exec_node_states`) were granted against the old
    /// coarse `node_states` vocabulary and cannot be trusted when a session
    /// is hydrated for resume. Invalidates (clears) them on hydrate.
    ///
    /// GAP-3+ state files carry `exec_node_states` (and write `approved`
    /// empty at an approval pause), so their approved set is preserved.
    pub fn invalidate_legacy_approvals(&mut self) {
        if self.exec_node_states.is_none() && !self.approved.is_empty() {
            self.approved.clear();
        }
    }

    /// GAP-M-15: rebuild the derived coarse `node_states` view from the
    /// canonical `exec_node_states` map.
    ///
    /// When `exec_node_states` is present (GAP-3+ files) it is authoritative:
    /// coarse statuses are mapped from the execution-engine vocabulary
    /// (Pending/Ready -> Pending, Running/AwaitingApproval -> InProgress,
    /// Completed/Failed/Skipped as-is). When it is `None` (legacy files) the
    /// map is left untouched so coarse data deserialized from legacy JSON
    /// remains available.
    pub fn derive_node_states_from_exec(&mut self) {
        use crate::execution_engine::domain::NodeStatus as ExecStatus;
        let Some(exec_states) = &self.exec_node_states else {
            return;
        };
        self.node_states.clear();
        for (node_id, exec) in exec_states {
            let mut ns = NodeState::new(*node_id);
            ns.status = match exec.status {
                ExecStatus::Pending | ExecStatus::Ready => NodeStatus::Pending,
                ExecStatus::Running | ExecStatus::AwaitingApproval | ExecStatus::IntentMismatch => {
                    NodeStatus::InProgress
                }
                ExecStatus::Completed => NodeStatus::Completed,
                ExecStatus::Failed => NodeStatus::Failed,
                ExecStatus::Skipped => NodeStatus::Skipped,
            };
            ns.error = exec.last_error.clone();
            ns.retries = exec.retry_attempts;
            ns.duration_ms = exec.last_duration_ms;
            self.node_states.insert(*node_id, ns);
        }
    }

    /// GAP-M-15: mirror the derived coarse `node_states` back into the
    /// canonical `exec_node_states` map before persisting (used by the
    /// `update_node_state` service so its coarse transition survives a
    /// save/load round trip).
    pub fn sync_exec_from_node_states(&mut self) {
        use crate::execution_engine::domain::NodeStatus as ExecStatus;
        let exec = self.exec_node_states.get_or_insert_with(Default::default);
        for (node_id, ns) in self.node_states.iter() {
            let entry = exec.entry(*node_id).or_insert_with(|| {
                crate::execution_engine::domain::NodeExecutionState::new(
                    *node_id,
                    ns.node_id.to_string(),
                )
            });
            entry.status = match ns.status {
                NodeStatus::Pending => ExecStatus::Pending,
                NodeStatus::InProgress | NodeStatus::Dispatched | NodeStatus::Ambiguous => {
                    ExecStatus::Running
                }
                NodeStatus::Completed => ExecStatus::Completed,
                NodeStatus::Failed => ExecStatus::Failed,
                NodeStatus::Skipped => ExecStatus::Skipped,
            };
            entry.last_error = ns.error.clone();
            entry.retry_attempts = ns.retries;
            entry.last_duration_ms = ns.duration_ms;
        }
    }

    /// Initialise per-node states from a list of node IDs.
    ///
    /// Each node is initialised to `NodeStatus::Pending`.
    /// If a node already exists in the map, it is not overwritten.
    pub fn init_node_states(&mut self, node_ids: &[Uuid]) {
        for &node_id in node_ids {
            self.node_states
                .entry(node_id)
                .or_insert_with(|| NodeState::new(node_id));
        }
    }

    /// Transition this execution to Running status.
    ///
    /// Sets `started_at` to the current time.
    /// Returns an error if the execution is already in a terminal state.
    pub fn start(&mut self) -> Result<(), StateError> {
        if self.status.is_terminal() {
            return Err(StateError::InvalidTransition {
                from: self.status.as_str().to_string(),
                to: "running".to_string(),
                detail: "Cannot start an execution that is already in a terminal state".to_string(),
            });
        }
        self.status = ExecutionStatus::Running;
        self.started_at = Utc::now();
        Ok(())
    }

    /// Transition this execution to Completed status.
    ///
    /// Sets `completed_at` to the current time.
    /// Returns an error if the execution is not currently Running.
    pub fn complete(&mut self) -> Result<(), StateError> {
        if self.status != ExecutionStatus::Running {
            return Err(StateError::InvalidTransition {
                from: self.status.as_str().to_string(),
                to: "completed".to_string(),
                detail: "Only a running execution can be completed".to_string(),
            });
        }
        self.status = ExecutionStatus::Completed;
        self.completed_at = Some(Utc::now());
        Ok(())
    }

    /// Transition this execution to Failed status.
    ///
    /// Sets `completed_at` to the current time.
    /// Returns an error if the execution is not currently Running.
    pub fn fail(&mut self) -> Result<(), StateError> {
        if self.status != ExecutionStatus::Running && self.status != ExecutionStatus::Pending {
            return Err(StateError::InvalidTransition {
                from: self.status.as_str().to_string(),
                to: "failed".to_string(),
                detail: "Only a pending or running execution can fail".to_string(),
            });
        }
        self.status = ExecutionStatus::Failed;
        self.completed_at = Some(Utc::now());
        Ok(())
    }

    /// Transition this execution to Cancelled status.
    ///
    /// Sets `completed_at` to the current time.
    /// Returns an error if the execution is already in a terminal state.
    pub fn cancel(&mut self) -> Result<(), StateError> {
        if self.status.is_terminal() {
            return Err(StateError::InvalidTransition {
                from: self.status.as_str().to_string(),
                to: "cancelled".to_string(),
                detail: "Cannot cancel an execution that is already in a terminal state"
                    .to_string(),
            });
        }
        self.status = ExecutionStatus::Cancelled;
        self.completed_at = Some(Utc::now());
        Ok(())
    }

    /// Mark a node as started (transition to InProgress).
    pub fn node_started(&mut self, node_id: Uuid) -> Result<(), StateError> {
        let node = self
            .node_states
            .get_mut(&node_id)
            .ok_or_else(|| StateError::NodeNotFound {
                node_id: node_id.to_string(),
                execution_id: self.execution_id.to_string(),
            })?;

        if node.status != NodeStatus::Pending {
            return Err(StateError::InvalidNodeTransition {
                node_id: node_id.to_string(),
                from: node.status.as_str().to_string(),
                to: "in_progress".to_string(),
                detail: "Only a pending node can be started".to_string(),
            });
        }

        node.status = NodeStatus::InProgress;
        node.started_at = Some(Utc::now());
        Ok(())
    }

    /// Mark a node as `Dispatched` after its write-ahead intent is durable.
    ///
    /// Accepts a pending node (the dispatcher won the race before
    /// `node_started`) or an in-progress node. `Dispatched` is non-terminal: the
    /// outcome is not known yet.
    pub fn node_dispatched(&mut self, node_id: Uuid) -> Result<(), StateError> {
        let node = self
            .node_states
            .get_mut(&node_id)
            .ok_or_else(|| StateError::NodeNotFound {
                node_id: node_id.to_string(),
                execution_id: self.execution_id.to_string(),
            })?;

        if !matches!(node.status, NodeStatus::Pending | NodeStatus::InProgress) {
            return Err(StateError::InvalidNodeTransition {
                node_id: node_id.to_string(),
                from: node.status.as_str().to_string(),
                to: NodeStatus::Dispatched.as_str().to_string(),
                detail: "Only a pending or in-progress node can be dispatched".to_string(),
            });
        }

        node.status = NodeStatus::Dispatched;
        if node.started_at.is_none() {
            node.started_at = Some(Utc::now());
        }
        Ok(())
    }

    /// Mark a node `Ambiguous` because its effect outcome is unknown.
    ///
    /// Any non-terminal state is accepted: a lost response or process death can
    /// interrupt the node at any point after dispatch. `Ambiguous` is
    /// deliberately non-terminal and blocks dependents and retry (ADR-019).
    pub fn node_ambiguous(
        &mut self,
        node_id: Uuid,
        reason: Option<String>,
    ) -> Result<(), StateError> {
        let node = self
            .node_states
            .get_mut(&node_id)
            .ok_or_else(|| StateError::NodeNotFound {
                node_id: node_id.to_string(),
                execution_id: self.execution_id.to_string(),
            })?;

        if node.status.is_terminal() {
            return Err(StateError::InvalidNodeTransition {
                node_id: node_id.to_string(),
                from: node.status.as_str().to_string(),
                to: NodeStatus::Ambiguous.as_str().to_string(),
                detail: "A terminal node cannot become ambiguous".to_string(),
            });
        }

        node.status = NodeStatus::Ambiguous;
        node.error = reason;
        Ok(())
    }

    /// Mark a node as completed with its output and duration.
    pub fn node_completed(
        &mut self,
        node_id: Uuid,
        output: Option<String>,
        duration_ms: u64,
    ) -> Result<(), StateError> {
        let node = self
            .node_states
            .get_mut(&node_id)
            .ok_or_else(|| StateError::NodeNotFound {
                node_id: node_id.to_string(),
                execution_id: self.execution_id.to_string(),
            })?;

        if !matches!(
            node.status,
            NodeStatus::InProgress | NodeStatus::Dispatched | NodeStatus::Ambiguous
        ) {
            return Err(StateError::InvalidNodeTransition {
                node_id: node_id.to_string(),
                from: node.status.as_str().to_string(),
                to: "completed".to_string(),
                detail: "Only an in-flight, dispatched, or ambiguous node can be completed"
                    .to_string(),
            });
        }

        node.status = NodeStatus::Completed;
        node.output = output;
        node.duration_ms = Some(duration_ms);
        Ok(())
    }

    /// Mark a node as failed with its error.
    pub fn node_failed(&mut self, node_id: Uuid, error: String) -> Result<(), StateError> {
        let node = self
            .node_states
            .get_mut(&node_id)
            .ok_or_else(|| StateError::NodeNotFound {
                node_id: node_id.to_string(),
                execution_id: self.execution_id.to_string(),
            })?;

        if !matches!(
            node.status,
            NodeStatus::InProgress
                | NodeStatus::Pending
                | NodeStatus::Dispatched
                | NodeStatus::Ambiguous
        ) {
            return Err(StateError::InvalidNodeTransition {
                node_id: node_id.to_string(),
                from: node.status.as_str().to_string(),
                to: "failed".to_string(),
                detail: "Only a pending, in-flight, dispatched, or ambiguous node can fail"
                    .to_string(),
            });
        }

        node.status = NodeStatus::Failed;
        node.error = Some(error);
        Ok(())
    }

    /// Mark a node as skipped.
    pub fn node_skipped(
        &mut self,
        node_id: Uuid,
        reason: Option<String>,
    ) -> Result<(), StateError> {
        let node = self
            .node_states
            .get_mut(&node_id)
            .ok_or_else(|| StateError::NodeNotFound {
                node_id: node_id.to_string(),
                execution_id: self.execution_id.to_string(),
            })?;

        if node.status != NodeStatus::Pending {
            return Err(StateError::InvalidNodeTransition {
                node_id: node_id.to_string(),
                from: node.status.as_str().to_string(),
                to: "skipped".to_string(),
                detail: "Only a pending node can be skipped".to_string(),
            });
        }

        node.status = NodeStatus::Skipped;
        node.error = reason;
        Ok(())
    }

    /// Increment the retry count for a node.
    ///
    /// Resets the node status back to Pending so it can be re-started.
    /// Returns an error if the node is not currently Failed.
    pub fn increment_retry(&mut self, node_id: Uuid) -> Result<(), StateError> {
        let node = self
            .node_states
            .get_mut(&node_id)
            .ok_or_else(|| StateError::NodeNotFound {
                node_id: node_id.to_string(),
                execution_id: self.execution_id.to_string(),
            })?;

        if node.status != NodeStatus::Failed {
            return Err(StateError::InvalidNodeTransition {
                node_id: node_id.to_string(),
                from: node.status.as_str().to_string(),
                to: "pending".to_string(),
                detail: "Only a failed node can be retried".to_string(),
            });
        }

        let current_retries = node.retries;
        if current_retries == u8::MAX {
            return Err(StateError::RetryLimitExceeded {
                node_id: node_id.to_string(),
                retries: current_retries,
                max_retries: u8::MAX,
            });
        }

        node.retries += 1;
        node.status = NodeStatus::Pending;
        node.error = None; // Clear the error for the retry
        Ok(())
    }

    /// Get the number of nodes in each status category.
    pub fn status_summary(&self) -> NodeStatusSummary {
        let mut summary = NodeStatusSummary::default();
        for node_state in self.node_states.values() {
            match node_state.status {
                NodeStatus::Pending => summary.pending += 1,
                NodeStatus::InProgress => summary.in_progress += 1,
                NodeStatus::Dispatched => summary.dispatched += 1,
                NodeStatus::Ambiguous => summary.ambiguous += 1,
                NodeStatus::Completed => summary.completed += 1,
                NodeStatus::Failed => summary.failed += 1,
                NodeStatus::Skipped => summary.skipped += 1,
            }
        }
        summary
    }
}

/// Summary of node status counts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct NodeStatusSummary {
    /// Number of nodes still pending.
    pub pending: u32,
    /// Number of nodes currently in progress.
    pub in_progress: u32,
    /// Number of nodes with a durable intent but no outcome yet.
    #[serde(default)]
    pub dispatched: u32,
    /// Number of nodes whose effect outcome is unknown.
    #[serde(default)]
    pub ambiguous: u32,
    /// Number of nodes completed successfully.
    pub completed: u32,
    /// Number of nodes that failed.
    pub failed: u32,
    /// Number of nodes that were skipped.
    pub skipped: u32,
}

// ---------------------------------------------------------------------------
// NodeState
// ---------------------------------------------------------------------------

/// Per-node state within an execution.
///
/// Tracks the lifecycle state of a single DAG node: its status, output,
/// error information, retry count, and timing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeState {
    /// Unique identifier for this node within the DAG.
    pub node_id: Uuid,

    /// Current status of this node.
    pub status: NodeStatus,

    /// Output produced by this node on successful completion.
    /// `None` if the node has not completed or failed without output.
    pub output: Option<String>,

    /// Error message if this node failed.
    /// `None` if the node has not failed or is still running.
    pub error: Option<String>,

    /// Number of retry attempts so far (0 = first attempt, never retried).
    pub retries: u8,

    /// Duration of the last execution in milliseconds.
    /// `None` if the node has never been executed.
    pub duration_ms: Option<u64>,

    /// ISO 8601 timestamp when this node started its current/last execution.
    /// `None` if the node has never been started.
    pub started_at: Option<DateTime<Utc>>,

    /// ISO 8601 timestamp when this node last completed, failed, or was skipped.
    /// `None` if the node has never reached a terminal state.
    pub completed_at: Option<DateTime<Utc>>,
}

impl NodeState {
    /// Create a new NodeState in Pending status.
    pub fn new(node_id: Uuid) -> Self {
        Self {
            node_id,
            status: NodeStatus::Pending,
            output: None,
            error: None,
            retries: 0,
            duration_ms: None,
            started_at: None,
            completed_at: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn execution(status: NodeStatus) -> (ExecutionState, Uuid) {
        let node_id = Uuid::new_v4();
        let mut state = ExecutionState::new(Uuid::nil(), "hash".to_string());
        state.init_node_states(&[node_id]);
        state.node_states.get_mut(&node_id).unwrap().status = status;
        (state, node_id)
    }

    #[test]
    fn dispatched_and_ambiguous_are_not_terminal() {
        assert!(!NodeStatus::Dispatched.is_terminal());
        assert!(!NodeStatus::Ambiguous.is_terminal());
        assert!(NodeStatus::Dispatched.is_unsettled());
        assert!(NodeStatus::Ambiguous.is_unsettled());
        assert!(!NodeStatus::Completed.is_unsettled());
        assert!(NodeStatus::Ambiguous.is_ambiguous());
        assert!(!NodeStatus::Dispatched.is_ambiguous());
        assert_eq!(NodeStatus::Dispatched.as_str(), "dispatched");
        assert_eq!(NodeStatus::Ambiguous.as_str(), "ambiguous");

        // Both survive a JSON round-trip as the new vocabulary.
        let json = serde_json::to_string(&NodeStatus::Ambiguous).unwrap();
        assert_eq!(json, "\"Ambiguous\"");
        let decoded: NodeStatus = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, NodeStatus::Ambiguous);
    }

    #[test]
    fn a_node_can_go_pending_dispatched_ambiguous_completed() {
        let (mut state, node) = execution(NodeStatus::Pending);

        state.node_dispatched(node).unwrap();
        assert_eq!(state.node_states[&node].status, NodeStatus::Dispatched);
        assert!(state.node_states[&node].started_at.is_some());

        state
            .node_ambiguous(node, Some("response lost".to_string()))
            .unwrap();
        assert_eq!(state.node_states[&node].status, NodeStatus::Ambiguous);
        assert_eq!(
            state.node_states[&node].error.as_deref(),
            Some("response lost")
        );

        state
            .node_completed(node, Some("ok".to_string()), 5)
            .unwrap();
        assert_eq!(state.node_states[&node].status, NodeStatus::Completed);
    }

    #[test]
    fn an_ambiguous_node_can_fail_and_a_terminal_node_cannot_become_ambiguous() {
        let (mut state, node) = execution(NodeStatus::Dispatched);
        state
            .node_ambiguous(node, Some("timeout".to_string()))
            .unwrap();
        state
            .node_failed(node, "provider refused".to_string())
            .unwrap();
        assert_eq!(state.node_states[&node].status, NodeStatus::Failed);

        let err = state.node_ambiguous(node, None).unwrap_err();
        assert!(matches!(err, StateError::InvalidNodeTransition { .. }));
    }

    #[test]
    fn an_ambiguous_node_cannot_be_re_dispatched() {
        let (mut state, node) = execution(NodeStatus::Ambiguous);
        assert!(state.node_dispatched(node).is_err());
    }

    #[test]
    fn the_summary_reports_the_new_vocabulary() {
        let mut state = ExecutionState::new(Uuid::nil(), "hash".to_string());
        let dispatched = Uuid::new_v4();
        let ambiguous = Uuid::new_v4();
        state.init_node_states(&[dispatched, ambiguous]);
        state.node_states.get_mut(&dispatched).unwrap().status = NodeStatus::Dispatched;
        state.node_states.get_mut(&ambiguous).unwrap().status = NodeStatus::Ambiguous;

        let summary = state.status_summary();
        assert_eq!(summary.dispatched, 1);
        assert_eq!(summary.ambiguous, 1);
        assert_eq!(summary.completed, 0);
        assert_eq!(summary.in_progress, 0);
    }
}
