//! Host composition — engine/MCP composition root shared by adapters.
//!
//! @canonical .pi/architecture/modules/mcp-server.md
//! Implements: #888 (OSS-C2) — lift the MCP composition (engine facade +
//!   handlers + tool dispatcher) out of the binary so the new
//!   `rigorix-server` native API host can reuse the SAME semantic dispatcher
//!   (`rigorix.execute` -> `rigorix_execute` -> [`AppState::handle_tool_call`])
//!   without duplicating DTOs or orchestration glue.
//!
//! This module is a **pure move** of the composition previously in
//! `src/main.rs`; behavior is unchanged. `main.rs` keeps only MCP protocol
//! framing (initialize/tools/resources/prompts + stdio loop) and delegates to
//! [`app_state()`].
//!
//! Moved here from `main.rs`:
//! - [`AppState`] + [`AppState::new`] + [`AppState::handle_tool_call`]
//! - [`build_real_engine`], [`build_auth_handler`]
//! - [`all_tool_descriptors`], [`error_type_name`]
//! - engine/envelope/permission helpers, [`app_state`] accessor

use std::sync::Arc;
use std::time::Duration;

pub mod error;

use error::HostError;

use rigorix_engine::configuration::domain::config::Config;
use rigorix_engine::permission::domain::mode::PermissionMode;

use rigorix_mcp::audit_tools::application::service::{
    AuditAuthorityFactsHandler, AuditSummaryHandler, ListAuditsHandler, ReadAuditHandler,
};
use rigorix_mcp::audit_tools::application::service_impl::{
    AuditAuthorityFactsHandlerImpl, AuditSummaryHandlerImpl, ListAuditsHandlerImpl,
    ReadAuditHandlerImpl,
};
use rigorix_mcp::audit_tools::domain::entity::{
    AuditFormatter, AuditQueryService, SharedAuditQueryService,
};
use rigorix_mcp::audit_tools::domain::formatter_impl::AuditFormatterImpl;

use rigorix_mcp::execution_tools::application::service::{
    CheckEnforcementHandler, ExecuteHandler, PlanHandler, ValidatePlanHandler,
};
use rigorix_mcp::execution_tools::application::service_impl::{
    CheckEnforcementHandlerImpl, ExecuteHandlerImpl, PlanHandlerImpl, ValidatePlanHandlerImpl,
};
use rigorix_mcp::execution_tools::domain::entity::SharedEngineFacade;
use rigorix_mcp::execution_tools::infrastructure::repository::ExecutionRepository;
use rigorix_mcp::execution_tools::infrastructure::{
    EngineFacadeConfig, EngineFacadeImpl, InMemoryExecutionRepository,
};

use rigorix_mcp::template_tools::application::service::{
    CreateTemplateHandler, GetTemplateHandler, ListTemplatesHandler, ValidateTemplateHandler,
};
use rigorix_mcp::template_tools::application::service_impl::{
    CreateTemplateHandlerImpl, GetTemplateHandlerImpl, ListTemplatesHandlerImpl,
    ValidateTemplateHandlerImpl,
};
use rigorix_mcp::template_tools::domain::entity::SharedTemplateRepository;
use rigorix_mcp::template_tools::infrastructure::FilesystemTemplateRepository;

use rigorix_mcp::enterprise_proxy::domain::entity::SharedEnterpriseProxy;
use rigorix_mcp::enterprise_proxy::domain::value::ProxyConfig;
use rigorix_mcp::enterprise_proxy::infrastructure::EnterpriseProxyImpl;

use rigorix_mcp::mcp_server::application::service::McpToolExecutor;

// =========================================================================
// Composition Root — shared application state
// =========================================================================

/// Shared application state wired from bounded contexts.
pub struct AppState {
    // Enterprise proxy (optional)
    pub enterprise_proxy: Option<SharedEnterpriseProxy>,

    // Engine facade (direct access for approval/sign-off flows)
    engine: SharedEngineFacade,

    // Execution tools
    execute_handler: Box<dyn ExecuteHandler>,
    plan_handler: Box<dyn PlanHandler>,
    validate_plan_handler: Box<dyn ValidatePlanHandler>,
    check_enforcement_handler: Box<dyn CheckEnforcementHandler>,

    // Auth tools (ADR-008) — Some only when an IdP is configured
    // (RIGORIX_IDP_ISSUER + RIGORIX_IDP_CLIENT_ID); None keeps the tools
    // out of the live surface entirely.
    pub auth_handler: Option<Box<dyn rigorix_mcp::auth::interfaces::mcp::AuthToolHandler>>,

    // Audit tools
    read_audit_handler: Box<dyn ReadAuditHandler>,
    list_audits_handler: Box<dyn ListAuditsHandler>,
    audit_summary_handler: Box<dyn AuditSummaryHandler>,
    audit_authority_facts_handler: Box<dyn AuditAuthorityFactsHandler>,

    // Template tools
    list_templates_handler: Box<dyn ListTemplatesHandler>,
    get_template_handler: Box<dyn GetTemplateHandler>,
    create_template_handler: Box<dyn CreateTemplateHandler>,
    validate_template_handler: Box<dyn ValidateTemplateHandler>,

    // Direct access to concrete audit service for storing execution results
    audit_storage:
        std::sync::Arc<rigorix_mcp::audit_tools::infrastructure::InMemoryAuditQueryService>,

    // The ENGINE audit service (local signed-trail + delivery) so the
    // approval-resume path can re-dispatch a FINAL envelope — the pause
    // snapshot written to .rigorix/audit must not stand in for a completed
    // runbook (F-20260907-05 follow-up, 2026-09-08).
    engine_audit:
        Option<std::sync::Arc<dyn rigorix_engine::audit::application::service::AuditService>>,

    // ADR-0001 D8 / #900: the engine event bus the native server bridges into
    // its SSE `EventHub`, so `GET /events` is live during real runs.
    engine_event_bus:
        std::sync::Arc<dyn rigorix_engine::event_system::application::service::EventBusService>,

    // HMAC key used to sign envelopes stored for the read_audit cycle.
    audit_hmac_key: Option<String>,

    // Template repository for resolving template_name → plan
    template_repo: SharedTemplateRepository,

    // Live MCP server service — wired with the same handlers so the
    // `mcp_server` library module dispatches to production logic.
    pub mcp_service: Arc<dyn rigorix_mcp::mcp_server::application::service::McpServerService>,
}

/// Adapter that routes `mcp_server` protocol calls to the production handlers
/// held by the global [`AppState`].
struct AppStateExecutor;

#[async_trait::async_trait]
impl McpToolExecutor for AppStateExecutor {
    async fn execute_tool(
        &self,
        name: &str,
        arguments: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        app_state()
            .handle_tool_call(name, &arguments)
            .await
            .map_err(|e| e.to_string())
    }

    async fn read_resource(&self, uri: &str) -> Result<String, String> {
        resolve_resource(uri).await
    }
}

impl AppState {
    /// Whether an IdP is configured — i.e. whether this host is in **free mode** (#1650).
    ///
    /// Asked of the field the composition root filled, so the answer cannot drift from the handler
    /// that enforces it. Free mode is a supported choice (the documented quickstart); a caller that
    /// warns about it needs the fact, not a second reading of `RIGORIX_IDP_*`.
    pub fn auth_configured_now(&self) -> bool {
        self.auth_handler.is_some()
    }

    /// Try to initialize the enterprise proxy from environment variables.
    fn try_init_enterprise_proxy() -> Option<SharedEnterpriseProxy> {
        let api_url = std::env::var("ENTERPRISE_API_URL").ok()?;
        let api_key = std::env::var("ENTERPRISE_API_KEY").ok()?;

        let timeout = std::env::var("ENTERPRISE_TIMEOUT_SECS")
            .ok()
            .and_then(|v| v.parse().ok());
        let tls_verify = std::env::var("ENTERPRISE_TLS_VERIFY")
            .ok()
            .map(|v| !matches!(v.as_str(), "false" | "0" | "no"));
        let schema_ttl = std::env::var("ENTERPRISE_SCHEMA_TTL_SECS")
            .ok()
            .and_then(|v| v.parse().ok());

        let config = ProxyConfig::new(
            api_url, api_key, timeout, tls_verify, None, // max_retries uses default
            schema_ttl,
        )
        .ok()?;

        let proxy = EnterpriseProxyImpl::new(config).ok()?;
        let shared: SharedEnterpriseProxy = Arc::new(proxy);

        // Initialize (fetch schemas) — best-effort
        let init_shared = shared.clone();
        tokio::spawn(async move {
            match init_shared.initialize().await {
                Ok(()) => tracing::info!("Enterprise proxy initialized successfully"),
                Err(e) => tracing::warn!("Enterprise proxy init failed (will retry): {}", e),
            }
        });

        Some(shared)
    }

    /// Build the composition root with the given engine facade and template repository.
    pub fn new(
        engine: SharedEngineFacade,
        template_repo: SharedTemplateRepository,
        audit_hmac_key: Option<String>,
        auth_handler: Option<Box<dyn rigorix_mcp::auth::interfaces::mcp::AuthToolHandler>>,
        engine_audit: Option<
            std::sync::Arc<dyn rigorix_engine::audit::application::service::AuditService>,
        >,
        engine_event_bus: std::sync::Arc<
            dyn rigorix_engine::event_system::application::service::EventBusService,
        >,
        // The signed-envelope history (`<repo_root>/.rigorix/audit`). Injected
        // rather than re-derived from a path here, so the projection reads the
        // same store the engine signs into.
        audit_history: std::sync::Arc<
            dyn rigorix_engine::audit::infrastructure::repository::AuditEnvelopeRepository,
        >,
    ) -> Self {
        // ── Audit service (in-memory) ──
        let audit_storage = std::sync::Arc::new(
            rigorix_mcp::audit_tools::infrastructure::InMemoryAuditQueryService::new()
                // ADR-016: verify the HMAC of stored audit records on read —
                // a tampered envelope is refused, not returned.
                .with_hmac_key(audit_hmac_key.clone()),
        );
        let audit_query: SharedAuditQueryService = audit_storage.clone();
        let formatter: Arc<dyn AuditFormatter> = Arc::new(AuditFormatterImpl::new());

        // ── Enterprise proxy (optional) ──
        let enterprise_proxy = Self::try_init_enterprise_proxy();
        if enterprise_proxy.is_some() {
            tracing::info!("Enterprise proxy enabled");
        } else {
            tracing::info!("Enterprise proxy disabled (no config)");
        }

        Self {
            enterprise_proxy,
            engine: engine.clone(),
            execute_handler: Box::new(ExecuteHandlerImpl::new(
                engine.clone(),
                Duration::from_secs(300),
            )),
            plan_handler: Box::new(PlanHandlerImpl::new(engine.clone())),
            validate_plan_handler: Box::new(ValidatePlanHandlerImpl::new(engine.clone())),
            check_enforcement_handler: Box::new(CheckEnforcementHandlerImpl::new(engine.clone())),
            auth_handler,

            // Audit handlers
            read_audit_handler: Box::new(
                ReadAuditHandlerImpl::new(audit_query.clone(), formatter.clone())
                    .with_repository(audit_history.clone()),
            ),
            list_audits_handler: Box::new(ListAuditsHandlerImpl::new(
                audit_query.clone(),
                formatter.clone(),
            )),
            audit_summary_handler: Box::new(
                AuditSummaryHandlerImpl::new(audit_query, formatter)
                    .with_repository(audit_history.clone()),
            ),
            audit_authority_facts_handler: Box::new(AuditAuthorityFactsHandlerImpl::new(
                audit_history,
            )),

            // Template handlers
            list_templates_handler: Box::new(ListTemplatesHandlerImpl::new(template_repo.clone())),
            get_template_handler: Box::new(GetTemplateHandlerImpl::new(template_repo.clone())),
            create_template_handler: Box::new(CreateTemplateHandlerImpl::new(
                template_repo.clone(),
            )),
            validate_template_handler: Box::new(ValidateTemplateHandlerImpl::new()),
            audit_storage,
            audit_hmac_key,
            engine_audit,
            engine_event_bus,
            mcp_service: {
                // Wire the mcp_server library module to the same handlers used
                // by the stdio server, so its protocol surface is live.
                let tool_schemas = all_tool_descriptors()
                    .into_iter()
                    .filter_map(|d| {
                        let name = d["name"].as_str()?.to_string();
                        let description = d["description"].as_str().unwrap_or("").to_string();
                        let input_schema = d.get("inputSchema").cloned().unwrap_or_default();
                        Some(rigorix_mcp::mcp_server::domain::value::ToolSchema::new(
                            name,
                            description,
                            input_schema,
                        ))
                    })
                    .collect();
                let executor: Arc<dyn McpToolExecutor> = Arc::new(AppStateExecutor);
                let service = rigorix_mcp::mcp_server::application::service_impl::
                    McpServerServiceWithRepos::new(
                        Arc::new(rigorix_mcp::mcp_server::infrastructure::
                            InMemoryMcpServerRepository::new()),
                        Arc::new(rigorix_mcp::mcp_server::infrastructure::
                            InMemoryToolRegistryRepository::new()),
                        Arc::new(rigorix_mcp::mcp_server::infrastructure::
                            InMemorySessionRepository::new()),
                    )
                    .with_executor(executor, tool_schemas);
                Arc::new(service)
                    as Arc<dyn rigorix_mcp::mcp_server::application::service::McpServerService>
            },
            template_repo,
        }
    }

