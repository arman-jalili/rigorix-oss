# ADR-030 — One configuration path: `.rigorix/rigorix.toml`

**Status:** Accepted — decided 2026-12-28 from #1720.

- **Date:** 2026-12-28
- **Owner:** configuration module; implementation: `engine/src/configuration/paths.rs`
- **Bounded context:** configuration
- **Supersedes:** nothing. Clarifies the config location documented in
  `.pi/architecture/modules/configuration.md` and the CLI boundary module.

## Context

`rigorix init` scaffolds `<repo>/.rigorix/rigorix.toml`, while the engine
repository, the CLI config loader, the MCP host and the doctor probe all read
only `<cwd>/rigorix.toml` or `~/.rigorix/config.toml`. A fresh repository is
therefore configured by a file the runtime never loads. The scaffolded file is
present in the tracked repository too, so the disagreement is silent: the
operator sees a configuration file that has no effect.

The repository already keeps every operator seam under `.rigorix/`
(`preconditions.toml`, `sequence-policy.toml`, `capacity.toml`, `policy.toml`,
`hooks.toml`, `models.json`). A harness product will add
`.rigorix/harness.toml`, which is separate from engine configuration.

## Decision

**D1 — `.rigorix/rigorix.toml` is the canonical project configuration.** The
engine `ConfigRepository`, CLI `load_config`, MCP host and `rigorix doctor`
resolve it through one shared helper (`configuration::paths`) so the paths
cannot drift apart again.

**D2 — Precedence is explicit and never merges the two project files.**

| Priority | Source | Notes |
|---|---|---|
| 1 (highest) | explicit path (engine API) | `LoadConfigInput::config_path` |
| 2 | `<dir>/.rigorix/rigorix.toml` | canonical project config; search walks up from CWD |
| 3 | `<dir>/rigorix.toml` | legacy compatibility; only consulted when canonical is absent everywhere |
| 4 | `~/.rigorix/config.toml` | user fallback |
| 5 | compiled-in defaults | lowest |

When both `.rigorix/rigorix.toml` and root `rigorix.toml` exist in the same
project, the canonical file wins outright. The legacy file is not layered
under it, so a stale root file cannot silently override a canonical value.
This is the named compatibility behavior: root `rigorix.toml` continues to
load for existing repositories and is not merged with the canonical file.

**D3 — No harness configuration is read as engine configuration.**
`.rigorix/harness.toml` is never a candidate for the engine loader, and the
engine's `.rigorix/rigorix.toml` is not a harness file.

**D4 — `rigorix init` keeps scaffolding `.rigorix/rigorix.toml`.** The
scaffold path and the loader path are now the same path. Help text, doctor
remediation and documentation name `.rigorix/rigorix.toml`; the legacy root
file is named only as a compatibility fallback.

## Alternatives Considered

| Alternative | Pros | Cons | Reason Rejected |
|---|---|---|---|
| Make `rigorix init` write root `rigorix.toml` | Smallest loader change | Splits configuration from every other `.rigorix/*.toml` seam and moves the tracked repo's file | Rejected: `.rigorix/` is the operator trust surface already |
| Merge both project files | No file ever ignored | Canonical value can be overridden by a forgotten root file; two sources for one key | Rejected: precedence must be unambiguous |
| Read `.rigorix/harness.toml` too | One directory for prototypes | Mixes product config with engine config | Rejected by product boundary |

## Consequences

### Positive
- A fresh `rigorix init` repository's configuration is loaded and applied.
- Engine, CLI, MCP host and doctor share one resolver and one precedence.
- Existing repositories with root `rigorix.toml` keep working unchanged.

### Negative
- A repository carrying both files has one ignored file (the legacy root one);
  precedence is documented rather than silently merged.

### Neutral
- The configuration path helper is part of the engine configuration module and
  adds no I/O beyond filesystem existence checks.

## Implementation

**Affected Modules:**
- `engine/.pi/architecture/modules/configuration.md`
- `cli/.pi/architecture/modules/cli-boundary.md`

**Files:**
- `engine/src/configuration/paths.rs` (shared resolver)
- `engine/src/configuration/infrastructure/filesystem_config_repository.rs`
- `cli/src/cli_boundary/config.rs`
- `cli/src/cli_boundary/doctor.rs`
- `mcp/src/host/mod.rs`

**Canonical References:**
Implementation files reference `.pi/architecture/modules/configuration.md`.

## Validation

- `cargo test -p rigorix-engine configuration`
- `cargo test -p rigorix-cli --test config_resolution_cli`
- `cargo test -p rigorix-cli --test doctor_cli`
- `cargo test -p rigorix-mcp host`
