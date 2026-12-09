//! Concrete implementation of the PermissionEnforcer service.
//!
//! @canonical .pi/architecture/modules/permission-enforcer.md#application
//! Implements: ISSUE-PERMISSION-ENFORCER-3 — PermissionEnforcer runtime enforcement
//! Issue: issue-permissionenforcer
//!
//! Provides the concrete `PermissionEnforcerImpl` that delegates to
//! `PermissionPolicy` for authorization, checks workspace boundaries
//! for file writes, and classifies bash commands for mode-aware gating.
//!
//! # Thread Safety
//! - The enforcer wraps a `PermissionPolicy` behind a `RwLock`
//! - All async methods are safe to call from multiple tasks
//! - Mode changes are atomic

use async_trait::async_trait;
use std::path::Path;
use std::sync::RwLock;

use crate::permission::application::enforcer::PermissionEnforcer;
use crate::permission::domain::{
    BashClassifier, PermissionContext, PermissionError, PermissionMode, PermissionOutcome,
    PermissionPolicy,
};

/// Concrete implementation of the `PermissionEnforcer` trait.
///
/// Provides three distinct checks:
/// 1. General tool gating via `PermissionPolicy`
/// 2. Workspace boundary check for file writes
/// 3. Bash command classification via `BashClassifier`
pub struct PermissionEnforcerImpl {
    /// The permission policy used for authorization decisions.
    policy: RwLock<PermissionPolicy>,

    /// The workspace root path used for boundary checks.
    #[allow(dead_code)]
    workspace_root: RwLock<String>,
}

impl PermissionEnforcerImpl {
    /// Create a new `PermissionEnforcerImpl` with the given policy and workspace root.
    pub fn new(policy: PermissionPolicy, workspace_root: &str) -> Self {
        Self {
            policy: RwLock::new(policy),
            workspace_root: RwLock::new(workspace_root.to_string()),
        }
    }

    /// Helper: check if a path is within the workspace boundary.
    ///
    /// Canonicalizes both paths (resolving symlinks, relative paths)
    /// to prevent symlink escape attacks.
    /// R5 (sequence-policy, F-20260904-06a): `.rigorix/**` is the
    /// operator-controlled repository config directory (permissions/policy/
    /// sequence rules). An executing agent must NEVER edit the rules it is
    /// judged by — the engine's default permission posture denies agent
    /// writes there regardless of workspace location.
    fn is_protected_config_path(path: &str) -> bool {
        path.split(['/', '\\']).any(|seg| seg == ".rigorix")
    }

    /// Where a write to `path` would actually land, for the protection decision.
    ///
    /// #1493 (SINK-9): the check above judges the *requested string*, and the write
    /// resolves that string through the filesystem. `ln -s .rigorix tmp` is named
    /// nothing like `.rigorix`, passes the string test, and lands inside it — and
    /// `.rigorix/hooks.toml` is not data, it is a command list the next host start
    /// runs with the engine's privileges. So the decision is made on the effective
    /// path: the deepest existing ancestor is resolved once, the remaining
    /// components are appended (they cannot be links yet — they do not exist), and
    /// the segment rule is applied to the result.
    ///
    /// Following links here is deliberate and is not the SINK-2 defect: this is a
    /// *check*, and the thing it must recognise is where the write lands. The
    /// mutation does not follow: it walks with `O_NOFOLLOW` (`fs_at`), so a link on
    /// the way is refused independently of this decision.
    fn effective_write_path(path: &str, workspace_root: &str) -> Option<std::path::PathBuf> {
        let requested = std::path::Path::new(path);
        let absolute = if requested.is_absolute() {
            requested.to_path_buf()
        } else {
            std::path::Path::new(workspace_root).join(requested)
        };

        // Resolve the deepest ancestor that exists, then re-attach the rest.
        let mut tail = Vec::new();
        let mut cursor = absolute.as_path();
        loop {
            if let Ok(resolved) = cursor.canonicalize() {
                let mut effective = resolved;
                for part in tail.iter().rev() {
                    effective.push(part);
                }
                return Some(effective);
            }
            match (cursor.file_name(), cursor.parent()) {
                (Some(name), Some(parent)) => {
                    tail.push(name.to_os_string());
                    cursor = parent;
                }
                _ => return None,
            }
        }
    }

    /// The protection decision, on the effective path (#1493).
    ///
    /// Returns the reason when the write is refused, `None` when it may proceed.
    /// The string test runs first because it is exact for the ordinary case and
    /// names the requested path; the resolved test then catches the alias.
    fn protected_config_refusal(path: &str, workspace_root: &str) -> Option<String> {
        if Self::is_protected_config_path(path) {
            return Some(format!(
                "path '{}' is under .rigorix/** — operator-controlled config, agent writes denied by default permission config (R5)",
                path
            ));
        }
        let effective = Self::effective_write_path(path, workspace_root)?;
        let effective_str = effective.to_string_lossy();
        if Self::is_protected_config_path(&effective_str) {
            return Some(format!(
                "path '{}' resolves to '{}', which is under .rigorix/** — operator-controlled config; an alias of the protected directory is the protected directory (R5, #1493)",
                path,
                effective.display()
            ));
        }
        None
    }