    /// Resolve a template name to an execution PlanTemplate via the template repository.
    async fn resolve_template_to_execution_plan(
        &self,
        template_name: &str,
    ) -> Result<rigorix_mcp::execution_tools::domain::value::PlanTemplate, HostError> {
        let template = self.template_repo.get(template_name).await.map_err(|e| {
            HostError::invalid_params(format!("Template '{template_name}' not found: {e}"))
        })?;
        let json = serde_json::to_value(&template).unwrap_or_default();
        serde_json::from_value(json).map_err(|e| {
            HostError::invalid_params(format!("Failed to convert template '{template_name}': {e}"))
        })
    }

    /// Active session identity (L1/L2, F-20260907-05): the engine
    /// IdentityRef from the auth handler when a claim exists — including a
    /// claim tagged `unverified` (#1277): the engine distinguishes "cannot
    /// check" from "no claim", and collapsing the two made the refusal tell a
    /// caller who had just logged in to log in again. None only when there is
    /// no claim at all. Server-side truth — rigorix_run / rigorix_execute /
    /// rigorix_validate_plan inject this; caller-supplied `author` stays
    /// display-only for policy purposes.
    async fn session_identity(&self) -> Option<rigorix_engine::identity::IdentityRef> {
        match &self.auth_handler {
            Some(handler) => handler.current_engine_identity().await,
            None => None,
        }
    }

    /// The verifier's recorded cause for an unattested claim, injected beside
    /// `identity` (#1285).
    ///
    /// The engine sees only that the source is `unverified`; it cannot tell
    /// whether discovery failed or the JWKS fetch did. This process can, so it
    /// hands over what its verifier recorded and the refusal quotes it instead
    /// of naming a stage. `None` when nothing is recorded — the refusal then
    /// states the condition without a cause.
    async fn session_verification_failure(&self) -> Option<String> {
        match &self.auth_handler {
            Some(handler) => handler.verification_failure().await,
            None => None,
        }
    }

