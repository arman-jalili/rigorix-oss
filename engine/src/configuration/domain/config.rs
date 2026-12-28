//! Config domain entity.
//!
//! @canonical .pi/architecture/modules/configuration.md#config
//! Implements: Contract Freeze — Config aggregate with all sub-configuration types
//! Issue: #2
//!
//! Top-level configuration with multi-source loading from `.rigorix/rigorix.toml`,
//! environment variables (`RIGORIX__*`), and programmatic defaults with
//! layered merging.
//!
//! # Contract (Frozen)
//! - `Config` is the root aggregate holding all sub-configurations
//! - All fields are public for direct access by application services
//! - Construction happens via `Config::load()` (defined in service trait)
//!   or directly from deserialized TOML

use serde::{Deserialize, Serialize};

/// Top-level configuration aggregate.
///
/// Loaded at startup and shared across all components via the orchestrator.
/// Multi-source merging: CLI flags > ENV vars > `.rigorix/rigorix.toml`
/// (legacy fallback `rigorix.toml`) > ~/.rigorix/config.toml > compiled defaults.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    /// Execution parameters (parallelism, retries, timeouts).
    #[serde(default)]
    pub orchestrator: OrchestratorConfig,

    /// Logging configuration (level, format, destination).
    #[serde(default)]
    pub logging: LoggingConfig,

    /// Tool settings including risk configuration.
    #[serde(default)]
    pub tools: ToolsConfig,

    /// Enforcement preset selection.
    #[serde(default)]
    pub enforcement: EnforcementPreset,

    /// Audit backend configuration.
    #[serde(default)]
    pub audit: AuditConfig,

    /// LLM provider settings.
    #[serde(default)]
    pub llm: LlmConfig,

    /// Enforcement backend URL (optional).
    /// When set, the engine fetches augmented EnforcementConfig from here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enforcement_backend_url: Option<String>,

    /// Enforcement backend API key (optional).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enforcement_backend_key: Option<String>,

    /// Audit backend URL (optional).
    /// When set, audit records are posted here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_backend_url: Option<String>,

    /// Audit backend API key (optional).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_backend_key: Option<String>,

    /// HMAC-SHA256 signing key for audit envelopes (optional).
    ///
    /// When set, every audit envelope is signed before persistence/posting,
    /// fulfilling the "signed, timestamped evidence" contract. Also honored
    /// from the `RIGORIX_HMAC_KEY` environment variable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_hmac_key: Option<String>,

    /// Budget limits for template runs (optional).
    ///
    /// Each runbook step consumes one budget call. When exhausted, template
    /// runs are refused deterministically before execution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_max_calls: Option<u32>,

    /// Maximum budget tokens (optional; template steps reserve 1 token each
    /// and commit 1 — the call limit is the binding constraint for runbooks).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_max_tokens: Option<u32>,

    /// ADR-017 hardening: maximum node failures before the run aborts
    /// (optional). `None` / `0` = unlimited (today's behavior). Reachable from
    /// `rigorix.toml` as the top-level `max_failures_before_abort` key and
    /// threaded into `ParallelExecutorConfig` by the composition roots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_failures_before_abort: Option<u32>,

    /// Permission mode for tool execution gating (optional).
    ///
    /// One of `read_only`, `workspace_write` (default), or
    /// `dangerous_full_access`. When set, every tool call (including bash
    /// commands) is gated against the mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
}

/// Orchestrator execution parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrchestratorConfig {
    /// Maximum number of parallel tasks to run simultaneously.
    pub max_parallel_tasks: u32,

    /// Maximum retry attempts per node.
    pub max_retries: u32,

    /// Default timeout in seconds for node execution.
    pub default_timeout_secs: u64,
}

impl Default for OrchestratorConfig {
    fn default() -> Self {
        Self {
            max_parallel_tasks: 4,
            max_retries: 3,
            default_timeout_secs: 120,
        }
    }
}

/// Logging configuration.
///
/// Missing fields fall back to [`LoggingConfig::default`], so the scaffolded
/// `.rigorix/rigorix.toml` (which omits `destination`) and partial operator
/// files deserialize instead of discarding the whole configuration (#1720).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoggingConfig {
    /// Log level (trace, debug, info, warn, error).
    pub level: LogLevel,

    /// Output format (text, json).
    pub format: LogFormat,

    /// Log destination (stderr, stdout, file path).
    pub destination: LogDestination,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: LogLevel::Info,
            format: LogFormat::Text,
            destination: LogDestination::Stderr,
        }
    }
}

/// Supported log levels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

/// Supported log output formats.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LogFormat {
    #[serde(alias = "text")]
    Text,
    #[serde(alias = "json")]
    Json,
}

/// Log output destination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LogDestination {
    Stderr,
    Stdout,
    File(String),
}

/// Tool settings including risk configuration.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolsConfig {
    /// Risk configuration for tool execution.
    pub risk: RiskConfig,
}

/// Per-tool risk overrides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RiskConfig {
    /// Map of tool name to risk level override.
    pub tool_overrides: std::collections::HashMap<String, RiskLevel>,

    /// Automatically confirm low-risk operations.
    pub auto_confirm_low: bool,

    /// Require user review for medium-risk operations.
    pub require_review_medium: bool,

    /// Dry-run high-risk operations instead of executing.
    pub dry_run_high: bool,
}

impl Default for RiskConfig {
    fn default() -> Self {
        Self {
            tool_overrides: std::collections::HashMap::new(),
            auto_confirm_low: true,
            require_review_medium: true,
            dry_run_high: true,
        }
    }
}

/// Risk level classification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RiskLevel {
    Low,
    Medium,
    High,
}

/// Enforcement preset selection.
///
/// Controls how aggressively the execution enforcer applies safety limits.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum EnforcementPreset {
    /// Standard safety limits — suitable for normal operation.
    #[default]
    Default,
    /// Stricter limits — suitable for production or untrusted code.
    Advanced,
    /// Maximum safety limits — suitable for high-risk operations.
    Aggressive,
}

/// Audit backend configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditConfig {
    /// Enable audit logging.
    pub enabled: bool,

    /// Backend URL for audit event submission.
    pub backend_url: Option<String>,

    /// Maximum retry attempts for audit delivery.
    pub max_retries: u32,

    /// Circuit breaker threshold (failures before opening).
    pub circuit_breaker_threshold: u32,
}

impl Default for AuditConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            backend_url: None,
            max_retries: 3,
            circuit_breaker_threshold: 5,
        }
    }
}

/// LLM provider configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LlmConfig {
    /// Provider name (e.g. "anthropic", "openai", "deepseek").
    pub provider: LlmProvider,

    /// Model identifier (e.g. "claude-sonnet-4-6", "gpt-4o").
    pub model: String,

    /// Base URL for API (optional, for custom endpoints).
    pub base_url: Option<String>,

    /// Maximum tokens per request.
    pub max_tokens: u32,

    /// Temperature for generation (0.0 — 1.0).
    pub temperature: f64,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            provider: LlmProvider::Anthropic,
            model: String::from("claude-sonnet-4-6"),
            base_url: None,
            max_tokens: 4096,
            temperature: 0.7,
        }
    }
}

/// Supported LLM providers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LlmProvider {
    #[serde(rename = "anthropic")]
    Anthropic,
    #[serde(rename = "openai")]
    OpenAI,
    #[serde(rename = "deepseek")]
    DeepSeek,
    #[serde(other)]
    Custom,
}