    /// The R5 decision for a **shell** command (#1652).
    ///
    /// `check_file_write` refuses `.rigorix/**` and `check_bash` had no such rule, so one target had
    /// two policies: `file_write` on `.rigorix/preconditions.toml` was denied, and `cp` on the same
    /// file through `run_command` was allowed — the control was held by the type (a write is a write)
    /// and lost at the seam (a shell is not a write).
    ///
    /// The decision is the **same** rule as the write route, applied to the operands a shell command
    /// names:
    ///
    /// 1. a read-only command is not a write, and reading the config is not refused — the two routes
    ///    must agree, and `file_read` of `.rigorix/**` is allowed today;
    /// 2. every whitespace-delimited word (after stripping quotes and a leading redirection operator)
    ///    is tested with the same segment rule, so `cp x .rigorix/preconditions.toml`,
    ///    `cp x ~/.rigorix/…` and `cp x ./.rigorix/…` are one case rather than three;
    /// 3. each candidate is also **resolved** the way a write resolves it, so `ln -s .rigorix tmp`
    ///    followed by `cp x tmp/hooks.toml` is refused — the alias of the protected directory is the
    ///    protected directory (#1493).
    ///
    /// What this does **not** do: a path produced by **command substitution** — `$(…)` or
    /// backticks — is not seen, because seeing it means running the command. `~`, `$VAR` and glob
    /// words *are* expanded here (#1654), with the child's own environment; a command that produces
    /// the path by running another program is refused only if the program it runs is itself refused.
    /// That residue is the declared deployment isolation, exactly as the sink register records it
    /// (`engine:exec-run-command`, `does_not`).
    fn protected_shell_refusal(command: &str, workspace_root: &str) -> Option<String> {
        use crate::permission::domain::BashClassifier;

        if command.trim().is_empty() {
            return None;
        }
        // A read is not a write. `cat .rigorix/preconditions.toml`, `grep -r .rigorix` and
        // `ls -la .rigorix` all stay allowed, which is what the file route does.
        if BashClassifier::classify(command).is_read_only() {
            return None;
        }

        // #1654: the operands are the **expanded** words, not the literal ones. `sh -c` expands `~`,
        // `$VAR` and globs *after* the allowlist decision, so a decision on the literal words decides
        // a different operand than the one the child uses: `cp $CFG .rigorix/hooks.toml` was allowed
        // on the strength of the string `$CFG` and then wrote the operator's config file.
        //
        // The child's environment is an allowlist, so the values expanded here are exactly the values
        // the child's shell sees, and a variable it does not have expands to the empty string — also
        // what its shell would do. The expansion is used for the **decision** only: it never becomes
        // a string handed to a shell (that would be a third representation, and it would disagree
        // with both).
        let env = crate::common::process_env::child_env(&[]);
        for word in crate::common::process_env::expand_words(command, &env) {
            // `>`, `>>`, `2>`, `<`, `|`, `&&` may be glued to the operand; the operand is what
            // matters, and a shell operator is not part of the path.
            let candidate = word.trim_matches(|c: char| {
                matches!(
                    c,
                    '"' | '\'' | '>' | '<' | '|' | '&' | '(' | ')' | ';' | '`'
                )
            });
            if candidate.is_empty() {
                continue;
            }
            if Self::is_protected_config_path(candidate) {
                return Some(format!(
                    "the command writes to '{}', which is under .rigorix/** — operator-controlled \
                     config, agent writes denied by default permission config (R5). The refusal is \
                     the same one `file_write` gives for this path (#1652); the shell is not a \
                     second policy. The words are the caller's words: `$VAR` and globs expand \
                     after this decision (#1654), so the declared deployment isolation is the \
                     boundary for a path computed at run time",
                    candidate
                ));
            }
            // The alias case, decided on where the write would land.
            if candidate.contains('/')
                && let Some(effective) = Self::effective_write_path(candidate, workspace_root)
                && Self::is_protected_config_path(&effective.to_string_lossy())
            {
                return Some(format!(
                    "the command writes to '{}', which resolves to '{}', under .rigorix/** — \
                     operator-controlled config; an alias of the protected directory is the \
                     protected directory (R5, #1493), and the shell route applies the same \
                     decision as `file_write` (#1652)",
                    candidate,
                    effective.display()
                ));
            }
        }
        None
    }

    fn is_within_workspace(path: &str, workspace_root: &str) -> bool {
        // #1493: a relative path is relative to the workspace root, because that is
        // what the writer joins it to. Canonicalizing it as given made it relative to
        // the *process's* working directory — true for a CLI started in the repo, and
        // silently wrong everywhere else, including every test.
        let requested = Path::new(path);
        let absolute = if requested.is_absolute() {
            requested.to_path_buf()
        } else {
            Path::new(workspace_root).join(requested)
        };
        let absolute = absolute.as_path();
        let canonical_path = match std::fs::canonicalize(absolute) {
            Ok(p) => p,
            Err(_) => {
                // If the path doesn't exist yet (write to new file),
                // resolve its parent directory
                let parent = absolute.parent();
                match parent.and_then(|p| std::fs::canonicalize(p).ok()) {
                    Some(par) => par.join(absolute.file_name().unwrap_or_default()),
                    None => absolute.to_path_buf(),
                }
            }
        };

        let canonical_root = match std::fs::canonicalize(workspace_root) {
            Ok(r) => r,
            Err(_) => Path::new(workspace_root).to_path_buf(),
        };

        canonical_path.starts_with(&canonical_root)
    }
}