    /// Route a tool call by name to the appropriate handler.
    pub async fn handle_tool_call(
        &self,
        tool_name: &str,
        params: &serde_json::Value,
    ) -> Result<serde_json::Value, HostError> {
        match tool_name {
            // Execution tools
            "rigorix_execute" => {
                let mut input: rigorix_mcp::execution_tools::application::dto::ExecuteInput =
                    serde_json::from_value(params.clone())
                        .map_err(|e| HostError::invalid_params(format!("Invalid input: {e}")))?;

                // Resolve template → plan if template_name is provided
                let template_name = if let Some(ref name) = input.template_name {
                    if input.plan.is_none() {
                        let plan = self.resolve_template_to_execution_plan(name).await?;
                        input.plan = Some(plan);
                    }
                    Some(name.clone())
                } else {
                    None
                };

                // Require at least a plan or template_name
                if input.plan.is_none() {
                    return Err(HostError::invalid_params(
                        "Either 'plan' or 'template_name' must be provided",
                    ));
                }

                let template_name_for_audit = template_name
                    .or_else(|| input.plan.as_ref().map(|p| p.name().to_string()))
                    .unwrap_or_else(|| "unknown".to_string());

                // L2 (F-20260907-05): bind the run to the ATTESTED session
                // identity — caller-supplied params never set the policy
                // principal.
                input.identity = self.session_identity().await;
                // #1285 — and why the claim was not attested, when recorded.
                input.identity_verification_failure = self.session_verification_failure().await;

                let result = self
                    .execute_handler
                    .handle(input)
                    .await
                    .map_err(HostError::from)?;
                let json_result: serde_json::Value =
                    serde_json::from_str(&result.content[0].text).unwrap_or_default();

                // Store an audit record for the read_audit cycle — REAL envelope
                // built from the actual run result (steps, status, duration),
                // signed with the configured HMAC key when present.
                if let Some(execution_id_str) = json_result["execution_id"].as_str()
                    && let Ok(exec_id) = uuid::Uuid::parse_str(execution_id_str)
                {
                    let envelope = build_envelope_from_run(
                        &json_result,
                        exec_id,
                        template_name_for_audit,
                        &self.audit_hmac_key,
                        None,
                        Vec::new(),
                        Vec::new(),
                        Vec::new(),
                        Vec::new(),
                    );
                    let _ = self.audit_storage.store(envelope);
                }

                Ok(json_result)
            }
            "rigorix_plan" => {
                let input: rigorix_mcp::execution_tools::application::dto::PlanInput =
                    serde_json::from_value(params.clone())
                        .map_err(|e| HostError::invalid_params(format!("Invalid input: {e}")))?;

                // Load full template (with version, tags, timestamps)
                let template = self
                    .template_repo
                    .get(&input.template_name)
                    .await
                    .map_err(|e| {
                        HostError::invalid_params(format!(
                            "Template '{}' not found: {e}",
                            input.template_name
                        ))
                    })?;

                let result = self
                    .plan_handler
                    .handle(&template)
                    .await
                    .map_err(HostError::from)?;

                Ok(serde_json::from_str(&result.content[0].text).unwrap_or_default())
            }
            "rigorix_run" => {
                let temp_name = params["template_name"].as_str().unwrap_or_default();

                // Load template via repo (handles both [[steps]] and [[nodes]] formats)
                let plan = self.resolve_template_to_execution_plan(temp_name).await?;

                // Execute via EngineFacade::execute() which uses run_from_template()
                // with evaluate_score from the converted steps
                let exec_input = rigorix_mcp::execution_tools::application::dto::ExecuteInput {
                    plan: Some(plan),
                    template_name: Some(temp_name.to_string()),
                    execution_id: params["execution_id"]
                        .as_str()
                        .and_then(|s| uuid::Uuid::parse_str(s).ok()),
                    repository: params["repository"].as_str().map(|s| s.to_string()),
                    author: params["author"].as_str().map(|s| s.to_string()),
                    identity: self.session_identity().await,
                    identity_verification_failure: self.session_verification_failure().await,
                    // #1630: the declaration travels with the request. Absent is a fact about this
                    // call — the response names which of the three "no digest" states it is in.
                    receipt: params.get("receipt").cloned(),
                };

                let result = self
                    .execute_handler
                    .handle(exec_input)
                    .await
                    .map_err(HostError::from)?;
                let json_result: serde_json::Value =
                    serde_json::from_str(&result.content[0].text).unwrap_or_default();

                // Store audit record — REAL envelope from the run result.
                if let Some(execution_id_str) = json_result["execution_id"].as_str()
                    && let Ok(exec_id) = uuid::Uuid::parse_str(execution_id_str)
                {
                    let template_name = params["template_name"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                    let envelope = build_envelope_from_run(
                        &json_result,
                        exec_id,
                        template_name,
                        &self.audit_hmac_key,
                        None,
                        Vec::new(),
                        Vec::new(),
                        Vec::new(),
                        Vec::new(),
                    );
                    let _ = self.audit_storage.store(envelope);
                }

                Ok(json_result)
            }
            "rigorix_validate_plan" => {
                let mut input: rigorix_mcp::execution_tools::application::dto::ValidateInput =
                    serde_json::from_value(params.clone())
                        .map_err(|e| HostError::invalid_params(format!("Invalid input: {e}")))?;
                // L1: preview must refuse require_identity steps the same way
                // the run would — inject the attested session identity.
                input.identity = self.session_identity().await;
                let result = self
                    .validate_plan_handler
                    .handle(input)
                    .await
                    .map_err(HostError::from)?;
                Ok(serde_json::from_str(&result.content[0].text).unwrap_or_default())
            }
            "rigorix_check_enforcement" => {
                let result = self
                    .check_enforcement_handler
                    .handle()
                    .await
                    .map_err(HostError::from)?;
                Ok(serde_json::from_str(&result.content[0].text).unwrap_or_default())
            }
            "rigorix_approve_execution" => {
                use rigorix_mcp::execution_tools::domain::value::ExecutionId;

                let execution_id = params["execution_id"]
                    .as_str()
                    .and_then(|s| uuid::Uuid::parse_str(s).ok())
                    .ok_or_else(|| HostError::invalid_params("Invalid or missing execution_id"))?;
                let step_names: Vec<String> = params["step_names"]
                    .as_array()
                    .ok_or_else(|| HostError::invalid_params("Missing step_names array"))?
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect();
                if step_names.is_empty() {
                    return Err(HostError::invalid_params(
                        "step_names must contain at least one step name",
                    ));
                }

                // L2 (F-20260907-05): bind the approval to the ATTESTED session
                // identity — never to caller-claimable params. Auth configured
                // + unattested session → refused (approval needs a principal).
                let auth_configured = self.auth_handler.is_some();
                let session_claim = self.session_identity().await;
                let identity =
                    resolve_approval_identity(params, session_claim.as_ref(), auth_configured)
                        .map_err(HostError::invalid_params)?;

                let approval = self
                    .engine
                    .approve_execution(&ExecutionId::from_uuid(execution_id), step_names, identity)
                    .await
                    .map_err(HostError::from)?;

                // After a resumed approval, refresh the audit envelope with the
                // FINAL run state (all steps, statuses) so rigorix_read_audit
                // shows the completed runbook — not the stale paused snapshot.
                let mut final_state = None;
                if approval.resumed()
                    && let Ok(state) = self
                        .engine
                        .execution_state(&ExecutionId::from_uuid(execution_id))
                        .await
                {
                    // Reuse the stored envelope's template name if present.
                    let stored_template = self
                        .audit_storage
                        .read_audit(&ExecutionId::from_uuid(execution_id))
                        .await
                        .ok()
                        .and_then(|e| e.template_name().map(|s| s.to_string()))
                        .unwrap_or_else(|| "unknown".to_string());
                    let steps: Vec<serde_json::Value> = state
                        .node_states
                        .values()
                        .map(|s| {
                            serde_json::json!({
                                "step_name": s.node_name,
                                "success": s.status == "completed",
                                "error": s.last_error,
                                "duration_ms": s.last_duration_ms.unwrap_or(0),
                            })
                        })
                        .collect();
                    let refreshed = serde_json::json!({
                        "execution_id": execution_id.to_string(),
                        "status": if state.is_complete && state.failed_count == 0 {
                            "Completed"
                        } else if state.failed_count > 0 {
                            "Failed"
                        } else {
                            "PendingApproval"
                        },
                        "duration_ms": state.total_duration_ms,
                        "steps": steps,
                    });
                    // Use the REAL run start time from the engine session so
                    // the envelope's Started/Completed reflect the actual run.
                    let run_started = state.started_at.unwrap_or_else(chrono::Utc::now);

                    // ISSUE-EVIDENCE-PRESERVATION: the resumed run's REAL
                    // events live on the shared bus (approve does not drain
                    // them). Query them so every finding array survives into
                    // the read surface — previously the envelope was built
                    // from node_states only, so precondition/sequence/
                    // requirement findings were silently dropped.
                    let real_refs = self.execution_event_refs(execution_id).await;
                    let mcp_events: Vec<_> =
                        real_refs.iter().map(mcp_event_from_audit_ref).collect();
                    // Derive the finding arrays from the REAL events with the
                    // same derivation the engine envelope factory uses.
                    use rigorix_engine::audit::application::envelope_factory_impl::AuditEnvelopeFactoryImpl;
                    let pre_findings =
                        AuditEnvelopeFactoryImpl::precondition_findings_from_events(&real_refs);
                    let seq_findings =
                        AuditEnvelopeFactoryImpl::sequence_policy_findings_from_events(&real_refs);
                    let req_findings =
                        AuditEnvelopeFactoryImpl::requirement_findings_from_events(&real_refs);
                    let envelope = build_envelope_from_run(
                        &refreshed,
                        execution_id,
                        stored_template.clone(),
                        &self.audit_hmac_key,
                        Some(run_started),
                        mcp_events,
                        pre_findings.iter().map(mcp_precondition_finding).collect(),
                        seq_findings.iter().map(mcp_sequence_finding).collect(),
                        req_findings.iter().map(mcp_requirement_finding).collect(),
                    );
                    let _ = self.audit_storage.store(envelope);
                    final_state = Some(state.clone());

                    // F-20260907-05 follow-up (2026-09-08): re-dispatch a FINAL
                    // engine envelope so the signed local trail (.rigorix/audit)
                    // reflects the COMPLETED runbook — the pause-point snapshot
                    // written when the run paused must not stand in for a
                    // completed run. Same execution_id => LocalAuditEnvelope
                    // Repository.save overwrites the pause file.
                    if let Some(audit) = &self.engine_audit {
                        use rigorix_engine::audit::application::dto::BuildEnvelopeInput;
                        use rigorix_engine::audit::domain::{EventStatus, ExecutionEventRef};
                        // Synthesized node/approval projection — a defensive
                        // floor merged UNDER the real events (de-duplicated),
                        // so node/approval evidence is present even if the bus
                        // window missed it. The finding arrays are derived from
                        // the REAL events by the engine factory.
                        let synthesized: Vec<ExecutionEventRef> = state
                            .node_states
                            .iter()
                            .filter(|(_, s)| s.status == "completed" || s.status == "failed")
                            .map(|(node_id, s)| {
                                let ok = s.status == "completed";
                                ExecutionEventRef {
                                    event_type: if ok {
                                        "node_completed".to_string()
                                    } else {
                                        "node_failed".to_string()
                                    },
                                    summary: format!("step {}", s.node_name),
                                    occurred_at: chrono::Utc::now(),
                                    correlation_id: None,
                                    status: if ok {
                                        EventStatus::Success
                                    } else {
                                        EventStatus::Failure
                                    },
                                    // node_id joins the synthesized floor to
                                    // the gate's terminal event, so a refusal
                                    // that already published one is not counted
                                    // twice (#1232).
                                    payload: Some(serde_json::json!({
                                        "step_name": s.node_name,
                                        "node_id": node_id.to_string(),
                                    })),
                                }
                            })
                            .collect();
                        // #1234: the engine publishes `approval_recorded`
                        // when it grants an approval. The resumer's claim is
                        // attestation, not a second approval fact — it lives in
                        // `identity` below. Do not synthesize an approval row.
                        let events = merge_execution_event_refs(real_refs, synthesized);
                        let attribution = resume_attribution(&state);
                        let _ = audit
                            .build_and_send(BuildEnvelopeInput {
                                execution_id,
                                template_id: stored_template.clone(),
                                planning_prompt: String::new(),
                                events,
                                source: Some("rigorix_mcp".to_string()),
                                // #1609: the attribution is the run's, not the resumer's. It comes
                                // from the paused state the engine recorded at run time, so the
                                // refreshed envelope agrees with the one sealed for this execution
                                // instead of contradicting it in exactly the fields that answer
                                // "who did this, on what repository". `None` here means the run
                                // recorded none — never that this path declined to carry it.
                                repository: attribution.0.clone(),
                                author: attribution.1.clone(),
                                identity: session_claim.clone(),
                                effect_key: None,
                                producer_id: None,
                                sequence: None,
                                prev_hash: None,
                                history_policy: None,
                                total_tokens: 0,
                                duration_ms: state.total_duration_ms,
                                git_commit: None,
                                git_branch: None,
                                model_version: None,
                                planning_prompt_content: None,
                                file_paths: Vec::new(),
                                metadata: None,
                                sign: true,
                                scoring_results: Default::default(),
                                receipt_digest: None,
                                attestation_digest: None,
                            })
                            .await;
                    }
                }

                // #1656: **the message is generated from what the store now holds**, and a call
                // that recorded nothing is an error — never `isError: false` with a sentence saying
                // it was recorded. The audit's case: without an `approver_id` in binding mode
                // `approvals.json` stayed empty, the run stayed `PendingApproval`, and the message
                // read "Approval recorded — more steps still pending". The engine already refuses
                // that; the MCP layer is where the refusal was lost.
                //
                // A step name the run does not have is the same shape: the request asked for
                // something that was not there, and reporting success would attest a decision about
                // a step nobody approved.
                if !approval.not_found().is_empty() {
                    return Err(HostError::invalid_params(format!(
                        "no step named {} is pending approval in execution {}. Approved: {:?}. An \
                         approval of a step that does not exist records nothing, so this call did \
                         not succeed — read the execution's pending steps and retry (#1656)",
                        approval
                            .not_found()
                            .iter()
                            .map(|name| format!("`{name}`"))
                            .collect::<Vec<_>>()
                            .join(", "),
                        approval.execution_id(),
                        approval.approved_steps(),
                    )));
                }
                if approval.approved_steps().is_empty() && !approval.resumed() {
                    return Err(HostError::invalid_params(format!(
                        "the approval recorded nothing: no step of execution {} was approved and the \
                         run did not resume (still pending: {:?}). In binding mode this means the \
                         approver identity was refused, or the store is not armed — the store is the \
                         authority and it is empty, so there is no success to report (#1656)",
                        approval.execution_id(),
                        approval.still_pending(),
                    )));
                }
                Ok(serde_json::json!({
                    "execution_id": approval.execution_id().to_string(),
                    "approved_steps": approval.approved_steps(),
                    "not_found": approval.not_found(),
                    "still_pending": approval.still_pending(),
                    "denied": approval.denied(),
                    "resumed": approval.resumed(),
                    "message": if approval.resumed() {
                        "Approved — execution resumed".to_string()
                    } else {
                        format!(
                            "Approval recorded for {} step(s) — execution paused with {} still \
                             pending",
                            approval.approved_steps().len(),
                            approval.still_pending().len()
                        )
                    },
                    "final_state": final_state.map(|s| serde_json::json!({
                        "is_complete": s.is_complete,
                        "completed_count": s.completed_count,
                        "failed_count": s.failed_count,
                        "total_nodes": s.total_nodes,
                    })),
                }))
            }

            // Audit tools
            "rigorix_read_audit" => {
                let input = serde_json::from_value(params.clone())
                    .map_err(|e| HostError::invalid_params(format!("Invalid input: {e}")))?;
                let result = self
                    .read_audit_handler
                    .handle(input)
                    .await
                    .map_err(HostError::from)?;
                // The handler may return markdown (text format) or JSON — pass
                // the text through, only parsing when it is actually JSON.
                let text = &result.content[0].text;
                Ok(serde_json::from_str(text)
                    .unwrap_or_else(|_| serde_json::Value::String(text.clone())))
            }
            "rigorix_list_audits" => {
                let input = serde_json::from_value(params.clone())
                    .map_err(|e| HostError::invalid_params(format!("Invalid input: {e}")))?;
                let result = self
                    .list_audits_handler
                    .handle(input)
                    .await
                    .map_err(HostError::from)?;
                let text = &result.content[0].text;
                Ok(serde_json::from_str(text)
                    .unwrap_or_else(|_| serde_json::Value::String(text.clone())))
            }
            "rigorix_audit_summary" => {
                let input = serde_json::from_value(params.clone())
                    .map_err(|e| HostError::invalid_params(format!("Invalid input: {e}")))?;
                let result = self
                    .audit_summary_handler
                    .handle(input)
                    .await
                    .map_err(HostError::from)?;
                // A summary that cannot be produced must say so. Degrading a
                // formatter/parse failure to `null` made "no audits" and "the
                // tool is broken" indistinguishable (#1224).
                serde_json::from_str(&result.content[0].text).map_err(|e| {
                    HostError::internal(format!("audit summary is not valid JSON: {e}"))
                })
            }
            "rigorix_audit_authority_facts" => {
                let input = serde_json::from_value(params.clone())
                    .map_err(|e| HostError::invalid_params(format!("Invalid input: {e}")))?;
                let result = self
                    .audit_authority_facts_handler
                    .handle(input)
                    .await
                    .map_err(HostError::from)?;
                // Structured on purpose: the caller verifies the bundle by
                // re-derivation, so a non-JSON payload must fail loudly rather
                // than degrade into an unverifiable string.
                serde_json::from_str(&result.content[0].text).map_err(|e| {
                    HostError::internal(format!("authority-fact bundle is not valid JSON: {e}"))
                })
            }

            // Template tools
            "rigorix_list_templates" => {
                let filter = serde_json::from_value(params.clone())
                    .map_err(|e| HostError::invalid_params(format!("Invalid input: {e}")))?;
                let result = self
                    .list_templates_handler
                    .handle(&filter)
                    .await
                    .map_err(HostError::from)?;
                Ok(serde_json::from_str(&result.content[0].text).unwrap_or_default())
            }
            "rigorix_get_template" => {
                let input = serde_json::from_value(params.clone())
                    .map_err(|e| HostError::invalid_params(format!("Invalid input: {e}")))?;
                let result = self
                    .get_template_handler
                    .handle(&input)
                    .await
                    .map_err(HostError::from)?;
                Ok(serde_json::from_str(&result.content[0].text).unwrap_or_default())
            }
            "rigorix_create_template" => {
                let input = serde_json::from_value(params.clone())
                    .map_err(|e| HostError::invalid_params(format!("Invalid input: {e}")))?;
                let result = self
                    .create_template_handler
                    .handle(&input)
                    .await
                    .map_err(HostError::from)?;
                Ok(serde_json::from_str(&result.content[0].text).unwrap_or_default())
            }
            "rigorix_validate_template" => {
                let input = serde_json::from_value(params.clone())
                    .map_err(|e| HostError::invalid_params(format!("Invalid input: {e}")))?;
                let result = self
                    .validate_template_handler
                    .handle(&input)
                    .await
                    .map_err(HostError::from)?;
                Ok(serde_json::from_str(&result.content[0].text).unwrap_or_default())
            }

            // Usage guide tool
            "rigorix_get_usage_guide" => {
                Ok(rigorix_mcp::usage_guide::interfaces::mcp::handle_get_usage_guide())
            }

            // Auth tools (ADR-008) — optional; present only when an IdP is
            // configured (RIGORIX_IDP_ISSUER + RIGORIX_IDP_CLIENT_ID).
            "rigorix_auth_login" | "rigorix_auth_status" | "rigorix_auth_logout" => {
                let Some(handler) = &self.auth_handler else {
                    return Err(HostError::not_authenticated(
                        "auth tools are not configured — set RIGORIX_IDP_ISSUER and RIGORIX_IDP_CLIENT_ID (see .pi/architecture/modules/auth.md)",
                    ));
                };
                let result = match tool_name {
                    "rigorix_auth_login" => handler.handle_auth_login(params.clone()).await,
                    "rigorix_auth_status" => handler.handle_auth_status(params.clone()).await,
                    _ => handler.handle_auth_logout(params.clone()).await,
                };
                result.map_err(HostError::from)
            }

            _ => Err(HostError::method_not_found(tool_name)),
        }
    }

    /// The engine event bus (ADR-0001 D8 / #900). The native server bridges
    /// this into its SSE `EventHub` so `GET /events` emits live run events —
    /// the SAME bus the orchestrator/executor publish into (never a second
    /// source).
    pub fn engine_event_bus(
        &self,
    ) -> std::sync::Arc<dyn rigorix_engine::event_system::application::service::EventBusService>
    {
        std::sync::Arc::clone(&self.engine_event_bus)
    }

    /// Query the shared bus for an execution's REAL events, as audit refs.
    ///
    /// ISSUE-EVIDENCE-PRESERVATION: the approval-resume path must build its
    /// final envelope from the run's actual event stream (findings included),
    /// not a synthesized `node_states` projection. The resumed run's events
    /// remain on the bus because the approval flow does not drain them.
    ///
    /// Best-effort: a query error yields an empty list so the caller's
    /// synthesized floor still produces a valid (if less complete) envelope —
    /// never a hard failure of the approval itself.
    async fn execution_event_refs(
        &self,
        execution_id: uuid::Uuid,
    ) -> Vec<rigorix_engine::audit::domain::ExecutionEventRef> {
        use rigorix_engine::event_system::application::dto::QueryEventsInput;

        match self
            .engine_event_bus
            .query_events(QueryEventsInput {
                execution_id: Some(execution_id),
                event_type: None,
                after_sequence: None,
                limit: None,
                after_timestamp: None,
                before_timestamp: None,
            })
            .await
        {
            Ok(out) => out
                .events
                .iter()
                .map(|persisted| audit_ref_from_engine_event(&persisted.event))
                .collect(),
            Err(error) => {
                tracing::warn!(
                    %execution_id,
                    %error,
                    "could not query real execution events for the audit envelope — \
                     falling back to the synthesized node/approval projection"
                );
                Vec::new()
            }
        }
    }
}

// =========================================================================
// Real Engine Builder — constructs EngineFacadeImpl from rigorix-engine services
// =========================================================================

// ── Helpers ──────────────────────────────────────────────────────────────

/// L2 approval binding (F-20260907-05): resolve the identity recorded on an
/// approval from the ATTESTED session, never from caller-claimable params.
///
/// - No auth configured (legacy/local flows): caller-supplied params pass
///   through unchanged (no IdP to attest against).
/// - Auth configured + no attested session: REFUSE — an approval must bind
///   to a real attested principal (run rigorix_auth_login).
/// - Auth configured + attested session: approver_id = the claim's subject
///   (server truth), token_claims_ref = a server-derived verified reference
///   (`oidc-device:<issuer>#<subject>`). Caller-supplied approver_id /
///   token_claims_ref are ignored as identity; `authority` remains
///   display-only metadata.
fn resolve_approval_identity(
    params: &serde_json::Value,
    claim: Option<&rigorix_engine::identity::IdentityRef>,
    auth_configured: bool,
) -> Result<Option<rigorix_mcp::execution_tools::domain::value::ApprovalIdentity>, String> {
    use rigorix_mcp::execution_tools::domain::value::ApprovalIdentity;

    if !auth_configured {
        let identity = ApprovalIdentity {
            approver_id: params["approver_id"].as_str().map(|s| s.to_string()),
            authority: params["authority"].as_str().map(|s| s.to_string()),
            token_claims_ref: params["token_claims_ref"].as_str().map(|s| s.to_string()),
        };
        return Ok((identity.approver_id.is_some()
            || identity.authority.is_some()
            || identity.token_claims_ref.is_some())
        .then_some(identity));
    }

    let claim = claim.ok_or_else(|| {
        "approval requires an attested identity — run rigorix_auth_login first".to_string()
    })?;
    Ok(Some(ApprovalIdentity {
        // Server truth: the attested subject — never the caller's string.
        approver_id: Some(claim.subject.clone()),
        // Display-only provenance (e.g. "device-flow:…") — captured fact.
        authority: params["authority"].as_str().map(|s| s.to_string()),
        // Verified reference derived from the attested claim.
        token_claims_ref: Some(format!("oidc-device:{}#{}", claim.issuer, claim.subject)),
    }))
}

/// Build a REAL audit envelope from an execution run's JSON result.
///
/// The run result (rigorix_execute / rigorix_run) contains the actual steps,
/// status, and duration. We convert those into ExecutionStep records and sign
/// with the configured HMAC key (when present) — replacing the old fabricated
/// `create_sample` ("sample-hmac") so rigorix_read_audit returns honest
/// evidence: steps that actually ran, with a verifiable signature.
///
/// `events` and the three finding arrays are the REAL evidence captured from
/// the run's event stream (ISSUE-EVIDENCE-PRESERVATION); they are signed as
/// part of the envelope so they cannot be stripped without breaking the HMAC.
#[allow(clippy::too_many_arguments)]
fn build_envelope_from_run(
    json_result: &serde_json::Value,
    exec_id: uuid::Uuid,
    template_name: String,
    hmac_key: &Option<String>,
    started_at: Option<chrono::DateTime<chrono::Utc>>,
    events: Vec<rigorix_mcp::audit_tools::domain::value::ExecutionEvent>,
    precondition_findings: Vec<rigorix_mcp::audit_tools::domain::value::PreconditionFinding>,
    sequence_policy_findings: Vec<rigorix_mcp::audit_tools::domain::value::SequencePolicyFinding>,
    requirement_findings: Vec<rigorix_mcp::audit_tools::domain::value::RequirementFinding>,
) -> rigorix_mcp::audit_tools::domain::value::AuditEnvelope {
    use rigorix_mcp::audit_tools::domain::value::ExecutionStep;
    use rigorix_mcp::execution_tools::domain::value::ExecutionStatus as McpStatus;

    let status = match json_result["status"].as_str().unwrap_or("") {
        "Completed" => McpStatus::Completed,
        "Failed" => McpStatus::Failed,
        "PartialFailure" | "PartialFailed" => McpStatus::PartialFailed,
        "Cancelled" => McpStatus::Cancelled,
        "PendingApproval" => McpStatus::PendingApproval,
        _ => McpStatus::Completed,
    };
    let duration_ms = json_result["duration_ms"].as_u64().unwrap_or(0);

    let steps: Vec<ExecutionStep> = json_result["steps"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|s| {
                    ExecutionStep::new(
                        s["step_name"].as_str().unwrap_or("?").to_string(),
                        s["success"].as_bool().unwrap_or(false),
                        s["error"].as_str().map(|e| e.to_string()),
                        s["output"].clone(),
                        s["duration_ms"].as_u64().unwrap_or(0),
                    )
                })
                .collect()
        })
        .unwrap_or_default();

    rigorix_mcp::audit_tools::infrastructure::InMemoryAuditQueryService::build_from_run_full(
        exec_id,
        status,
        Some(template_name),
        duration_ms,
        steps,
        events,
        hmac_key.as_deref(),
        started_at.unwrap_or_else(chrono::Utc::now),
        precondition_findings,
        sequence_policy_findings,
        requirement_findings,
    )
}

