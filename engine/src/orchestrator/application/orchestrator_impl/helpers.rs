//! Assembled helper methods for `OrchestratorServiceImpl` (extracted from
//! `orchestrator_impl.rs`, #916). A child module of the impl type, so it can
//! access its private fields; methods the coordinator calls are `pub(super)`.

// #1083: approved process-spawning sink — fixed-argv `git` sink.
// See `.pi/architecture/modules/tool-system.md#process-spawning-sinks`.
#![allow(clippy::disallowed_types)]

use super::*;

impl OrchestratorServiceImpl {
    pub(super) fn gen_id(&self) -> Uuid {
        Uuid::now_v7()
    }

    /// Collect scoring results from the scored evaluation service for an execution.
    /// Returns an empty map if the service is not configured or if no results exist.
    pub(super) async fn collect_scoring_results(
        &self,
        execution_id: Uuid,
    ) -> std::collections::HashMap<String, crate::audit::domain::ScoringResultRef> {
        let Some(ref se_svc) = self.scored_evaluation_service else {
            return std::collections::HashMap::new();
        };
        let Ok(outputs) = se_svc.list_evaluations(execution_id).await else {
            return std::collections::HashMap::new();
        };
        outputs
            .into_iter()
            .map(|output| {
                let ref_map: std::collections::HashMap<
                    String,
                    crate::audit::domain::ScoreDimensionRef,
                > = output
                    .result
                    .dimensions
                    .into_iter()
                    .map(|(k, d)| {
                        (
                            k,
                            crate::audit::domain::ScoreDimensionRef {
                                score: d.score,
                                max: d.max,
                                label: d.label,
                                passed: d.passed,
                            },
                        )
                    })
                    .collect();
                (
                    output.node_id.to_string(),
                    crate::audit::domain::ScoringResultRef {
                        passed: output.result.passed,
                        backend: output.result.backend,
                        dimensions: ref_map,
                        duration_ms: output.result.duration_ms,
                    },
                )
            })
            .collect()
    }

