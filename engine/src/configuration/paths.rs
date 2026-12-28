//! Canonical configuration path resolution (#1720).
//!
//! @canonical .pi/architecture/modules/configuration.md#config
//! Implements: one resolver for the engine, CLI, MCP host and doctor probes.
//!
//! Precedence (highest first):
//! 1. explicit path (engine API only)
//! 2. project config: `<dir>/.rigorix/rigorix.toml`, walking up from the start directory
//! 3. legacy project config: `<dir>/rigorix.toml`, walking up — compatibility only,
//!    consulted only when the canonical file is absent at every level
//! 4. user config: `$HOME/.rigorix/config.toml`
//!
//! `.rigorix/harness.toml` is a separate product configuration and is never read here.

use std::path::{Path, PathBuf};

/// Canonical project configuration, relative to a repository root.
pub const CANONICAL_PROJECT_CONFIG: &str = ".rigorix/rigorix.toml";

/// Legacy project configuration at the repository root.
///
/// Retained for compatibility. It is never merged with the canonical file: the
/// canonical file wins outright when both exist.
pub const LEGACY_PROJECT_CONFIG: &str = "rigorix.toml";

/// User-level fallback, relative to `$HOME`.
pub const USER_CONFIG: &str = ".rigorix/config.toml";

/// Project-level config candidates for one directory, highest priority first.
pub fn project_config_candidates(dir: &Path) -> [PathBuf; 2] {
    [
        dir.join(".rigorix").join("rigorix.toml"),
        dir.join(LEGACY_PROJECT_CONFIG),
    ]
}

/// Resolve the project config by walking up from `start`.
///
/// Every ancestor is searched for the canonical `.rigorix/rigorix.toml` first.
/// Only when no canonical file exists at any level is the legacy root
/// `rigorix.toml` searched, again walking up from `start`. The two names are
/// alternatives, not layers: a nested legacy file never shadows a canonical
/// file higher up.
pub fn find_project_config(start: &Path) -> Option<PathBuf> {
    let mut current = Some(start);
    while let Some(dir) = current {
        let candidate = dir.join(".rigorix").join("rigorix.toml");
        if candidate.is_file() {
            return Some(candidate);
        }
        current = dir.parent();
    }
    let mut current = Some(start);
    while let Some(dir) = current {
        let candidate = dir.join(LEGACY_PROJECT_CONFIG);
        if candidate.is_file() {
            return Some(candidate);
        }
        current = dir.parent();
    }
    None
}

/// Resolve `$HOME/.rigorix/config.toml` if it exists.
pub fn find_user_config(home: &Path) -> Option<PathBuf> {
    let candidate = home.join(USER_CONFIG);
    candidate.is_file().then_some(candidate)
}

/// Resolve the configuration file following the documented precedence.
pub fn resolve_config_path(
    start: &Path,
    home: Option<&Path>,
    explicit: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(path) = explicit
        && path.is_file()
    {
        return Some(path.to_path_buf());
    }
    if let Some(path) = find_project_config(start) {
        return Some(path);
    }
    home.and_then(find_user_config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn canonical_project_config_is_found() {
        let dir = TempDir::new().unwrap();
        let canonical = dir.path().join(".rigorix").join("rigorix.toml");
        std::fs::create_dir_all(canonical.parent().unwrap()).unwrap();
        std::fs::write(&canonical, "").unwrap();

        assert_eq!(find_project_config(dir.path()), Some(canonical));
    }

    #[test]
    fn canonical_project_config_wins_over_legacy_root_config() {
        let dir = TempDir::new().unwrap();
        let canonical = dir.path().join(".rigorix").join("rigorix.toml");
        std::fs::create_dir_all(canonical.parent().unwrap()).unwrap();
        std::fs::write(&canonical, "").unwrap();
        std::fs::write(dir.path().join("rigorix.toml"), "").unwrap();

        assert_eq!(find_project_config(dir.path()), Some(canonical));
    }

    #[test]
    fn legacy_root_config_is_the_compatibility_fallback() {
        let dir = TempDir::new().unwrap();
        let legacy = dir.path().join("rigorix.toml");
        std::fs::write(&legacy, "").unwrap();

        assert_eq!(find_project_config(dir.path()), Some(legacy));
    }

    #[test]
    fn project_config_walks_up_from_a_subdirectory() {
        let dir = TempDir::new().unwrap();
        let canonical = dir.path().join(".rigorix").join("rigorix.toml");
        std::fs::create_dir_all(canonical.parent().unwrap()).unwrap();
        std::fs::write(&canonical, "").unwrap();
        let nested = dir.path().join("a").join("b");
        std::fs::create_dir_all(&nested).unwrap();

        assert_eq!(find_project_config(&nested), Some(canonical));
    }

    #[test]
    fn parent_canonical_config_wins_over_nested_legacy_config() {
        let dir = TempDir::new().unwrap();
        let canonical = dir.path().join(".rigorix").join("rigorix.toml");
        std::fs::create_dir_all(canonical.parent().unwrap()).unwrap();
        std::fs::write(&canonical, "").unwrap();
        let nested = dir.path().join("a").join("b");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("rigorix.toml"), "").unwrap();

        assert_eq!(find_project_config(&nested), Some(canonical));
    }

    #[test]
    fn explicit_path_precedes_project_and_user_files() {
        let project = TempDir::new().unwrap();
        let home = TempDir::new().unwrap();
        let explicit = TempDir::new().unwrap();
        std::fs::write(project.path().join("rigorix.toml"), "").unwrap();
        let user = home.path().join(".rigorix").join("config.toml");
        std::fs::create_dir_all(user.parent().unwrap()).unwrap();
        std::fs::write(&user, "").unwrap();
        let explicit_path = explicit.path().join("custom.toml");
        std::fs::write(&explicit_path, "").unwrap();

        assert_eq!(
            resolve_config_path(project.path(), Some(home.path()), Some(&explicit_path)),
            Some(explicit_path)
        );
    }

    #[test]
    fn user_config_is_only_the_last_fallback() {
        let project = TempDir::new().unwrap();
        let home = TempDir::new().unwrap();
        let user = home.path().join(".rigorix").join("config.toml");
        std::fs::create_dir_all(user.parent().unwrap()).unwrap();
        std::fs::write(&user, "").unwrap();

        assert_eq!(
            resolve_config_path(project.path(), Some(home.path()), None),
            Some(user)
        );
    }
}