/// Convert a REAL engine event into an audit `ExecutionEventRef`.
///
/// Unlike the old synthesized `node_states` projection, this carries the event
/// type, summary, timestamp, correlation id and payload — so finding events
/// (`precondition_checked`, `sequence_rule_matched`, `requirement_unmet`, …)
/// survive into the envelope and derive their finding arrays.
fn audit_ref_from_engine_event(
    event: &rigorix_engine::event_system::domain::ExecutionEvent,
) -> rigorix_engine::audit::domain::ExecutionEventRef {
    use rigorix_engine::audit::domain::{EventStatus, ExecutionEventRef};
    use rigorix_engine::orchestrator::domain::record::EventInfoStatus;

    let status = match event.event_info_status() {
        EventInfoStatus::Failure => EventStatus::Failure,
        EventInfoStatus::Info | EventInfoStatus::Success => EventStatus::Success,
    };
    ExecutionEventRef {
        event_type: event.event_type_name().to_string(),
        summary: event.summary(),
        occurred_at: *event.timestamp(),
        correlation_id: Some(*event.execution_id()),
        status,
        payload: event.payload_json(),
    }
}

/// Convert an audit `ExecutionEventRef` into the MCP-facing `ExecutionEvent`.
fn mcp_event_from_audit_ref(
    e: &rigorix_engine::audit::domain::ExecutionEventRef,
) -> rigorix_mcp::audit_tools::domain::value::ExecutionEvent {
    use rigorix_engine::audit::domain::EventStatus as AuditStatus;
    use rigorix_mcp::audit_tools::domain::value::{EventStatus as McpEventStatus, ExecutionEvent};

    let status = match e.status {
        AuditStatus::Success => McpEventStatus::Success,
        AuditStatus::Failure => McpEventStatus::Failure,
        AuditStatus::Skipped => McpEventStatus::Skipped,
        AuditStatus::Cancelled => McpEventStatus::Cancelled,
    };
    ExecutionEvent::new(
        e.event_type.clone(),
        e.summary.clone(),
        e.occurred_at,
        e.correlation_id,
        status,
    )
}

/// Convert an engine precondition finding into the MCP-facing value object.
fn mcp_precondition_finding(
    f: &rigorix_engine::audit::domain::PreconditionFindingRef,
) -> rigorix_mcp::audit_tools::domain::value::PreconditionFinding {
    rigorix_mcp::audit_tools::domain::value::PreconditionFinding::new(
        f.precondition_id.clone(),
        f.step.clone(),
        f.outcome.clone(),
        f.exit_code,
        f.inputs_hash.clone(),
        f.checked_at,
        f.summary.clone(),
        f.check_digest.clone(),
        f.authority_digest.clone(),
        f.check_writable,
        f.attribution.clone(),
    )
}

/// Convert an engine sequence-policy finding into the MCP-facing value object.
fn mcp_sequence_finding(
    f: &rigorix_engine::audit::domain::SequencePolicyFindingRef,
) -> rigorix_mcp::audit_tools::domain::value::SequencePolicyFinding {
    rigorix_mcp::audit_tools::domain::value::SequencePolicyFinding::new(
        f.rule_id.clone(),
        f.action.clone(),
        f.later_step.clone(),
        f.matched_indices.clone(),
        f.summary.clone(),
    )
}

/// Convert an engine requirement finding into the MCP-facing value object.
fn mcp_requirement_finding(
    f: &rigorix_engine::audit::domain::RequirementFindingRef,
) -> rigorix_mcp::audit_tools::domain::value::RequirementFinding {
    rigorix_mcp::audit_tools::domain::value::RequirementFinding::new(
        f.requirement_id.clone(),
        f.step.clone(),
        f.action.clone(),
        f.unmet.clone(),
        f.summary.clone(),
    )
}