#[async_trait]
impl PermissionEnforcer for PermissionEnforcerImpl {
    async fn check(
        &self,
        tool_name: &str,
        input: &str,
        context: Option<&PermissionContext>,
    ) -> PermissionOutcome {
        let policy = self
            .policy
            .read()
            .map_err(|e| PermissionError::InvalidState {
                detail: format!("Failed to read policy: {}", e),
            });

        let policy = match policy {
            Ok(p) => p,
            Err(_) => {
                return PermissionOutcome::Denied {
                    tool: tool_name.to_string(),
                    active_mode: "unknown".to_string(),
                    required_mode: "unknown".to_string(),
                    reason: "Policy lock poisoned".to_string(),
                };
            }
        };

        policy.authorize(tool_name, input, context, None)
    }

    async fn check_file_write(
        &self,
        path: &str,
        workspace_root: &str,
        context: Option<&PermissionContext>,
    ) -> PermissionOutcome {
        let policy = self
            .policy
            .read()
            .map_err(|e| PermissionError::InvalidState {
                detail: format!("Failed to read policy: {}", e),
            });

        let policy = match policy {
            Ok(p) => p,
            Err(_) => {
                return PermissionOutcome::Denied {
                    tool: "write_file".to_string(),
                    active_mode: "unknown".to_string(),
                    required_mode: "unknown".to_string(),
                    reason: "Policy lock poisoned".to_string(),
                };
            }
        };

        // Check context override first
        let effective_mode = context
            .and_then(|c| c.elevated_mode)
            .unwrap_or_else(|| policy.active_mode());

        if context.map(|c| c.temporary_bypass).unwrap_or(false) {
            return PermissionOutcome::Allowed;
        }

        match effective_mode {
            PermissionMode::ReadOnly => PermissionOutcome::Denied {
                tool: "write_file".to_string(),
                active_mode: effective_mode.as_str().to_string(),
                required_mode: PermissionMode::WorkspaceWrite.as_str().to_string(),
                reason: "file writes are not allowed in read_only mode".to_string(),
            },
            PermissionMode::WorkspaceWrite => {
                // R5: deny agent writes to the operator-controlled config
                // dir FIRST — protected regardless of workspace location.
                if let Some(reason) = Self::protected_config_refusal(path, workspace_root) {
                    return PermissionOutcome::Denied {
                        tool: "write_file".to_string(),
                        active_mode: effective_mode.as_str().to_string(),
                        required_mode: PermissionMode::DangerousFullAccess.as_str().to_string(),
                        reason,
                    };
                }
                let within_workspace = Self::is_within_workspace(path, workspace_root);
                if within_workspace {
                    PermissionOutcome::Allowed
                } else {
                    PermissionOutcome::Denied {
                        tool: "write_file".to_string(),
                        active_mode: effective_mode.as_str().to_string(),
                        required_mode: PermissionMode::DangerousFullAccess.as_str().to_string(),
                        reason: format!(
                            "path '{}' is outside workspace root '{}'",
                            path, workspace_root
                        ),
                    }
                }
            }
            PermissionMode::DangerousFullAccess => PermissionOutcome::Allowed,
        }
    }

    fn workspace_root(&self) -> String {
        self.workspace_root
            .read()
            .map(|root| root.clone())
            .unwrap_or_default()
    }

    fn set_workspace_root(&self, workspace_root: &str) {
        if let Ok(mut root) = self.workspace_root.write() {
            *root = workspace_root.to_string();
        }
    }

    async fn check_bash(
        &self,
        command: &str,
        context: Option<&PermissionContext>,
    ) -> PermissionOutcome {
        let policy = self
            .policy
            .read()
            .map_err(|e| PermissionError::InvalidState {
                detail: format!("Failed to read policy: {}", e),
            });

        let policy = match policy {
            Ok(p) => p,
            Err(_) => {
                return PermissionOutcome::Denied {
                    tool: "bash".to_string(),
                    active_mode: "unknown".to_string(),
                    required_mode: "unknown".to_string(),
                    reason: "Policy lock poisoned".to_string(),
                };
            }
        };

        // Check context override first
        let effective_mode = context
            .and_then(|c| c.elevated_mode)
            .unwrap_or_else(|| policy.active_mode());

        if context.map(|c| c.temporary_bypass).unwrap_or(false) {
            return PermissionOutcome::Allowed;
        }

        // #1652: the R5 decision, on the same modes as `check_file_write` — a differential test
        // asserts the two routes answer the same question the same way for one target.
        if effective_mode == PermissionMode::WorkspaceWrite {
            let workspace_root = self
                .workspace_root
                .read()
                .map(|root| root.clone())
                .unwrap_or_default();
            if let Some(reason) = Self::protected_shell_refusal(command, &workspace_root) {
                return PermissionOutcome::Denied {
                    tool: "bash".to_string(),
                    active_mode: effective_mode.as_str().to_string(),
                    required_mode: PermissionMode::DangerousFullAccess.as_str().to_string(),
                    reason,
                };
            }
        }

        match effective_mode {
            PermissionMode::ReadOnly => {
                let classification = BashClassifier::classify(command);
                if classification.is_read_only() {
                    PermissionOutcome::Allowed
                } else {
                    PermissionOutcome::Denied {
                        tool: "bash".to_string(),
                        active_mode: effective_mode.as_str().to_string(),
                        required_mode: BashClassifier::required_mode_for_intent(classification)
                            .as_str()
                            .to_string(),
                        reason: format!(
                            "'{}' is classified as '{}' — not allowed in read_only mode",
                            command, classification
                        ),
                    }
                }
            }
            PermissionMode::WorkspaceWrite | PermissionMode::DangerousFullAccess => {
                PermissionOutcome::Allowed
            }
        }
    }