    /// Build a module dependency graph string from the repo root.
    ///
    /// Uses CodeGraphBuilder to scan the workspace and CodeGraphFormatter
    /// to produce compact output. Returns None if CodeGraphService is not
    /// configured or if any step fails (non-fatal — the pipeline continues
    /// without module deps).
    pub(super) async fn build_module_deps(&self, repo_root: &str) -> Option<String> {
        let code_graph_service = self.code_graph_service.as_ref()?.clone();
        let root = std::path::PathBuf::from(repo_root);
        if !root.exists() {
            return None;
        }

        // 1. Use CodeGraphBuilder to scan the workspace
        let extensions = vec![
            "rs".to_string(),
            "ts".to_string(),
            "tsx".to_string(),
            "js".to_string(),
            "py".to_string(),
        ];
        let builder = crate::code_graph::application::builder::CodeGraphBuilder::new(
            code_graph_service.clone(),
            vec![root.clone()],
            extensions,
            false,
        );
        let build_out = builder.build().await.ok()?;

        // 2. Format as compact citations (FastContext <final_answer> pattern)
        let formatter = CodeGraphFormatterImpl::new();
        let formatted = CodeGraphFormatterTrait::format(
            &formatter,
            crate::code_graph::application::dto::FormatGraphInput {
                graph: build_out.graph,
                format: crate::code_graph::application::dto::OutputFormat::Compact,
                include_metadata: false,
            },
        )
        .await
        .ok()?;

        Some(formatted.output)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn build_record(
        &self,
        execution_id: Uuid,
        started_at: chrono::DateTime<chrono::Utc>,
        status: ExecutionStatus,
        planning_meta: Option<PlanningMetadata>,
        task_results: Vec<TaskResult>,
        context: ExecutionContext,
        events: Vec<ExecutionEventInfo>,
    ) -> ExecutionRecord {
        let now = chrono::Utc::now();
        let duration_ms = now
            .signed_duration_since(started_at)
            .num_milliseconds()
            .max(0) as u64;
        let completed_at = Some(now);
        ExecutionRecord {
            execution_id,
            planning: planning_meta.unwrap_or(PlanningMetadata {
                template_id: String::new(),
                confidence: 0.0,
                llm_calls: 0,
                total_tokens: 0,
                prompt_hash: String::new(),
                parameters: std::collections::HashMap::new(),
                generated_toml: None,
                node_order: vec![],
                model_version: None,
            }),
            task_results,
            events,
            context,
            started_at,
            completed_at,
            duration_ms,
            status,
        }
    }

    pub(super) fn make_pending_state(execution_id: Uuid) -> state_dto::SaveStateInput {
        let mut state =
            crate::state_persistence::domain::ExecutionState::new(execution_id, String::new());
        state.status = crate::state_persistence::domain::ExecutionStatus::Pending;
        state_dto::SaveStateInput { state }
    }

    /// The terminal status of a run, from what it recorded (#1688).
    ///
    /// The empty case is decided first and it is decided as its own outcome: a run that declared steps
    /// and recorded no task result for any of them has **not** completed. Before #1688 that case was
    /// `Completed`, and it is the case that produced 37 settlements reading `Completed` beside an
    /// attestation whose every step said `no result for step '<id>'` — green by absence, on the one
    /// field a host publishes.
    ///
    /// `declared_steps == 0` stays `Completed`: a run that declared nothing has nothing to have failed
    /// to run, and saying otherwise would make every empty plan a false alarm.
    pub(super) fn terminal_status(
        declared_steps: usize,
        task_results: &[TaskResult],
        approval_pending: bool,
    ) -> ExecutionStatus {
        if approval_pending {
            // Not terminal: resumable, and the pause is why nothing ran yet.
            return ExecutionStatus::PendingApproval;
        }
        if declared_steps > 0 && task_results.is_empty() {
            return ExecutionStatus::NothingRan;
        }
        let failed = task_results
            .iter()
            .any(|t| t.status == TaskStatus::Failure);
        let succeeded = task_results
            .iter()
            .any(|t| t.status == TaskStatus::Success);
        match (failed, succeeded) {
            (true, true) => ExecutionStatus::PartialFailure,
            (true, false) => ExecutionStatus::Failed,
            (false, _) => ExecutionStatus::Completed,
        }
    }

    /// The status a resumed run reports, from the node states the session holds (#1688).
    ///
    /// The resume path had the same empty case as the fresh one: no failed node meant `Completed`,
    /// even when no node had reached a terminal state at all — an approval granted for a step that
    /// then never dispatched. A run with no terminal node has not completed, and this is the second
    /// of the two places that rule lives.
    pub(super) fn resumed_status(
        node_states: &std::collections::HashMap<
            Uuid,
            crate::execution_engine::domain::NodeExecutionState,
        >,
    ) -> ExecutionStatus {
        use crate::execution_engine::domain::NodeStatus;
        let terminal: Vec<NodeStatus> = node_states
            .values()
            .map(|state| state.status)
            .filter(|status| {
                matches!(
                    status,
                    NodeStatus::Completed | NodeStatus::Failed | NodeStatus::Skipped
                )
            })
            .collect();
        if terminal.is_empty() {
            return ExecutionStatus::NothingRan;
        }
        if terminal.contains(&NodeStatus::Failed) {
            return ExecutionStatus::PartialFailure;
        }
        ExecutionStatus::Completed
    }

    pub(super) fn make_final_state(
        execution_id: Uuid,
        status: ExecutionStatus,
        exec_states: Option<
            &std::collections::HashMap<
                uuid::Uuid,
                crate::execution_engine::domain::NodeExecutionState,
            >,
        >,
    ) -> state_dto::SaveStateInput {
        use crate::state_persistence::domain::ExecutionStatus as SpStatus;
        let sp_status = match status {
            ExecutionStatus::Completed => SpStatus::Completed,
            ExecutionStatus::PartialFailure | ExecutionStatus::Failed => SpStatus::Failed,
            ExecutionStatus::Cancelled => SpStatus::Cancelled,
            // A run that recorded no result for any declared step is not a completed run (#1688).
            // The persisted vocabulary has no word for "nothing ran", and adding one to the state
            // file would be a second schema change on the resumption surface; `Failed` is the
            // terminal state a resumer must not read as success, and the record's own status (and
            // the attestation's step detail) carry the distinction.
            ExecutionStatus::NothingRan => SpStatus::Failed,
            // Not terminal — persisted as Pending so approve/resume continues it.
            ExecutionStatus::PendingApproval => SpStatus::Pending,
        };
        let mut state =
            crate::state_persistence::domain::ExecutionState::new(execution_id, String::new());
        state.status = sp_status;
        state.completed_at = Some(chrono::Utc::now());
        // GAP-M-15: exec_node_states is the single persisted node-state
        // representation — final states persist it too (pause states already
        // did), so every state file carries the canonical vocabulary.
        state.exec_node_states = exec_states.cloned();
        state_dto::SaveStateInput { state }
    }

    pub(super) fn planning_started_event(
        execution_id: Uuid,
        intent: String,
    ) -> event_app::PublishEventInput {
        event_app::PublishEventInput {
            event: crate::event_system::domain::ExecutionEvent::PlanningStarted {
                execution_id,
                intent,
                timestamp: chrono::Utc::now(),
            },
        }
    }

    pub(super) fn planning_completed_event(
        execution_id: Uuid,
        pr: &crate::planning::domain::result::PlanningResult,
    ) -> event_app::PublishEventInput {
        event_app::PublishEventInput {
            event: crate::event_system::domain::ExecutionEvent::PlanningCompleted {
                execution_id,
                template_id: pr.template_id.clone(),
                confidence: pr.confidence,
                parameters: std::collections::HashMap::new(),
                timestamp: chrono::Utc::now(),
            },
        }
    }

    /// Build a sealed TaskGraph directly from pre-resolved template steps.
    ///
    /// Each step becomes a `TaskNode`. With no `depends_on` anywhere in the plan, the graph is the
    /// frozen sequential runbook — step *n+1* depends on step *n* — and it is byte-identical to
    /// what this function built before #1526. With at least one declared dependency the plan is
    /// dependency-driven instead: the names are resolved to the ids allocated here, and the four
    /// ways a dependency set can be wrong are refused by `domain::step_graph` rather than becoming
    /// a graph the executor cannot order.
    ///
    /// The step's parameters are serialized as the node's intent string.
    pub(super) fn build_graph_from_steps(
        &self,
        steps: &[super::super::dto::TemplateStepDef],
    ) -> Result<crate::dag_engine::domain::TaskGraph, OrchestratorError> {
        let named: Vec<(String, Vec<String>)> = steps
            .iter()
            .map(|step| (step.name.clone(), step.depends_on.clone()))
            .collect();
        let resolved = crate::orchestrator::domain::step_graph::resolve_step_dependencies(&named)
            .map_err(|e| OrchestratorError::InvalidStepDependencies {
            kind: e.kind(),
            detail: e.to_string(),
        })?;

        // One id per step, allocated in the caller's order and indexed by that order, so the node
        // order in the graph is the plan's order whatever the dependency order is.
        let ids: Vec<Uuid> = steps.iter().map(|_| Uuid::new_v4()).collect();

        let mut graph = crate::dag_engine::domain::TaskGraph::new();
        for (position, step) in steps.iter().enumerate() {
            let intent = serde_json::to_string(&step.parameters).unwrap_or_default();
            let deps: Vec<Uuid> = resolved.dependencies[position]
                .iter()
                .map(|&dependency| ids[dependency])
                .collect();
            let node = crate::dag_engine::domain::TaskNode::new(
                ids[position],
                step.name.clone(),
                step.tool.clone(),
                deps,
                intent,
            )
            .with_requires_approval(step.requires_approval);
            graph
                .add_unchecked(node)
                .map_err(|e| OrchestratorError::Internal {
                    detail: format!("Failed to add graph node: {e}"),
                    source_module: "orchestrator".into(),
                })?;
        }
        graph.seal().map_err(|e| OrchestratorError::Internal {
            detail: format!("Failed to seal graph: {e}"),
            source_module: "orchestrator".into(),
        })?;
        Ok(graph)
    }

    /// The outcomes a run's steps actually reported, as the quality classifier reads them (#1585).
    ///
    /// The join is the whole point: the graph carries what each step was *told* to run (`tool`, and
    /// the serialized `intent`), the task result carries whether it succeeded. Neither alone is an
    /// outcome — the tool without the status is an intention, the status without the tool is a
    /// boolean about bookkeeping, which is exactly what `iteration > 2` and
    /// `final_status != Failed` were.
    ///
    /// A result with no node in the graph is skipped rather than guessed at: it names no tool, so it
    /// is evidence about nothing this classifier can read.
    pub(super) fn recorded_outcomes(
        graph: &crate::dag_engine::domain::TaskGraph,
        results: &[TaskResult],
    ) -> Vec<crate::quality_gates::domain::RecordedOutcome> {
        use crate::quality_gates::domain::RecordedOutcome;

        let mut outcomes = Vec::with_capacity(results.len());
        for result in results {
            let Ok(node_id) = Uuid::parse_str(&result.node_id) else {
                continue;
            };
            let Some(node) = graph.get_node(node_id) else {
                continue;
            };
            let subject = Self::step_subject(&node.intent);
            let mut outcome = RecordedOutcome::new(
                result.node_id.clone(),
                node.tool.clone(),
                result.status == crate::orchestrator::domain::record::TaskStatus::Success,
            )
            .with_name(result.node_name.clone());
            if let Some(subject) = subject {
                outcome = outcome.with_subject(subject);
            }
            outcomes.push(outcome);
        }
        outcomes
    }

    /// What a node ran, taken from its serialized parameters: the `command` a `run_command` step
    /// declared, and otherwise the parameters themselves.
    fn step_subject(intent: &str) -> Option<String> {
        let parsed: serde_json::Value = serde_json::from_str(intent).ok()?;
        if let Some(command) = parsed.get("command").and_then(|c| c.as_str()) {
            return Some(command.to_string());
        }
        if parsed.as_object().is_some_and(serde_json::Map::is_empty) {
            return None;
        }
        Some(intent.to_string())
    }


    /// GAP-M-13: deterministic capture of the resolved planning inputs for
    /// the audit envelope, gated on `capture_planning_prompt`. The planning
    /// service retains only the hash; the canonical inputs (template +
    /// resolved parameters) are serialized as the prompt-content evidence.
    pub(super) fn planning_prompt_content(&self, planning: &PlanningMetadata) -> Option<String> {
        if !self.config.capture_planning_prompt {
            return None;
        }
        serde_json::to_string(&serde_json::json!({
            "template_id": planning.template_id,
            "parameters": planning.parameters,
        }))
        .ok()
    }

    /// Detect git commit and branch from the working directory.
    pub(super) fn detect_git_info(repo_root: &str) -> (Option<String>, Option<String>) {
        let run_git = |args: &[&str]| -> Option<String> {
            // sink: orchestrator:git-helpers
            crate::common::process_env::git_std_command()
                .args(args)
                .current_dir(repo_root)
                .output()
                .ok()
                .and_then(|o| {
                    if o.status.success() {
                        Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
                    } else {
                        None
                    }
                })
        };
        let commit = run_git(&["rev-parse", "HEAD"]);
        let branch = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]);
        (commit, branch)
    }

    pub(super) fn planning_meta(
        pr: &crate::planning::domain::result::PlanningResult,
        graph: Option<&crate::dag_engine::domain::TaskGraph>,
        model_version: &Option<String>,
    ) -> PlanningMetadata {
        let node_order = match graph {
            Some(g) => match g.topological_order() {
                Some(order) => order
                    .iter()
                    .map(|id| {
                        g.get_node(*id)
                            .map(|n| n.name.clone())
                            .unwrap_or_else(|| id.to_string())
                    })
                    .collect::<Vec<_>>(),
                None => vec![],
            },
            None => vec![],
        };

        PlanningMetadata {
            template_id: pr.template_id.clone(),
            confidence: pr.confidence,
            llm_calls: pr.llm_calls_used,
            total_tokens: pr.llm_tokens_used,
            prompt_hash: pr.planning_hash.0.clone(),
            parameters: pr.parameters.clone(),
            generated_toml: pr.generated_toml.clone(),
            node_order,
            model_version: model_version.clone(),
        }
    }
}