/// Stable identity of an event for de-duplication when merging the REAL event
/// stream with the synthesized node/approval projection.
fn event_ref_identity(e: &rigorix_engine::audit::domain::ExecutionEventRef) -> String {
    let subject = e
        .payload
        .as_ref()
        .and_then(|p| {
            p.get("node_id")
                .or_else(|| p.get("step_name"))
                .or_else(|| p.get("node_name"))
                .or_else(|| p.get("step"))
        })
        .and_then(|v| v.as_str())
        .unwrap_or("");
    format!("{}:{}", e.event_type, subject)
}

/// Merge the REAL run events with the synthesized node/approval projection,
/// de-duplicated by `(event_type, subject)`.
///
/// Real events win; the synthesized projection only fills subjects the real
/// stream did not carry (e.g. a bus window that missed the node events), so
/// the signed envelope never regresses to an evidence-empty event list.
fn merge_execution_event_refs(
    real: Vec<rigorix_engine::audit::domain::ExecutionEventRef>,
    synthesized: Vec<rigorix_engine::audit::domain::ExecutionEventRef>,
) -> Vec<rigorix_engine::audit::domain::ExecutionEventRef> {
    let mut seen: std::collections::HashSet<String> = real.iter().map(event_ref_identity).collect();
    let mut merged = real;
    for e in synthesized {
        if seen.insert(event_ref_identity(&e)) {
            merged.push(e);
        }
    }
    merged
}

/// Load a deserializable config struct from the repo's configuration file.
///
/// For `rigorix.toml` this uses the engine's canonical resolver
/// (`.rigorix/rigorix.toml`, legacy root `rigorix.toml` fallback — #1720).
pub fn load_toml_config<T: serde::de::DeserializeOwned + Default>(
    repo_root: &str,
    filename: &str,
) -> T {
    let root = std::path::PathBuf::from(repo_root);
    let path = if filename == "rigorix.toml" {
        rigorix_engine::configuration::paths::find_project_config(&root)
            .unwrap_or_else(|| root.join(filename))
    } else {
        root.join(filename)
    };
    match std::fs::read_to_string(&path) {
        Ok(content) => toml::from_str(&content).unwrap_or_else(|e| {
            tracing::warn!("Failed to parse {} ({}); using defaults", path.display(), e);
            T::default()
        }),
        Err(e) => {
            tracing::warn!("Cannot read {} ({}); using defaults", path.display(), e);
            T::default()
        }
    }
}

/// Resolve the effective permission mode for the MCP engine.
///
/// Resolution order: .rigorix/rigorix.toml `permission_mode` → `RIGORIX_PERMISSION_MODE`
/// env var → `workspace_write` (safe default). Accepts both
/// `dangerous_full_access` (action.yml spelling) and `danger_full_access`
/// (engine serde spelling).
fn resolve_mcp_permission_mode(configured: Option<&String>) -> Result<PermissionMode, HostError> {
    let raw = configured
        .cloned()
        .or_else(|| std::env::var("RIGORIX_PERMISSION_MODE").ok());
    match raw {
        // Unset is not the same question as unrecognized (#1487).
        None => Ok(PermissionMode::WorkspaceWrite),
        Some(value) => PermissionMode::parse_host_value(&value)
            .map_err(|error| HostError::invalid_params(error.to_string())),
    }
}

// `.rigorix/hooks.toml` is read by the governed assembly (ADR-025 D1): this host asked for hooks with
// `ExecutorPolicy::hooks`, and the rule for a malformed file lives beside the other seams.

/// GAP-A-07: mock classifier fallback (also used by e2e tests).
fn mock_classifier() -> Box<dyn rigorix_engine::planning::domain::classification::Classifier> {
    use rigorix_engine::planning::application::MockClassifier;
    Box::new(
        MockClassifier::default()
            // Catch-all: empty string matches any intent input
            .with_match("", "default", 0.1)
            .with_match("e2e-test-plan", "e2e-test-plan", 1.0)
            .with_match("default", "default", 0.9),
    )
}

/// Build a real EngineFacadeImpl by constructing all required engine sub-services.
/// ADR-008: optional OIDC device-flow surface — `rigorix_auth_login`,
/// `rigorix_auth_status`, `rigorix_auth_logout`.
///
/// Enabled by the canonical env surface (`RIGORIX_IDP_ISSUER` +
/// `RIGORIX_IDP_CLIENT_ID`, mirrors `.rigorix/auth.toml` `[auth]`; optional
/// `RIGORIX_IDP_CLIENT_SECRET`, `RIGORIX_IDP_ACCESS_TOKEN_TTL_SECS`).
/// Returns `None` when unconfigured or any piece fails to initialize —
/// auth tools then stay out of the live surface (no behavior change).
///
/// Keychain: OS keychain by default; headless/CI can opt into the explicit
/// plaintext fallback with `RIGORIX_AUTH_PLAINTEXT_DIR` (never automatic).
/// The attribution a **resumed** envelope re-sends: the run's own, read from the paused
/// state the engine recorded when the run was triggered (#1609).
///
/// Two producers build an envelope for one execution — the run door and the resume path —
/// and a second construction that writes `None` for fields the first filled is a second
/// answer to "who did this, on what repository". Reading both from the state makes the
/// agreement structural rather than a convention: `None` here means the run recorded no
/// attribution, which is a different fact from this path declining to carry it.
fn resume_attribution(
    state: &rigorix_mcp::execution_tools::domain::value::ExecutionStateInfo,
) -> (Option<String>, Option<String>) {
    (state.repository.clone(), state.author.clone())
}

pub async fn build_auth_handler()
-> Option<Box<dyn rigorix_mcp::auth::interfaces::mcp::AuthToolHandler>> {
    use rigorix_mcp::auth::application::factory::{AuthServiceFactory, AuthServiceFactoryImpl};
    use rigorix_mcp::auth::domain::config::IdpConfig;
    use rigorix_mcp::auth::infrastructure::{
        HttpIdpClient, InMemoryTokenProvider, KeychainStoreImpl,
    };
    use rigorix_mcp::auth::interfaces::mcp::AuthToolHandlerImpl;
    use std::sync::Arc;

    let issuer = std::env::var("RIGORIX_IDP_ISSUER").ok()?;
    let client_id = std::env::var("RIGORIX_IDP_CLIENT_ID").ok()?;
    if issuer.trim().is_empty() || client_id.trim().is_empty() {
        tracing::info!("auth: RIGORIX_IDP_* present but empty — rigorix_auth_* disabled");
        return None;
    }
    let client_secret = std::env::var("RIGORIX_IDP_CLIENT_SECRET").ok();
    let ttl = std::env::var("RIGORIX_IDP_ACCESS_TOKEN_TTL_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok());
    let config = match IdpConfig::new(issuer, client_id, client_secret, ttl) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("auth: invalid IdP config — rigorix_auth_* disabled ({e})");
            return None;
        }
    };
    let idp: Arc<dyn rigorix_mcp::auth::infrastructure::idp_client::IdpClient> =
        match HttpIdpClient::new(config.issuer()) {
            Ok(c) => Arc::new(c),
            Err(e) => {
                tracing::warn!("auth: IdP client init failed — rigorix_auth_* disabled ({e})");
                return None;
            }
        };
    // Keychain: OS default; explicit plaintext dir opt-in for headless/CI.
    let keychain: Arc<dyn rigorix_mcp::auth::infrastructure::keychain_store::KeychainStore> =
        match std::env::var("RIGORIX_AUTH_PLAINTEXT_DIR")
            .ok()
            .filter(|d| !d.trim().is_empty())
        {
            Some(dir) => match KeychainStoreImpl::plaintext(dir) {
                Ok(k) => {
                    tracing::warn!(
                        "auth: explicit PLAINTEXT keychain fallback enabled (RIGORIX_AUTH_PLAINTEXT_DIR) — degraded mode"
                    );
                    Arc::new(k)
                }
                Err(e) => {
                    tracing::warn!(
                        "auth: plaintext store init failed ({e}) — rigorix_auth_* disabled"
                    );
                    return None;
                }
            },
            None => match KeychainStoreImpl::keychain() {
                Ok(k) => Arc::new(k),
                Err(e) => {
                    tracing::warn!(
                        "auth: OS keychain unavailable ({e}) — set RIGORIX_AUTH_PLAINTEXT_DIR for a headless/CI run, or rigorix_auth_* stays disabled"
                    );
                    return None;
                }
            },
        };
    let tokens: Arc<dyn rigorix_mcp::auth::infrastructure::token_provider::TokenProvider> =
        Arc::new(InMemoryTokenProvider::new());
    // ADR-012 seam: the engine's identity attestation service. The verifier is
    // resolved at *attestation* time, not once here (#1277): a single failed
    // discovery request in the first second of the process must not disable
    // attestation for its whole life. `DiscoveryBackedVerifier` re-attempts
    // discovery on a cooldown and keeps the offline default's contract — an
    // unreachable IdP degrades the claim to `Unverified` (explicit, never
    // silent) and the L1 identity gate keeps refusing `require_identity`
    // steps, which is the safe posture.
    let attestation: Arc<
        dyn rigorix_engine::identity::application::service::IdentityAttestationService,
    > = {
        let verifier: Box<dyn rigorix_engine::identity::infrastructure::TokenVerifier> =
            Box::new(rigorix_mcp::auth::infrastructure::DiscoveryBackedVerifier::new(idp.clone()));
        Arc::new(
            rigorix_engine::identity::application::service_impl::IdentityAttestationServiceImpl::with_verifier(
                verifier,
            ),
        )
    };

    match AuthServiceFactoryImpl::new()
        .create(config, idp, keychain, tokens, attestation)
        .await
    {
        Ok(service) => {
            tracing::info!("auth: rigorix_auth_login/status/logout ENABLED (ADR-008)");
            Some(Box::new(AuthToolHandlerImpl::new(service)))
        }
        Err(e) => {
            tracing::warn!("auth: service composition failed — rigorix_auth_* disabled ({e})");
            None
        }
    }
}

pub async fn build_real_engine(
    repo_root: &str,
) -> Result<
    (
        SharedEngineFacade,
        Option<std::sync::Arc<dyn rigorix_engine::audit::application::service::AuditService>>,
        std::sync::Arc<dyn rigorix_engine::event_system::application::service::EventBusService>,
    ),
    Box<dyn std::error::Error + Send + Sync>,