    fn active_mode(&self) -> PermissionMode {
        self.policy
            .read()
            .map(|p| p.active_mode())
            .unwrap_or(PermissionMode::ReadOnly)
    }

    fn set_active_mode(&self, mode: PermissionMode) {
        if let Ok(mut policy) = self.policy.write() {
            policy.set_active_mode(mode);
        }
    }

    async fn reload_policy(&self) -> Result<(), PermissionError> {
        // Reload from default config.
        // Preserves the current active mode but resets rules to defaults.
        let config = crate::permission::domain::PermissionConfig::default();
        let current_mode = self.active_mode();
        let new_policy = PermissionPolicy::new(
            current_mode,
            config.tool_permissions,
            config.allow,
            config.deny,
            config.ask,
        );

        let mut policy = self
            .policy
            .write()
            .map_err(|e| PermissionError::InvalidState {
                detail: format!("Failed to write policy: {}", e),
            })?;
        *policy = new_policy;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::permission::domain::PermissionPolicy;

    /// Helper: create a test enforcer with workspace_write mode.
    fn test_enforcer(workspace_root: &str) -> PermissionEnforcerImpl {
        let policy = PermissionPolicy::default_with_mode(PermissionMode::WorkspaceWrite);
        PermissionEnforcerImpl::new(policy, workspace_root)
    }

    /// Helper: create a read-only enforcer.
    fn read_only_enforcer(workspace_root: &str) -> PermissionEnforcerImpl {
        let policy = PermissionPolicy::default_with_mode(PermissionMode::ReadOnly);
        PermissionEnforcerImpl::new(policy, workspace_root)
    }

    /// Helper: create a dangerous enforcer.
    fn dangerous_enforcer(workspace_root: &str) -> PermissionEnforcerImpl {
        let policy = PermissionPolicy::default_with_mode(PermissionMode::DangerousFullAccess);
        PermissionEnforcerImpl::new(policy, workspace_root)
    }

    // -----------------------------------------------------------------------
    // check() tests
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_check_allows_read_file_in_workspace_write() {
        let enforcer = test_enforcer("/tmp");
        let outcome = enforcer.check("read_file", "test.txt", None).await;
        assert!(
            outcome.is_allowed(),
            "read_file should be allowed in workspace_write"
        );
    }

    #[tokio::test]
    async fn test_check_denies_write_file_in_read_only() {
        let enforcer = read_only_enforcer("/tmp");
        let outcome = enforcer.check("write_file", "/tmp/test.txt", None).await;
        assert!(
            outcome.is_denied(),
            "write_file should be denied in read_only"
        );
    }

    #[tokio::test]
    async fn test_check_allows_with_context_elevation() {
        let enforcer = read_only_enforcer("/tmp");
        let ctx = PermissionContext::elevate(PermissionMode::WorkspaceWrite, "Need to write");
        let outcome = enforcer
            .check("write_file", "/tmp/test.txt", Some(&ctx))
            .await;
        assert!(
            outcome.is_allowed(),
            "elevated context should allow write_file"
        );
    }

    #[tokio::test]
    async fn test_check_allows_with_context_bypass() {
        let enforcer = read_only_enforcer("/tmp");
        let ctx = PermissionContext::bypass("Emergency");
        let outcome = enforcer
            .check("write_file", "/tmp/test.txt", Some(&ctx))
            .await;
        assert!(outcome.is_allowed(), "bypass context should allow any tool");
    }

    #[tokio::test]
    async fn test_check_denies_delete_file_in_workspace_write() {
        let enforcer = test_enforcer("/tmp");
        let outcome = enforcer.check("delete_file", "/tmp/x", None).await;
        assert!(
            outcome.is_denied(),
            "delete_file requires dangerous_full_access"
        );
    }

    // -----------------------------------------------------------------------
    // check_file_write() tests
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_file_write_allowed_in_workspace_write() {
        // Use a temp dir as the workspace root
        let dir = std::env::temp_dir();
        let root = dir.to_str().unwrap_or("/tmp");
        let enforcer = test_enforcer(root);
        let outcome = enforcer.check_file_write(root, root, None).await;
        assert!(
            outcome.is_allowed(),
            "write inside workspace should be allowed"
        );
    }

    #[tokio::test]
    async fn test_file_write_denied_in_read_only() {
        let enforcer = read_only_enforcer("/tmp");
        let outcome = enforcer
            .check_file_write("/tmp/test.txt", "/tmp", None)
            .await;
        assert!(
            outcome.is_denied(),
            "file write should be denied in read_only"
        );
    }

    #[tokio::test]
    async fn test_file_write_allowed_in_dangerous() {
        let enforcer = dangerous_enforcer("/tmp");
        let outcome = enforcer.check_file_write("/etc/passwd", "/tmp", None).await;
        assert!(
            outcome.is_allowed(),
            "file write should be allowed in dangerous_full_access"
        );
    }

    #[tokio::test]
    async fn test_file_write_denied_outside_workspace() {
        let enforcer = test_enforcer("/tmp");
        // A path that's clearly outside /tmp
        let outcome = enforcer.check_file_write("/etc/passwd", "/tmp", None).await;
        assert!(
            outcome.is_denied(),
            "write outside workspace should be denied"
        );
        assert!(outcome.to_string().contains("outside workspace"));
    }

    #[tokio::test]
    async fn test_file_write_context_elevation() {
        let enforcer = read_only_enforcer("/tmp");
        let ctx = PermissionContext::elevate(PermissionMode::WorkspaceWrite, "Need to write");
        let outcome = enforcer
            .check_file_write("/tmp/test.txt", "/tmp", Some(&ctx))
            .await;
        assert!(
            outcome.is_allowed(),
            "elevated context should allow file write"
        );
    }

    #[tokio::test]
    async fn test_file_write_context_bypass() {
        let enforcer = read_only_enforcer("/tmp");
        let ctx = PermissionContext::bypass("Emergency");
        let outcome = enforcer
            .check_file_write("/etc/passwd", "/tmp", Some(&ctx))
            .await;
        assert!(outcome.is_allowed(), "bypass should allow any file write");
    }

    // -----------------------------------------------------------------------
    // -----------------------------------------------------------------------------
    // #1652 — one protected-path decision, two routes
    // -----------------------------------------------------------------------------

    /// The defect as a differential: one target, two routes, one answer.
    ///
    /// The audit's executed proof was `by_file False` / `by_shell True` for the same file. A pair of
    /// unit tests would not have caught it — each route was self-consistent; what was missing is that
    /// the two agreed.
    #[tokio::test]
    async fn a_write_to_the_operator_config_is_refused_on_both_routes() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join(".rigorix")).expect("config dir");
        let root = dir.path().to_str().expect("utf-8 path");

