//! #1688 — a run that ran nothing is not `Completed`, on the fresh path and on the resume path.
//!
//! These are unit tests on the two aggregations the orchestrator uses, not on a run: the rules are
//! total functions of (declared steps, recorded results) and (the session's node states), and a test
//! that drove a real run would also have to reproduce the branch that produces zero results — which,
//! measured from the published door, is the approval pause, and a pause is `PendingApproval` by
//! design (it is resumable, not terminal). The reachable zero-result terminal case is the resume
//! path, and that is the second function here.
//!
//! Both directions are asserted in each test: the case that must not read as success, and the
//! neighbouring case that must not become a false alarm.

use super::*;

fn result(status: TaskStatus) -> TaskResult {
    TaskResult {
        node_id: Uuid::new_v4().to_string(),
        node_name: "step".to_string(),
        status,
        duration_ms: 1,
        output: None,
        error: None,
        failure_type: None,
        retry_attempts: 0,
        tool_used: None,
    }
}

fn node(
    status: crate::execution_engine::domain::NodeStatus,
) -> crate::execution_engine::domain::NodeExecutionState {
    let mut state = crate::execution_engine::domain::NodeExecutionState::new(
        Uuid::new_v4(),
        "step".to_string(),
    );
    state.status = status;
    state
}

/// The empty case is its own outcome, and it does not survive a wildcard.
#[test]
fn a_declared_run_with_no_task_result_is_not_completed() {
    // The defect: one declared step, no result, `Completed` before #1688.
    assert_eq!(
        OrchestratorServiceImpl::terminal_status(1, &[], false),
        ExecutionStatus::NothingRan,
        "a run whose declared step produced no result must not read as Completed"
    );
    assert!(
        ExecutionStatus::NothingRan.is_terminal() && !ExecutionStatus::NothingRan.is_error(),
        "it is a finished answer that is not an error and not a success"
    );
    assert!(
        !ExecutionRecord {
            status: ExecutionStatus::NothingRan,
            ..ExecutionRecord::new(Uuid::new_v4(), chrono::Utc::now())
        }
        .is_success(),
        "and no consumer's `is_success` can read it as green"
    );

    // The neighbouring cases, so the rule cannot become a blanket refusal.
    assert_eq!(
        OrchestratorServiceImpl::terminal_status(1, &[result(TaskStatus::Success)], false),
        ExecutionStatus::Completed,
        "a step that ran and succeeded is a completed run"
    );
    assert_eq!(
        OrchestratorServiceImpl::terminal_status(
            2,
            &[result(TaskStatus::Success), result(TaskStatus::Failure)],
            false
        ),
        ExecutionStatus::PartialFailure
    );
    assert_eq!(
        OrchestratorServiceImpl::terminal_status(2, &[result(TaskStatus::Failure)], false),
        ExecutionStatus::Failed
    );
    assert_eq!(
        OrchestratorServiceImpl::terminal_status(0, &[], false),
        ExecutionStatus::Completed,
        "a receipt that declared nothing has nothing that failed to run"
    );
    assert_eq!(
        OrchestratorServiceImpl::terminal_status(1, &[], true),
        ExecutionStatus::PendingApproval,
        "a pause is not terminal and is not this outcome"
    );
}

/// The resume path's aggregation: no terminal node is not success.
#[test]
fn a_resumed_run_with_no_terminal_node_is_not_completed() {
    use crate::execution_engine::domain::NodeStatus;
    use std::collections::HashMap;

    let mut states: HashMap<Uuid, crate::execution_engine::domain::NodeExecutionState> =
        HashMap::new();
    // The defect: the session holds the node, and it never reached a terminal state.
    states.insert(Uuid::new_v4(), node(NodeStatus::Pending));
    states.insert(Uuid::new_v4(), node(NodeStatus::AwaitingApproval));
    assert_eq!(
        OrchestratorServiceImpl::resumed_status(&states),
        ExecutionStatus::NothingRan,
        "an approval granted for a step that never dispatched is not a completed run"
    );

    // And the directions that must stay as they were.
    let mut completed = HashMap::new();
    completed.insert(Uuid::new_v4(), node(NodeStatus::Completed));
    assert_eq!(
        OrchestratorServiceImpl::resumed_status(&completed),
        ExecutionStatus::Completed
    );

    let mut mixed = HashMap::new();
    mixed.insert(Uuid::new_v4(), node(NodeStatus::Completed));
    mixed.insert(Uuid::new_v4(), node(NodeStatus::Failed));
    assert_eq!(
        OrchestratorServiceImpl::resumed_status(&mixed),
        ExecutionStatus::PartialFailure
    );
}