> {
    use std::sync::Arc;

    use rigorix_engine::enforcement::application::enforcer_factory_impl::ExecutionEnforcerFactoryImpl;
    use rigorix_engine::enforcement::application::factory::ExecutionEnforcerFactory;
    use rigorix_engine::orchestrator::domain::OrchestratorConfig;
    use rigorix_engine::planning::application::factory::PlanningPipelineFactory;
    use rigorix_engine::planning::application::pipeline_factory_impl::PlanningPipelineFactoryImpl;
    use rigorix_engine::templates::application::dto::RegisterInput;
    use rigorix_engine::templates::application::service::TemplateEngineService;
    use rigorix_engine::templates::application::template_engine_impl::TemplateEngineImpl;

    // ── Planning pipeline ──
    // GAP-A-07: prefer REAL LLM classifiers/extractor. Mock mode is used only
    // when explicitly requested (RIGORIX_MOCK_PLANNING=1) or no API key is set.
    let mock_planning = std::env::var("RIGORIX_MOCK_PLANNING")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    let classifier: Box<dyn rigorix_engine::planning::domain::classification::Classifier> =
        if let Ok(key) = std::env::var("ANTHROPIC_API_KEY") {
            if mock_planning {
                tracing::warn!("RIGORIX_MOCK_PLANNING=1 overrides ANTHROPIC_API_KEY — mock mode");
                mock_classifier()
            } else {
                tracing::info!("using real Claude classifier for planning");
                Box::new(
                    rigorix_engine::planning::infrastructure::ClaudeClassifier::new(
                        key,
                        Some(
                            rigorix_engine::planning::infrastructure::ClaudeClassifierConfig {
                                api_url: "https://api.anthropic.com/v1/messages".to_string(),
                                model: std::env::var("RIGORIX_PLANNING_MODEL")
                                    .unwrap_or_else(|_| "claude-sonnet-4-20250514".to_string()),
                                max_tokens: 1024,
                                temperature: 0.2,
                                timeout_secs: 120,
                                requests_per_second: 10,
                            },
                        ),
                    ),
                )
            }
        } else if let Ok(key) = std::env::var("OPENAI_API_KEY") {
            if mock_planning {
                tracing::warn!("RIGORIX_MOCK_PLANNING=1 overrides OPENAI_API_KEY — mock mode");
                mock_classifier()
            } else {
                tracing::info!("using real OpenAI classifier for planning");
                Box::new(
                    rigorix_engine::planning::infrastructure::OpenaiClassifier::new(
                        key,
                        Some(
                            rigorix_engine::planning::infrastructure::OpenaiClassifierConfig {
                                api_url: "https://api.openai.com/v1/chat/completions".to_string(),
                                model: std::env::var("RIGORIX_PLANNING_MODEL")
                                    .unwrap_or_else(|_| "gpt-4o".to_string()),
                                max_tokens: 1024,
                                temperature: 0.2,
                                timeout_secs: 120,
                                requests_per_second: 10,
                            },
                        ),
                    ),
                )
            }
        } else {
            tracing::warn!(
                "no ANTHROPIC_API_KEY/OPENAI_API_KEY — falling back to mock planning (set RIGORIX_MOCK_PLANNING=1 to silence)"
            );
            mock_classifier()
        };

    let execution_id = uuid::Uuid::new_v4().to_string();
    let extractor: Box<dyn rigorix_engine::planning::domain::extractor::ParameterExtractor> =
        if mock_planning
            || (std::env::var("ANTHROPIC_API_KEY").is_err()
                && std::env::var("OPENAI_API_KEY").is_err())
        {
            Box::new(rigorix_engine::planning::application::MockParameterExtractor::default())
        } else {
            let key = std::env::var("ANTHROPIC_API_KEY")
                .or_else(|_| std::env::var("OPENAI_API_KEY"))
                .unwrap_or_default();
            tracing::info!("using real LLM parameter extractor");
            Box::new(
                rigorix_engine::planning::infrastructure::LlmParameterExtractor::new(
                    key,
                    Some(
                        rigorix_engine::planning::infrastructure::LlmExtractorConfig {
                            api_url: std::env::var("ANTHROPIC_API_KEY")
                                .map(|_| "https://api.anthropic.com/v1/messages".to_string())
                                .unwrap_or_else(|_| {
                                    "https://api.openai.com/v1/chat/completions".to_string()
                                }),
                            model: std::env::var("RIGORIX_PLANNING_MODEL")
                                .unwrap_or_else(|_| "claude-sonnet-4-20250514".to_string()),
                            max_tokens: 1024,
                            temperature: 0.2,
                            timeout_secs: 120,
                            provider: if std::env::var("ANTHROPIC_API_KEY").is_ok() {
                                rigorix_engine::planning::infrastructure::ExtractorProvider::Anthropic
                            } else {
                                rigorix_engine::planning::infrastructure::ExtractorProvider::OpenAI
                            },
                        },
                    ),
                ),
            )
        };
    let template_service: Arc<dyn TemplateEngineService> = {
        let svc = Arc::new(TemplateEngineImpl::new());
        // Register a default catch-all template so the engine can execute any plan
        let _ = svc
            .register(RegisterInput {
                template: rigorix_engine::templates::domain::template::Template {
                    schema_version: rigorix_engine::templates::domain::SCHEMA_VERSION,
                    id: "default".into(),
                    name: "default".into(),
                    description: "Default catch-all template".into(),
                    version: "1.0.0".into(),
                    parameters: vec![],
                    nodes: vec![rigorix_engine::templates::domain::template::TemplateNode {
                        id: "step-1".into(),
                        name: "default-step".into(),
                        depends_on: vec![],
                        action:
                            rigorix_engine::templates::domain::template::TemplateAction::FileRead {
                                path: format!("{}/README.md", repo_root),
                            },
                        description: Some("Default execution step".into()),
                        retry: Default::default(),
                        validate: vec![],
                        requires_approval: false,
                        require_identity: false,
                        intent: None,
                    }],
                    tags: vec![],
                    category: None,
                    author: None,
                },
                overwrite: true,
            })
            .await;
        // Also pre-wire the MockClassifier to recognize any intent
        let _ = svc
            .register(RegisterInput {
                template: rigorix_engine::templates::domain::template::Template {
                    schema_version: rigorix_engine::templates::domain::SCHEMA_VERSION,
                    id: "e2e-test-plan".into(),
                    name: "e2e-test-plan".into(),
                    description: "E2E test template".into(),
                    version: "1.0.0".into(),
                    parameters: vec![],
                    nodes: vec![rigorix_engine::templates::domain::template::TemplateNode {
                        id: "step-1".into(),
                        name: "e2e-step".into(),
                        depends_on: vec![],
                        action:
                            rigorix_engine::templates::domain::template::TemplateAction::FileRead {
                                path: format!("{}/README.md", repo_root),
                            },
                        description: Some("E2E test step".into()),
                        retry: Default::default(),
                        validate: vec![],
                        requires_approval: false,
                        require_identity: false,
                        intent: None,
                    }],
                    tags: vec![],
                    category: None,
                    author: None,
                },
                overwrite: true,
            })
            .await;
        svc
    };
    let planning_pipeline = PlanningPipelineFactoryImpl
        .create_default(classifier, extractor, template_service)
        .await?;

    // ── Engine config (.rigorix/rigorix.toml: audit HMAC key, permission mode) ──
    let engine_config = load_toml_config::<Config>(repo_root, "rigorix.toml");

    // ── Execution service ──
    // Permission mode: .rigorix/rigorix.toml → RIGORIX_PERMISSION_MODE env → workspace_write.
    let permission_mode = resolve_mcp_permission_mode(engine_config.permission_mode.as_ref())?;
    // ── The governed assembly (ADR-025 D1) ──
    // An operator file that arms a seam is read here and nowhere else, and the seams are attached in
    // the order that makes them consulted. Before #1625 this function wired nine of them by hand and
    // the next one — `receipt::api::run_receipt` — wired four, so the tree had four answers to "what
    // does a governed engine contain". It is assembled below, once the services only this host can
    // build (the planning pipeline, the audit trail, scored evaluation) exist.

    // ── Audit service (reads audit_backend_url / audit_backend_key from .rigorix/rigorix.toml) ──
    use rigorix_engine::audit::application::AuditService;
    use rigorix_engine::audit::application::audit_queue_impl::AuditQueueImpl;
    use rigorix_engine::audit::application::audit_sender_impl::AuditSenderImpl;
    use rigorix_engine::audit::application::audit_service_impl::AuditServiceImpl;
    use rigorix_engine::audit::application::envelope_factory_impl::AuditEnvelopeFactoryImpl;

    let audit_url = engine_config.audit_backend_url.clone();
    let audit_key = engine_config.audit_backend_key.clone();
    let audit_sender =
        Arc::new(AuditSenderImpl::new(None, audit_url.clone()).with_api_key(audit_key.clone()));
    // HMAC signing key: .rigorix/rigorix.toml `audit_hmac_key` or RIGORIX_HMAC_KEY env.
    let hmac_key = engine_config
        .audit_hmac_key
        .clone()
        .or_else(|| std::env::var("RIGORIX_HMAC_KEY").ok())
        .filter(|k| !k.is_empty());
    let audit_service: Arc<dyn AuditService> = {
        let mut service = AuditServiceImpl::new(
            Box::new(
                AuditEnvelopeFactoryImpl::new(hmac_key.clone())
                    .with_anchor(rigorix_engine::audit::infrastructure::anchor::runtime()),
            ),
            audit_sender,
            // #1480: file-backed retry queue beside the local trail, so an
            // undelivered envelope survives a restart. The in-memory default's
            // loss window only applies when the directory cannot be created.
            match AuditQueueImpl::durable(
                std::path::PathBuf::from(repo_root)
                    .join(".rigorix")
                    .join("audit")
                    .join("queue"),
                100,
            ) {
                Ok(durable) => Box::new(durable),
                Err(error) => {
                    tracing::warn!(
                        "audit: durable retry queue unavailable ({error}); undelivered envelopes \
                         will be lost on restart"
                    );
                    Box::new(AuditQueueImpl::default())
                }
            },
            audit_url.is_some(),
        );
        // R7: persist every built envelope to `<repo_root>/.rigorix/audit` —
        // the signed trail that cross-run policy reads (SequencePolicySetup::
        // from_env wires the EnvelopeHistoryAdapter over the same directory).
        let audit_dir = std::path::PathBuf::from(repo_root)
            .join(".rigorix")
            .join("audit");
        if std::fs::create_dir_all(&audit_dir).is_ok() {
            service = service.with_local_repository(std::sync::Arc::new(
                rigorix_engine::audit::infrastructure::LocalAuditEnvelopeRepository::new(audit_dir),
            ));
        }
        Arc::new(service)
    };

    if audit_url.is_some() {
        tracing::info!("Audit backend configured via .rigorix/rigorix.toml");
    }

    // ── ScoredEvaluationService (optional, from .rigorix/scored_evaluation.toml) ──
    use rigorix_engine::scored_evaluation::application::ScoredEvaluationService;
    use rigorix_engine::scored_evaluation::application::ScoredEvaluationServiceImpl;
    use rigorix_engine::scored_evaluation::infrastructure::LocalEvaluationRepository;
    use rigorix_engine::scored_evaluation::infrastructure::backends::{
        HttpBackend, LocalBackend, McpBackend,
    };
    use std::collections::HashMap;

    let rigorix_dir = std::path::PathBuf::from(repo_root).join(".rigorix");
    let se_config_path = rigorix_dir.join("scored_evaluation.toml");
    // What this host brings: the scored-evaluation service, read from its own config file.
    let mut scored_evaluation: Option<
        Arc<dyn rigorix_engine::scored_evaluation::application::ScoredEvaluationService>,
    > = None;

    if se_config_path.exists() {
        match std::fs::read_to_string(&se_config_path) {
            Ok(content) => {
                let parsed: Result<serde_json::Value, _> = toml::from_str(&content);
                if let Ok(val) = parsed {
                    let backends_conf = val
                        .get("scored_evaluation")
                        .and_then(|s| s.get("backends"))
                        .and_then(|b| b.as_object());
                    if let Some(bconf) = backends_conf {
                        let mut backends: HashMap<
                            String,
                            Box<dyn rigorix_engine::scored_evaluation::domain::ScoringBackend>,
                        > = HashMap::new();
                        for (name, conf) in bconf {
                            let backend_type =
                                conf.get("type").and_then(|t| t.as_str()).unwrap_or("");
                            let timeout = conf
                                .get("timeout_ms")
                                .and_then(|t| t.as_u64())
                                .unwrap_or(30_000);
                            match backend_type {
                                "local" => {
                                    if let Some(script) =
                                        conf.get("script_path").and_then(|s| s.as_str())
                                    {
                                        let full_path = rigorix_dir
                                            .parent()
                                            .map(|p| p.join(script))
                                            .unwrap_or_else(|| std::path::PathBuf::from(script));
                                        backends.insert(
                                            name.clone(),
                                            Box::new(LocalBackend::new(
                                                full_path.to_string_lossy().to_string(),
                                                timeout,
                                            )),
                                        );
                                    }
                                }
                                "http" => {
                                    if let Some(url) = conf.get("url").and_then(|u| u.as_str()) {
                                        backends.insert(
                                            name.clone(),
                                            Box::new(HttpBackend::new(
                                                url.to_string(),
                                                HashMap::new(),
                                                timeout,
                                            )),
                                        );
                                    }
                                }
                                "mcp" => {
                                    if let Some(url) = conf.get("url").and_then(|u| u.as_str()) {
                                        backends.insert(
                                            name.clone(),
                                            Box::new(McpBackend::new(url.to_string(), timeout)),
                                        );
                                    }
                                }
                                _ => {}
                            }
                        }
                        if !backends.is_empty() {
                            let eval_repo = Box::new(LocalEvaluationRepository::new(
                                rigorix_dir.join("evaluations"),
                            ));
                            let se_svc =
                                Arc::new(ScoredEvaluationServiceImpl::new(backends, eval_repo))
                                    as Arc<dyn ScoredEvaluationService>;
                            scored_evaluation = Some(se_svc);
                            tracing::info!(
                                "Scored evaluation service wired from {}",
                                se_config_path.display()
                            );
                        }
                    }
                }
            }
            Err(e) => {
                tracing::warn!("Failed to read {}: {}", se_config_path.display(), e);
            }
        }
    }

    // ── The one assembly (ADR-025 D1/D5) ──
    let assembly = rigorix_engine::gate::infrastructure::assembly::assemble(
        rigorix_engine::gate::infrastructure::assembly::GovernedAssemblyConfig {
            workspace: std::path::PathBuf::from(repo_root),
            // Empty means "the default for this workspace" — the rule the assembly owns, so this
            // host does not have a second opinion about where the seal lives (ADR-024 §6).
            state_dir: std::path::PathBuf::new(),
            audit_key: hmac_key.clone(),
            permission_mode,
            host: "mcp",
            orchestrator: OrchestratorConfig::default(),
            executor: rigorix_engine::gate::infrastructure::assembly::ExecutorPolicy {
                max_failures_before_abort: 0,
                ..Default::default()
            },
            budget: rigorix_engine::gate::infrastructure::assembly::LlmBudgetLimits::Exact {
                max_calls: engine_config.budget_max_calls.unwrap_or(1000),
                max_tokens: engine_config.budget_max_tokens.unwrap_or(100_000),
            },
            planning: Arc::from(planning_pipeline),
            audit_service: Some(audit_service.clone()),
            validation_loop: None,
            quality_gate_service: None,
            scored_evaluation_service: scored_evaluation,
            policy_engine: None,
            code_graph_service: None,
            seal: true,
        },
    )
    .await?;
    let orchestrator = Arc::clone(&assembly.orchestrator);
    let event_bus = Arc::clone(&assembly.event_bus);

    // ── Execution enforcer ──
    // Enforcement config: local defaults, optionally merged from a remote
    // backend (rigorix.toml `enforcement_backend_url` / `enforcement_backend_key`).
    use rigorix_engine::backend::EnforcementConfigProvider;
    use rigorix_engine::enforcement::domain::config::EnforcementConfig;
    let local_enforcement = EnforcementConfig::default();
    let enforcement_config = match &engine_config.enforcement_backend_url {
        Some(url) => {
            let provider = rigorix_engine::backend::HttpEnforcementConfigProvider::new(
                url.clone(),
                engine_config.enforcement_backend_key.clone(),
                std::time::Duration::from_secs(10),
            );
            match provider.fetch_merged_config(&local_enforcement).await {
                Ok(Some(merged)) => {
                    tracing::info!("Remote enforcement config applied from {url}");
                    merged
                }
                Ok(None) => {
                    tracing::debug!(
                        "Remote enforcement backend returned no override; using local config"
                    );
                    local_enforcement
                }
                Err(e) => {
                    tracing::warn!(
                        "Failed to fetch remote enforcement config ({e}); using local defaults"
                    );
                    local_enforcement
                }
            }
        }
        None => local_enforcement,
    };
    let enforcer: Arc<dyn rigorix_engine::enforcement::application::ExecutionEnforcer> = Arc::from(
        ExecutionEnforcerFactoryImpl
            .create_from_config(&execution_id, enforcement_config)
            .await?,
    );

    // ── EngineFacadeImpl ──
    let execution_repo: Arc<dyn ExecutionRepository> = Arc::new(InMemoryExecutionRepository::new());

    let engine = EngineFacadeImpl::new(
        orchestrator,
        enforcer,
        execution_repo,
        EngineFacadeConfig {
            execute_timeout: Duration::from_secs(300),
            validate_timeout: Duration::from_secs(60),
            enforcement_enabled: true,
            repo_root: repo_root.to_string(),
        },
    );

    Ok((Arc::new(engine), Some(audit_service), event_bus))
}