        for mode_root in [root.to_string()] {
            let enforcer = test_enforcer(&mode_root);
            let target = format!("{mode_root}/.rigorix/preconditions.toml");

            let by_file = enforcer.check_file_write(&target, &mode_root, None).await;
            let by_shell = enforcer
                .check_bash(&format!("cp /tmp/payload.toml {target}"), None)
                .await;

            assert!(
                matches!(by_file, PermissionOutcome::Denied { .. }),
                "file_write must refuse .rigorix/** — got {by_file:?}"
            );
            match by_shell {
                PermissionOutcome::Denied { reason, .. } => assert!(
                    reason.contains(".rigorix"),
                    "the shell refusal must name the same rule: {reason}"
                ),
                other => panic!(
                    "run_command must refuse a write to .rigorix/** — the same target answered \
                     {other:?} through the shell after {by_file:?} through file_write (#1652)"
                ),
            }
        }
    }

    /// The other direction of the same differential: a read of the config is not a write, so the
    /// shell route keeps allowing what the file route allows.
    #[tokio::test]
    async fn reading_the_operator_config_through_the_shell_stays_allowed() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join(".rigorix")).expect("config dir");
        let root = dir.path().to_str().expect("utf-8 path").to_string();
        let enforcer = test_enforcer(&root);

        for command in [
            "cat .rigorix/preconditions.toml",
            "ls -la .rigorix",
            "grep -n preconditions .rigorix/preconditions.toml",
        ] {
            let outcome = enforcer.check_bash(command, None).await;
            assert!(
                outcome.is_allowed(),
                "{command:?} is a read and must stay allowed: {outcome:?}"
            );
        }
    }

    /// The alias case, through the shell: `ln -s .rigorix tmp` and then `cp x tmp/hooks.toml`
    /// is a write into the protected directory, and the refusal names the resolved path (#1493).
    #[cfg(unix)]
    #[tokio::test]
    async fn a_shell_write_through_an_alias_of_the_config_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join(".rigorix")).expect("config dir");
        std::os::unix::fs::symlink(dir.path().join(".rigorix"), dir.path().join("tmp"))
            .expect("symlink");
        let root = dir.path().to_str().expect("utf-8 path").to_string();
        let enforcer = test_enforcer(&root);

        let outcome = enforcer
            .check_bash("cp payload.toml tmp/hooks.toml", None)
            .await;
        match outcome {
            PermissionOutcome::Denied { reason, .. } => {
                assert!(
                    reason.contains("resolves to") && reason.contains(".rigorix"),
                    "the refusal must name the resolved path: {reason}"
                );
            }
            other => panic!("an alias of .rigorix is .rigorix — got {other:?}"),
        }
    }

    /// #1654: the decision is taken on the operand the child will use, for each expansion form the
    /// audit measured. `sh -c` expands `~`, `$VAR` and globs after the allowlist decision, so a
    /// decision on the literal words decides a different path than the one that gets written.
    #[tokio::test]
    async fn a_write_through_an_expansion_into_the_config_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join(".rigorix")).expect("config dir");
        let root = dir.path().to_str().expect("utf-8 path").to_string();
        let enforcer = test_enforcer(&root);

        // `$HOME` resolves to the real home, so the literal `.rigorix` in the *word* is what a naive
        // rule would miss when the variable carries only the directory: `$CFG/hooks.toml`.
        let cases = [
            // `~` alone: `~/.rigorix/x` names the protected directory only after expansion.
            "cp payload ~/.rigorix/hooks.toml".to_string(),
            // `$VAR` from the child's environment, which is an allowlist — HOME is in it.
            "cp payload $HOME/.rigorix/hooks.toml".to_string(),
            "cp payload ${HOME}/.rigorix/preconditions.toml".to_string(),
        ];
        for command in cases {
            let outcome = enforcer.check_bash(&command, None).await;
            assert!(
                matches!(outcome, PermissionOutcome::Denied { .. }),
                "{command:?} writes the operator config after expansion and must be refused: \
                 {outcome:?}"
            );
        }
    }

    /// The glob form, against a real directory: `*.toml` in `.rigorix` is the protected set, and the
    /// ordered refusal is decided on what the pattern **matches**, not on the pattern.
    #[tokio::test]
    async fn a_glob_that_covers_the_config_is_refused_and_one_that_does_not_is_allowed() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join(".rigorix")).expect("config dir");
        std::fs::create_dir_all(dir.path().join("docs")).expect("docs dir");
        std::fs::write(dir.path().join("docs/a.md"), "x").expect("write");
        let root = dir.path().to_str().expect("utf-8 path").to_string();
        let enforcer = test_enforcer(&root);
        // The working directory of the decision's glob resolution is the engine's, not the workspace,
        // so the pattern is absolute here — which is also how a template would name a homedir glob.
        let protected = format!("cp payload {root}/.rigorix/*.toml");
        let outcome = enforcer.check_bash(&protected, None).await;
        assert!(
            matches!(outcome, PermissionOutcome::Denied { .. }),
            "a glob covering .rigorix/*.toml must be refused: {outcome:?}"
        );
        let harmless = format!("cp payload {root}/docs/*.md");
        let outcome = enforcer.check_bash(&harmless, None).await;
        assert!(
            outcome.is_allowed(),
            "a glob over a normal directory must stay allowed: {outcome:?}"
        );
    }

    /// The control: a command that touches nothing protected is unchanged, so the guard is not a
    /// blanket refusal of `run_command`.
    #[tokio::test]
    async fn an_ordinary_shell_write_is_still_allowed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().to_str().expect("utf-8 path").to_string();
        let enforcer = test_enforcer(&root);
        for command in ["cp a.txt b.txt", "mkdir -p build", "echo hi > notes.txt"] {
            let outcome = enforcer.check_bash(command, None).await;
            assert!(
                outcome.is_allowed(),
                "{command:?} must stay allowed: {outcome:?}"
            );
        }
    }

    /// Mode parity: the shell rule follows the write rule in *every* mode, not only in the one the
    /// test above happens to use.
    #[tokio::test]
    async fn the_shell_and_file_routes_agree_in_every_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join(".rigorix")).expect("config dir");
        let root = dir.path().to_str().expect("utf-8 path").to_string();
        let target = format!("{root}/.rigorix/preconditions.toml");

        let cases: Vec<(&str, PermissionEnforcerImpl)> = vec![
            ("read_only", read_only_enforcer(&root)),
            ("workspace_write", test_enforcer(&root)),
            ("dangerous", dangerous_enforcer(&root)),
        ];
        for (name, enforcer) in cases {
            let by_file = matches!(
                enforcer.check_file_write(&target, &root, None).await,
                PermissionOutcome::Denied { .. }
            );
            let by_shell = matches!(
                enforcer
                    .check_bash(&format!("cp payload {target}"), None)
                    .await,
                PermissionOutcome::Denied { .. }
            );
            assert_eq!(
                by_file, by_shell,
                "in {name} mode the two routes disagree on the same target: file_write denied = \
                 {by_file}, run_command denied = {by_shell}"
            );
        }
    }

    // check_bash() tests
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_bash_read_only_allows_ls() {
        let enforcer = read_only_enforcer("/tmp");
        let outcome = enforcer.check_bash("ls -la /tmp", None).await;
        assert!(outcome.is_allowed(), "ls should be allowed in read_only");
    }

    #[tokio::test]
    async fn test_bash_read_only_denies_rm() {
        let enforcer = read_only_enforcer("/tmp");
        let outcome = enforcer.check_bash("rm -rf /", None).await;
        assert!(outcome.is_denied(), "rm should be denied in read_only");
        assert!(outcome.to_string().contains("destructive"));
    }

    #[tokio::test]
    async fn test_bash_workspace_write_allows_all() {
        let enforcer = test_enforcer("/tmp");
        let outcome = enforcer.check_bash("rm -rf /tmp", None).await;
        assert!(
            outcome.is_allowed(),
            "bash should be allowed in workspace_write"
        );
    }

    #[tokio::test]
    async fn test_bash_dangerous_allows_all() {
        let enforcer = dangerous_enforcer("/tmp");
        let outcome = enforcer.check_bash("sudo rm -rf /", None).await;
        assert!(
            outcome.is_allowed(),
            "bash should be allowed in dangerous_full_access"
        );
    }

    #[tokio::test]
    async fn test_bash_context_elevation() {
        let enforcer = read_only_enforcer("/tmp");
        let ctx = PermissionContext::elevate(PermissionMode::WorkspaceWrite, "Need bash");
        let outcome = enforcer.check_bash("rm file", Some(&ctx)).await;
        assert!(outcome.is_allowed(), "elevated context should allow bash");
    }

    #[tokio::test]
    async fn test_bash_read_only_allows_grep() {
        let enforcer = read_only_enforcer("/tmp");
        let outcome = enforcer.check_bash("grep pattern file.txt", None).await;
        assert!(outcome.is_allowed(), "grep should be allowed in read_only");
    }

    #[tokio::test]
    async fn test_bash_read_only_denies_cargo_build() {
        let enforcer = read_only_enforcer("/tmp");
        let outcome = enforcer.check_bash("cargo build", None).await;
        assert!(
            outcome.is_denied(),
            "cargo build should be denied in read_only"
        );
        assert!(outcome.to_string().contains("package_management"));
    }

    // -----------------------------------------------------------------------
    // Mode management tests
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_active_mode() {
        let enforcer = test_enforcer("/tmp");
        assert_eq!(enforcer.active_mode(), PermissionMode::WorkspaceWrite);
    }

    #[tokio::test]
    async fn test_set_active_mode() {
        let enforcer = test_enforcer("/tmp");
        enforcer.set_active_mode(PermissionMode::ReadOnly);
        assert_eq!(enforcer.active_mode(), PermissionMode::ReadOnly);
    }

    #[tokio::test]
    async fn test_set_active_mode_affects_checks() {
        let enforcer = test_enforcer("/tmp");
        // Start in workspace_write — bash is allowed
        assert!(enforcer.check_bash("rm file", None).await.is_allowed());

        // Switch to read_only
        enforcer.set_active_mode(PermissionMode::ReadOnly);
        assert!(enforcer.check_bash("rm file", None).await.is_denied());
    }

    // -----------------------------------------------------------------------
    // reload_policy tests
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_reload_policy() {
        let enforcer = test_enforcer("/tmp");
        let result = enforcer.reload_policy().await;
        assert!(result.is_ok(), "reload should succeed");
    }

    #[tokio::test]
    async fn test_reload_policy_keeps_mode() {
        let enforcer = test_enforcer("/tmp");
        enforcer.set_active_mode(PermissionMode::ReadOnly);
        enforcer.reload_policy().await.unwrap();
        assert_eq!(enforcer.active_mode(), PermissionMode::ReadOnly);
    }

    // -----------------------------------------------------------------------
    // Edge case tests
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_check_empty_tool_name() {
        let enforcer = test_enforcer("/tmp");
        let outcome = enforcer.check("", "", None).await;
        // Empty tool names should get the default mode requirement (WorkspaceWrite)
        assert!(outcome.is_allowed(), "empty tool should use default mode");
    }

    #[tokio::test]
    async fn test_file_write_root_as_workspace() {
        let enforcer = test_enforcer("/");
        let outcome = enforcer.check_file_write("/tmp/test.txt", "/", None).await;
        assert!(
            outcome.is_allowed(),
            "write inside root workspace should be allowed"
        );
    }

    #[tokio::test]
    async fn test_bash_empty_command() {
        let enforcer = read_only_enforcer("/tmp");
        let outcome = enforcer.check_bash("", None).await;
        assert!(
            outcome.is_denied(),
            "empty command should be denied in read_only"
        );
    }

    #[tokio::test]
    async fn test_concurrent_checks() {
        let enforcer = std::sync::Arc::new(test_enforcer("/tmp"));
        let mut handles = Vec::new();

        for _ in 0..10 {
            let e = enforcer.clone();
            handles.push(tokio::spawn(async move {
                let r1 = e.check("read_file", "test.txt", None).await;
                let r2 = e.check_bash("ls -la", None).await;
                let r3 = e.check_file_write("/tmp/x", "/tmp", None).await;
                assert!(r1.is_allowed());
                assert!(r2.is_allowed());
                assert!(r3.is_allowed());
            }));
        }

        for handle in handles {
            handle.await.unwrap();
        }
    }

    #[tokio::test]
    async fn test_concurrent_mode_changes() {
        let enforcer = std::sync::Arc::new(test_enforcer("/tmp"));
        let mut handles = Vec::new();

        for i in 0..10 {
            let e = enforcer.clone();
            handles.push(tokio::spawn(async move {
                if i % 2 == 0 {
                    e.set_active_mode(PermissionMode::ReadOnly);
                } else {
                    e.set_active_mode(PermissionMode::WorkspaceWrite);
                }
                let _mode = e.active_mode();
            }));
        }

        for handle in handles {
            handle.await.unwrap();
        }
    }
    // -----------------------------------------------------------------------
    // R5: .rigorix/** agent writes (sequence-policy module)
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_workspace_write_denies_rigorix_config_writes_by_default() {
        // AC#13 posture: the default permission config (workspace_write)
        // must deny agent file-writes into .rigorix/** — the operator-owned
        // rules the agent is judged by. Relative, ./-prefixed, nested and
        // absolute forms all resolve to the protected dir.
        let dir = std::env::temp_dir().join(format!("rigorix-r5-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let root = dir.to_str().unwrap().to_string();

        let enforcer = test_enforcer(&root);
        for path in [
            ".rigorix/sequence-policy.toml",
            "./.rigorix/permissions.toml",
            ".rigorix/sub/dir/policy.toml",
            format!("{root}/.rigorix/policy.toml").as_str(),
        ] {
            let outcome = enforcer.check_file_write(path, &root, None).await;
            assert!(
                outcome.is_denied(),
                ".rigorix write must be denied by default, got {outcome:?} for {path}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #1493 acceptance 1 + 2 + 4: an alias of `.rigorix` is `.rigorix`.
    ///
    /// The seed is the measurement in the issue: `ln -s .rigorix tmp`, then write
    /// `tmp/hooks.toml`. The string test says no (`tmp` is not `.rigorix`), the
    /// write canonicalizes and lands inside it, and `.rigorix/hooks.toml` is a
    /// command list the next host start executes with the engine's privileges.
    /// Reverting the fix makes this test's first assertion fail, which is what
    /// makes it a seed rather than a restatement.
    #[tokio::test]
    #[cfg(unix)]
    async fn test_a_symlinked_alias_of_rigorix_is_denied_like_rigorix() {
        let dir = std::env::temp_dir().join(format!("rigorix-r5-alias-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join(".rigorix")).expect("config dir");
        std::fs::create_dir_all(dir.join("work")).expect("work dir");
        let root = dir.to_str().unwrap().to_string();
        std::os::unix::fs::symlink(dir.join(".rigorix"), dir.join("work/tmp")).expect("symlink");

        let enforcer = test_enforcer(&root);
        for alias in [
            "work/tmp/hooks.toml",
            "work/tmp/sequence-policy.toml",
            "work/tmp/approvals.json",
            "work/tmp/effect-commitment.toml",
        ] {
            let outcome = enforcer.check_file_write(alias, &root, None).await;
            assert!(
                outcome.is_denied(),
                "an aliased write to '{alias}' must be denied like .rigorix itself, got {outcome:?}"
            );
            // The reason must name the resolved path: a refusal that says only
            // "outside workspace" would be true on the next runner and useless.
            if let PermissionOutcome::Denied { reason, .. } = &outcome {
                assert!(
                    reason.contains(".rigorix"),
                    "the refusal must name what it refused: {reason}"
                );
            }
            assert!(
                !dir.join(".rigorix/hooks.toml").exists(),
                "nothing may be created through the alias"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The resolved check does not become a blanket refusal: a path that resolves
    /// to an ordinary directory inside the workspace is still allowed, and one that
    /// resolves outside is denied for the reason that is true (it is outside).
    #[tokio::test]
    #[cfg(unix)]
    async fn test_the_resolved_check_does_not_invent_refusals() {
        let dir = std::env::temp_dir().join(format!("rigorix-r5-near-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("work/real")).expect("work dir");
        let root = dir.to_str().unwrap().to_string();
        std::os::unix::fs::symlink(dir.join("work/real"), dir.join("work/alias")).expect("link");

        let enforcer = test_enforcer(&root);
        let inside = enforcer
            .check_file_write("work/alias/notes.txt", &root, None)
            .await;
        assert!(
            inside.is_allowed(),
            "an alias of an ordinary workspace directory stays writable, got {inside:?}"
        );

        let outside = std::env::temp_dir().join(format!("rigorix-r5-out-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(outside.join("plain")).expect("outside dir");
        std::os::unix::fs::symlink(outside.join("plain"), dir.join("work/escape")).expect("link");
        let denied = enforcer
            .check_file_write("work/escape/notes.txt", &root, None)
            .await;
        assert!(
            denied.is_denied(),
            "outside the root stays denied: {denied:?}"
        );
        if let PermissionOutcome::Denied { reason, .. } = &denied {
            assert!(
                reason.contains("outside workspace"),
                "the refusal must state the actual reason: {reason}"
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[tokio::test]
    async fn test_workspace_write_allows_non_config_file_in_workspace() {
        // The R5 guard is scoped: an ordinary workspace file is still writable
        // under workspace_write (only .rigorix/** is operator-controlled).
        let dir = std::env::temp_dir().join(format!("rigorix-r5-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("notes")).expect("temp dir");
        let root = dir.to_str().unwrap().to_string();

        let enforcer = test_enforcer(&root);
        let outcome = enforcer
            .check_file_write(format!("{root}/notes/scratch.txt").as_str(), &root, None)
            .await;
        assert!(
            outcome.is_allowed(),
            "ordinary workspace writes stay allowed, got {outcome:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