// Build the intent formatter — LLM-based when provider env vars are set,
// JSON fallback otherwise.
// =========================================================================
// Tool descriptors — all OSS tools
// =========================================================================

/// Returns the list of all registered OSS MCP tool descriptors.
pub fn all_tool_descriptors() -> Vec<serde_json::Value> {
    vec![
        // Execution tools (6)
        rigorix_mcp::execution_tools::interfaces::mcp::rigorix_execute_tool_descriptor(),
        rigorix_mcp::execution_tools::interfaces::mcp::rigorix_plan_tool_descriptor(),
        rigorix_mcp::execution_tools::interfaces::mcp::rigorix_run_tool_descriptor(),
        rigorix_mcp::execution_tools::interfaces::mcp::rigorix_validate_plan_tool_descriptor(),
        rigorix_mcp::execution_tools::interfaces::mcp::rigorix_check_enforcement_tool_descriptor(),
        rigorix_mcp::execution_tools::interfaces::mcp::rigorix_approve_execution_tool_descriptor(),
        // Audit tools (4)
        rigorix_mcp::audit_tools::interfaces::mcp::rigorix_read_audit_tool_descriptor(),
        rigorix_mcp::audit_tools::interfaces::mcp::rigorix_list_audits_tool_descriptor(),
        rigorix_mcp::audit_tools::interfaces::mcp::rigorix_audit_summary_tool_descriptor(),
        rigorix_mcp::audit_tools::interfaces::mcp::rigorix_audit_authority_facts_tool_descriptor(),
        // Template tools (4)
        rigorix_mcp::template_tools::interfaces::mcp::rigorix_list_templates_tool_descriptor(),
        rigorix_mcp::template_tools::interfaces::mcp::rigorix_get_template_tool_descriptor(),
        rigorix_mcp::template_tools::interfaces::mcp::rigorix_create_template_tool_descriptor(),
        rigorix_mcp::template_tools::interfaces::mcp::rigorix_validate_template_tool_descriptor(),
        // Usage guide (1)
        rigorix_mcp::usage_guide::interfaces::mcp::rigorix_get_usage_guide_tool_descriptor(),
    ]
}

// =========================================================================
// JSON-RPC Handler Functions
// =========================================================================

/// Map a ProxyError to a short error type name for diagnostic formatting.
pub fn error_type_name(
    e: &rigorix_mcp::enterprise_proxy::domain::error::ProxyError,
) -> &'static str {
    match e {
        rigorix_mcp::enterprise_proxy::domain::error::ProxyError::Configuration(_) => {
            "configuration"
        }
        rigorix_mcp::enterprise_proxy::domain::error::ProxyError::Transport(_) => "network_error",
        rigorix_mcp::enterprise_proxy::domain::error::ProxyError::ApiError { status, .. }
            if *status == 401 || *status == 403 =>
        {
            "auth_failure"
        }
        rigorix_mcp::enterprise_proxy::domain::error::ProxyError::ApiError { .. } => "api_error",
        rigorix_mcp::enterprise_proxy::domain::error::ProxyError::Timeout { .. } => "timeout",
        rigorix_mcp::enterprise_proxy::domain::error::ProxyError::Authentication(_) => {
            "auth_failure"
        }
        rigorix_mcp::enterprise_proxy::domain::error::ProxyError::NotEnabled => "not_enabled",
        _ => "internal_error",
    }
}

// Global application state — initialized once in main()
pub static APP_STATE: std::sync::OnceLock<AppState> = std::sync::OnceLock::new();

/// Build and install the global host state from a repo root.
///
/// Shared composition entry point for the stdio MCP binary and the native API
/// server (#888 OSS-C2): both adapters dispatch through the SAME
/// [`AppState::handle_tool_call`]. Idempotent — a second call is a no-op.
///
/// # Errors
/// Returns the engine-build error when the real engine facade cannot be
/// constructed.
pub async fn init_host(repo_root: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (engine, engine_audit, engine_event_bus) = build_real_engine(repo_root).await?;
    let template_repo: SharedTemplateRepository =
        Arc::new(FilesystemTemplateRepository::new(".rigorix/templates"));
    // Same resolution as build_real_engine: .rigorix/rigorix.toml audit_hmac_key or
    // RIGORIX_HMAC_KEY env — used to sign the envelopes read back via
    // rigorix_read_audit so the evidence is real, not a sample.
    let audit_hmac_key = load_toml_config::<Config>(repo_root, "rigorix.toml")
        .audit_hmac_key
        .or_else(|| std::env::var("RIGORIX_HMAC_KEY").ok())
        .filter(|k| !k.is_empty());
    let audit_history: std::sync::Arc<
        dyn rigorix_engine::audit::infrastructure::repository::AuditEnvelopeRepository,
    > = std::sync::Arc::new(
        rigorix_engine::audit::infrastructure::LocalAuditEnvelopeRepository::new(
            std::path::PathBuf::from(repo_root)
                .join(".rigorix")
                .join("audit"),
        ),
    );
    let _ = APP_STATE.set(AppState::new(
        engine,
        template_repo,
        audit_hmac_key,
        build_auth_handler().await,
        engine_audit,
        engine_event_bus,
        audit_history,
    ));
    Ok(())
}

/// Whether an IdP is configured — the question "is this free mode?", asked of the composition that
/// would answer it, not re-derived from environment variables at the call site (#1650).
///
/// A second derivation of "is auth armed" is the failing shape this repo keeps removing: the same
/// predicate written twice, drifting once. `build_auth_handler` decides by building the handler, and
/// that decision is what this reports.
pub fn app_state() -> &'static AppState {
    APP_STATE
        .get()
        .expect("AppState not initialized — call init_app_state() in main()")
}

#[cfg(test)]
mod approval_binding_tests {
    use super::*;
    use rigorix_engine::identity::{IdentityRef, IdentitySource};

    fn claim(subject: &str) -> IdentityRef {
        IdentityRef {
            subject: subject.to_string(),
            issuer: "http://idp/realms/rigorix".to_string(),
            source: IdentitySource::IdpToken,
            authority: None,
            expires_at: None,
        }
    }

    fn params(approver: Option<&str>) -> serde_json::Value {
        let mut v = serde_json::json!({});
        if let Some(a) = approver {
            v["approver_id"] = serde_json::Value::String(a.to_string());
        }
        v
    }

    #[test]
    fn no_auth_legacy_passthrough() {
        let p = params(Some("organizer@corp.demo"));
        let id = resolve_approval_identity(&p, None, false).unwrap();
        assert_eq!(
            id.unwrap().approver_id.as_deref(),
            Some("organizer@corp.demo")
        );
    }

    #[test]
    fn auth_configured_without_session_refuses() {
        let p = params(Some("organizer@corp.demo"));
        let err = resolve_approval_identity(&p, None, true).unwrap_err();
        assert!(err.contains("rigorix_auth_login"), "unexpected: {err}");
    }

    #[test]
    fn auth_binds_subject_and_ignores_caller_approver() {
        let p = params(Some("organizer@corp.demo")); // spoof attempt
        let id = resolve_approval_identity(&p, Some(&claim("sub-123")), true)
            .unwrap()
            .expect("bound");
        assert_eq!(
            id.approver_id.as_deref(),
            Some("sub-123"),
            "server truth wins"
        );
        let ref_ = id.token_claims_ref.unwrap();
        assert!(
            ref_.contains("http://idp/realms/rigorix") && ref_.contains("sub-123"),
            "verified ref: {ref_}"
        );
    }

    #[test]
    fn auth_authority_stays_display_only() {
        let mut p = params(Some("organizer@corp.demo"));
        p["authority"] = serde_json::json!("device-flow:kc");
        let id = resolve_approval_identity(&p, Some(&claim("sub-1")), true)
            .unwrap()
            .unwrap();
        assert_eq!(id.authority.as_deref(), Some("device-flow:kc"));
        assert_eq!(id.approver_id.as_deref(), Some("sub-1"));
    }
}

/// Catalog drift: every MCP tool maps 1:1 to a frozen `rigorix.*` catalog
/// method (ADR-0001 D9). Runs only when `RIGORIX_SDK_SCHEMAS` points at a
/// rigorix-sdk checkout (same env as the engine conformance job); the OSS CI
/// conformance job sets it and runs this test.
#[cfg(test)]
mod catalog_drift_tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn mcp_tools_map_one_to_one_to_the_frozen_catalog() {
        let Ok(dir) = std::env::var("RIGORIX_SDK_SCHEMAS") else {
            eprintln!("RIGORIX_SDK_SCHEMAS unset — skipping catalog drift check");
            return;
        };
        let path = std::path::Path::new(&dir).join("api/catalog.json");
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let catalog: serde_json::Value = serde_json::from_str(&text).expect("catalog parses");

        let catalog_tools: BTreeSet<String> = catalog["methods"]
            .as_array()
            .expect("methods array")
            .iter()
            .filter_map(|m| m["mcpTool"].as_str().map(str::to_string))
            .collect();

        // The stdio server's tool surface = the core descriptors + the auth
        // descriptors (registered separately). Enterprise proxy tools are a
        // seam, not catalog methods.
        let mut mcp_tools: BTreeSet<String> = all_tool_descriptors()
            .iter()
            .filter_map(|d| d["name"].as_str().map(str::to_string))
            .collect();
        for d in [
            rigorix_mcp::auth::interfaces::mcp::rigorix_auth_login_tool_descriptor(),
            rigorix_mcp::auth::interfaces::mcp::rigorix_auth_status_tool_descriptor(),
            rigorix_mcp::auth::interfaces::mcp::rigorix_auth_logout_tool_descriptor(),
        ] {
            if let Some(name) = d["name"].as_str() {
                mcp_tools.insert(name.to_string());
            }
        }

        assert_eq!(
            mcp_tools, catalog_tools,
            "MCP tools must map 1:1 to catalog methods (ADR-0001 D9); catalog={catalog_tools:?} mcp={mcp_tools:?}"
        );
    }
}

/// Percent-decode one URI path segment (#1658 item 7).
///
/// A URI carries its path percent-encoded, and this lookup used the segment **literally**, so a client that
/// encoded a character the spec allows it to encode asked for a template named `echo%2Dtemplate` and was
/// told "not found" — a lookup that fails for a reason that is not about the template.
///
/// Decoding happens **before** validation on purpose: `%2F` is a `/` that a raw-string check does not see,
/// and a check written on the encoded text is a check on a different string than the one that is looked up.
/// An invalid escape is refused rather than passed through, because `%zz` names a byte nobody can read.
pub fn percent_decode(segment: &str) -> Result<String, String> {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'%' {
            decoded.push(bytes[index]);
            index += 1;
            continue;
        }
        let hex = bytes.get(index + 1..index + 3).ok_or_else(|| {
            format!(
                "invalid percent-escape at byte {index} of `{segment}`: the escape is truncated"
            )
        })?;
        let text = std::str::from_utf8(hex)
            .map_err(|_| format!("invalid percent-escape at byte {index} of `{segment}`"))?;
        let byte = u8::from_str_radix(text, 16)
            .map_err(|_| format!("invalid percent-escape `%{text}` in `{segment}`"))?;
        decoded.push(byte);
        index += 3;
    }
    String::from_utf8(decoded)
        .map_err(|_| format!("`{segment}` percent-decodes to bytes that are not UTF-8"))
}

/// Resolve a rigorix:// resource URI to its text payload.
pub async fn resolve_resource(uri: &str) -> Result<String, String> {
    let (scheme, rest) = uri
        .split_once("://")
        .ok_or_else(|| format!("unsupported URI scheme: {uri}"))?;
    if scheme != "rigorix" {
        return Err(format!("unsupported URI scheme: {scheme}"));
    }

    if let Some(raw) = rest.strip_prefix("audit/") {
        // #1658 item 7: decode, then validate the decoded text — see `percent_decode`.
        let exec_id = percent_decode(raw)
            .map_err(|error| format!("malformed audit resource URI: {uri}: {error}"))?;
        if exec_id.is_empty() || exec_id.contains('/') || exec_id.contains('\\') {
            return Err(format!("malformed audit resource URI: {uri}"));
        }
        let input = rigorix_mcp::audit_tools::application::dto::ReadAuditInput {
            execution_id: exec_id.to_string(),
            format: None,
        };
        let output = app_state()
            .read_audit_handler
            .handle(input)
            .await
            .map_err(|e| e.to_string())?;
        return output
            .content
            .first()
            .map(|c| c.text.clone())
            .ok_or_else(|| "audit handler returned no content".to_string());
    }

    if let Some(raw) = rest.strip_prefix("templates/") {
        let name = percent_decode(raw)
            .map_err(|error| format!("malformed template resource URI: {uri}: {error}"))?;
        // The decoded text is what is validated and what is looked up; an encoded `/` cannot slip past a
        // raw-string check into the store's name validation.
        if name.is_empty() || name.contains('/') || name.contains('\\') {
            return Err(format!("malformed template resource URI: {uri}"));
        }
        let input = rigorix_mcp::template_tools::domain::value::GetTemplateInput {
            name: name.to_string(),
            format: Some("json".to_string()),
        };
        let output = app_state()
            .get_template_handler
            .handle(&input)
            .await
            .map_err(|e| e.to_string())?;
        return output
            .content
            .first()
            .map(|c| c.text.clone())
            .ok_or_else(|| "template handler returned no content".to_string());
    }

    Err(format!("unknown Rigorix resource: {uri}"))
}

/// ACT-2 smoke: the shared composition root (`build_real_engine`, reached by
/// `init_host` for both the stdio MCP binary and `rigorix-server`) accepts the
/// operator precondition config without breaking engine construction.
#[cfg(test)]
mod precondition_composition_smoke_tests {
    use super::*;

    async fn build_with_config(content: &str) -> Result<(), String> {
        let dir = tempfile::tempdir().expect("tempdir");
        let rigorix = dir.path().join(".rigorix");
        std::fs::create_dir_all(&rigorix).expect("create .rigorix");
        std::fs::write(rigorix.join("preconditions.toml"), content).expect("write fixture");
        build_real_engine(dir.path().to_str().expect("utf8"))
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    #[tokio::test]
    async fn valid_precondition_config_composes() {
        let content = r#"
[[preconditions]]
id = "guard"
match = { tool = "payment_execute" }
command = ["/bin/true"]

[gating]
release_dependents_on_failure = false
"#;
        build_with_config(content)
            .await
            .expect("valid config must not break composition");
    }

    #[tokio::test]
    async fn malformed_precondition_config_still_composes_fail_closed() {
        // The root arms an unarmed refusal gate rather than failing startup.
        build_with_config("not = valid [[").await.expect(
            "malformed config must not break composition — the root arms a fail-closed gate",
        );
    }

    /// #1487: the removed sentence, as a guard.
    ///
    /// The MCP host and the CLI build the same gate. Both used to warn and pass
    /// `None`, which the dispatcher read as "skip the gate" — the string is the
    /// tell, and it must not come back into either file.
    #[test]
    fn the_mcp_host_does_not_continue_without_mode_gating() {
        // Split so this test's own needle does not match itself.
        let needle = concat!("continuing without ", "mode gating");
        let source = include_str!("mod.rs");
        assert!(
            !source.contains(needle),
            "the fail-open sentence is back in mcp/src/host/mod.rs"
        );
    }

    /// #1720: the host reads the canonical `.rigorix/rigorix.toml`, not only
    /// the legacy root file.
    #[test]
    fn load_toml_config_reads_canonical_dot_rigorix_config() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rigorix = dir.path().join(".rigorix");
        std::fs::create_dir_all(&rigorix).expect("create .rigorix");
        std::fs::write(
            rigorix.join("rigorix.toml"),
            "permission_mode = \"read_only\"\n",
        )
        .expect("write canonical rigorix.toml");

        let config =
            super::load_toml_config::<Config>(dir.path().to_str().expect("utf8"), "rigorix.toml");
        assert_eq!(config.permission_mode.as_deref(), Some("read_only"));
    }

    /// #1720: canonical wins over legacy root when both exist; they are not merged.
    #[test]
    fn load_toml_config_prefers_canonical_over_legacy_root() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rigorix = dir.path().join(".rigorix");
        std::fs::create_dir_all(&rigorix).expect("create .rigorix");
        std::fs::write(
            rigorix.join("rigorix.toml"),
            "permission_mode = \"read_only\"\n",
        )
        .expect("write canonical rigorix.toml");
        std::fs::write(
            dir.path().join("rigorix.toml"),
            "permission_mode = \"dangerous_full_access\"\n",
        )
        .expect("write legacy rigorix.toml");

        let config =
            super::load_toml_config::<Config>(dir.path().to_str().expect("utf8"), "rigorix.toml");
        assert_eq!(config.permission_mode.as_deref(), Some("read_only"));
    }

    /// #1487: an enforcer that cannot be built is a startup error, so the
    /// composition root propagates it instead of handing `None` downstream.
    #[test]
    fn an_unrecognized_permission_mode_is_refused_with_the_accepted_values() {
        let error = super::resolve_mcp_permission_mode(Some(&"read-only".to_string()))
            .expect_err("a typo must not become the permissive default");
        let message = error.to_string();
        assert!(message.contains("read-only"), "{message}");
        assert!(message.contains("workspace_write"), "{message}");
        assert!(message.contains("read_only"), "{message}");
    }
}

#[cfg(test)]
mod resource_uri_decoding_tests {
    use super::percent_decode;

    /// #1658 item 7 — the segment is percent-decoded before it is validated or looked up.
    #[test]
    fn a_percent_encoded_segment_decodes_to_the_name() {
        assert_eq!(
            percent_decode("echo%2Dtemplate").expect("decodes"),
            "echo-template"
        );
        assert_eq!(
            percent_decode("%65cho-template").expect("decodes"),
            "echo-template"
        );
        assert_eq!(percent_decode("plain-name").expect("decodes"), "plain-name");
    }

    /// The order matters: decoding **before** validation is what stops `%2F` from reaching the store as a
    /// name that contains a path separator the raw-string check never saw.
    #[test]
    fn an_encoded_separator_decodes_to_one() {
        assert_eq!(percent_decode("a%2Fb").expect("decodes"), "a/b");
    }

    #[test]
    fn an_invalid_escape_is_refused_rather_than_passed_through() {
        for broken in ["%zz", "%4", "trailing%", "%FF%FE"] {
            let error = percent_decode(broken).expect_err(broken);
            assert!(
                error.contains("percent"),
                "the refusal names the escape, not the lookup: {error}"
            );
        }
    }
}
