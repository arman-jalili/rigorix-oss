## [Unreleased]

## [1.19.1] - 2026-12-28

- **`v1.19.1`'s WASI artifact** is `d3c03958097e29f11c3ed0ee9e4bc2b5a182495ce7d1dbb04072b08415c78be8` (1908202 bytes), built by `wasi/ci/build.sh` for `wasm32-wasip1`
  from the tree at `e9fb51f2`, recorded **before the tag existed** so the release run can verify it (#1702).
  `wasi/ci/check-recorded-digest.sh v1.19.1` compares this number with the release page's.

[1.19.1]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.19.1

### Fixed

- **`rigorix init`'s scaffold is now the file the runtime loads** (#1720, [PR #1721](https://github.com/arman-jalili/rigorix-oss/pull/1721), ADR-030). `rigorix init` writes `.rigorix/rigorix.toml`, but the CLI, engine repository, MCP host and `rigorix doctor` only looked for root `rigorix.toml` or `~/.rigorix/config.toml`, so a fresh repository was configured by a file nothing read. One shared resolver now loads the canonical `.rigorix/rigorix.toml` (walking up from CWD), keeps root `rigorix.toml` as a legacy compatibility fallback only when canonical is absent (never merged), and then falls back to `~/.rigorix/config.toml`. A test runs the built `rigorix init` binary, edits the scaffolded value, and proves `rigorix config validate` applies it from the repository root and a subdirectory; legacy fallback and canonical-wins precedence are covered separately. `.rigorix/harness.toml` remains separate and is never read as engine configuration.

## [1.19.0] - 2026-12-08


- **`v1.19.0`'s WASI artifact** is `d4fe1e3c28ab88a509156289c1db60956b32ebb7f4c2d023842590e7f9bf65b2` (1908168 bytes), built by `wasi/ci/build.sh` for `wasm32-wasip1`
  from the tree at `48bd6445`, recorded **before the tag existed** so the release run can verify it (#1702).
  `wasi/ci/check-recorded-digest.sh v1.19.0` compares this number with the release page's.

**A paused run stops publishing an observation of a run that has not happened, and a refusal says which tree it
checked.** The first changes *when an attestation exists* — not a computation — so this is a minor; it also adds one
cause to the engine's seal vocabulary, and a host that matches every `SealFailure` exhaustively will see it at compile
time, which is what the missing wildcard is for. A host on `=1.18.0` stays. ADR-029 states the rule; #1691 carries the
measurement that produced it.

### Changed

- **A run paused for approval is not sealed** (#1691, ADR-029 D1). `run_from_template` sealed on every path, including
  the approval pause, where `execute_graph` had returned `approval_pending: true` with an empty `node_results` — a
  signed, digest-carrying observation of a run that had not run, returned by the same door a host uses to learn what a
  run did (`expectation_met false`, `no result for step 'write'`, `observed_iterations 0`). The pause now writes no
  attestation, and the door says why instead of handing back a record: `SealOutcome::NeverSealed` with the cause
  `run_not_terminal`.
- **The resume seals the run the run actually was** (#1691, ADR-029 D2). `approve_execution` re-derived a status and
  sealed nothing, so the only record of a completed run was the one that said it never ran. It now seals once, when the
  resumed run is terminal, from three sources named where they are read: the declaration re-read from the receipt store
  (`<state dir>/receipts/<execution>`, written before the graph), the record built from the resumed node states, and the
  observation taken from the tree the run named. The resume path has no effect recorder, so a step's effect set is empty
  **and the step says why** rather than implying a set nobody observed.
- **A second seal for the same run writes nothing** (#1691, ADR-029 D4): the store answers `already_sealed` for the same
  observation and refuses a different body for a sealed digest.

### Added

- **`validate-release-digest-sections.sh`** (ADR-028, #1714): a release section quotes a digest only in full and only
  its own; another release's digest is named by version, never by prefix. `v1.18.0`'s verification job was red for a
  sentence — two of 1.17.0's prefixes inside `[1.18.0]` — after every artifact had been published. The guard runs in the
  gating set, so the same mistake reddens a branch instead of a tag. A quotation (a fence, or an indented block after a
  blank line) is not a claim and is skipped.

### Fixed

- **A refusal names the tree it checked** (#1692). The file-write enforcer was called with the literal `"."` as the
  workspace root, so a refusal read `path '…' is outside workspace root '.'` — true, and useless: `'.'` is the process's
  directory, not the tree the run declared. The enforcer now receives the run's workspace root and the refusal names it.
- **`check-recorded-digest.sh --pre-tag` asked the wrong section** (#1714). It asked `[Unreleased]`, which was empty
  while the two prefixes sat in `[1.18.0]` — the section that becomes the release. It now asks the pending version's
  section too, read from the workspace manifest or the `engine` member, through the same `scan()` the tag check calls;
  red on `9fb9001d` naming `CHANGELOG.md:23` and `:24`, green on the fix. The Documentation job runs it on every branch
  that moves the CHANGELOG.

## [1.18.0] - 2026-12-08


- **`v1.18.0`'s WASI artifact** is `56b9b371ea6f2f1e03f9be9ac67cfbedafaa3e47812409741cbf41080552c81a` (1908214 bytes), built by `wasi/ci/build.sh` for `wasm32-wasip1`
  from the tree at `cbee82e2`, recorded **before the tag existed** so the release run can verify it (#1702).
  `wasi/ci/check-recorded-digest.sh v1.18.0` compares this number with the release page's.

The gate's verdict became an artefact an auditor can check, and the release of record's own artefact was repaired
without moving its tag. No engine behaviour changed; the public API is untouched, and a host on `=1.17.0` can stay there.

### Added

- **`--verdict-check` and `--verdict-migrate`** (#1695, #1705). A stored run document now carries `commit` and `tree` as
  two facts, and a `steps[]` row per check with `name`, `status`, `seconds` and the step's own first line of output;
  `not_judged` is a row status with a reason, never a bare count. `--verdict-check <path>` says whether a document is
  auditable and names what it is missing. `--verdict-migrate <path>` **writes** the corrected object, re-checks it and
  reports the checker's answer; `--print` is the read-only form and says on stderr that nothing was written; a document
  that already passes is refused unless `--force`, because rewriting a passing record is a change to a record.
- **`wasi/ci/record-digest.sh`** (#1702): records the WASI artifact's digest *before* the tag exists, and refuses on any
  host but the release's platform — the artifact is reproducible per host, not across hosts: `docs/releases/1.17.0.md`
  records both numbers for one tree, 229 bytes apart. No digest is abbreviated in this section, because a prefix in a
  release section reads as that release's artifact (#1509, and the rule that caught this line after `v1.18.0` was cut).
- **`verify-digest.yml`** (#1702): rebuilds the tagged tree on `ubuntu-latest` and compares it with the recorded number.
  `v1.17.0`'s row was closed by it — the tag's own tree reproduces the published digest byte for byte.

### Fixed

- **The reachability guard answers the same five times on one tree** (#1701). Its membership test was a two-process
  pipeline under `set -o pipefail`, so either side's failure was read as "not declared": five serial runs agreed, and 30
  concurrent runs disagreed three times, each on a different file. The declarations are written once per crate and the
  test is one process with its own status; a status above 1 is now an error rather than a finding. The row also prints
  the tree it ran on as its first line.
- **The reference guard names both remedies, and a row nothing references is a failure** (#1703). A name that is not
  registered now gets *say what it is* and *register it with the evidence*, labelled separately; five registry rows were
  referenced nowhere and were removed.
- **The release of record's gate document passes its own check** (#1705). `v1.17.0`'s artefact held a commit in the field
  called `tree`, no `commit`, no `steps`, and a `not_judged` count with no subject, so `--verdict-check` on the artefact
  of the release exited 1. It is repaired at `docs/evidence/gates/v1.17.0.json`, cited from its release record. The tag
  does not move and the numbers are unchanged; `not_judged: 1` survives as `not_judged_before_migration` because that run
  counted a row it never named.

## [1.17.0] - 2026-12-08

### Added

- **`ExecutionStatus::NothingRan` — a run whose declared steps produced no task result is not `Completed`** (#1688).
  The rule was `if task_results.is_empty() { Completed }` on both entry points and, in its own wording, on the resume path
  ("no failed node" ⇒ `Completed`, even when no node had reached a terminal state). That is how 37 settlements came to read
  `Completed` beside an attestation whose every step said `no result for step '<id>'`: a status asserted by absence, on the
  field a host publishes. The new outcome is a variant, not a sentence, so every match had to answer for it — the compiler
  found three (`make_final_state`, and twice in the MCP facade), none behind a wildcard, and `is_terminal()` lists it
  explicitly while `is_nothing_ran()` says what it is. A pause stays `PendingApproval` and a plan that declared nothing stays
  `Completed`. **Public API: a new variant of a public enum — the minor above, not a patch.** A host pinned to `=1.16.1` must
  decide what the new outcome means before it can read one.

### Fixed

- **A step's observed effect is the write, and the window that observes it opens when the node starts** (#1686). The
  dispatcher marked a node `Running` in its session and told nobody: progress was published only on a terminal status, and
  the effect recorder opens a step's window on `Running` and closes it on the terminal one — so the per-step set was empty on
  every run, even when the file was in the tree. Measured: run-level `observed_effects` carried `marker.txt` with its digest
  while `steps[0].observed_effects` was `[]`, in the same record. The transition is now published where it happens.
- **The met claim is about the tree the receipt named** (#1687). #1676's sentence — `expectation_met: true`,
  `observed_effects: []`, the file in the process's own directory — is now impossible: a declared effect that the named tree
  does not show makes the step's expectation unmet, and the detail names the tree and, when the file exists in the process's
  base instead, that path too. The claim is decided against the declaration ("what must be true afterwards"), not against the
  delta ("what changed"), which differ in both directions. No base is chosen: `write_base()` is untouched and ADR-027 stays
  parked.
- **The signed envelope's `file_paths` is what the run observed, not a regex over its prose** (#1680, #1686).
  `extract_file_paths` scanned `task_results[].output` against a fixed extension list with no `.txt` and no right-hand
  boundary, so a `.txt` write was attested as nothing and `notes.cpp` was recorded as `notes.c` — a wrong path in a signed
  record, which is worse than a missing one. The envelope now carries the same set the attestation is sealed from. A run with
  no effect recorder (the LLM/CLI path) reports no paths rather than a list inferred from its own sentences.

### Changed

- **`v1.17.0`'s published WASI artifact** is `7eac2eaf1a8a9bfb10f4429f3221813c4a6b11adb2c094bb6f7abcf1be463dba`
  (1,908,177 bytes), built by `package-wasi` on `ubuntu-latest` at `ef532562` and carried by the `v1.17.0` release page
  beside its `.sha256`. Quoted in full, from the page, because a prefix denotes no artifact and a number measured before
  the tag denotes one that never shipped (#1509); `wasi/ci/check-recorded-digest.sh v1.17.0` compares these two.
- **`run_receipt`'s own surface test runs a tool that exists** (#1689). `tests/run_receipt_surface.rs` submitted
  `tool: "file-read"`; the dispatchable name is `file_read`, so the step could not succeed and the test's digest-only
  assertions never noticed. Two new tests run a real `file_write` and assert the four things the epic is about — the file
  with its declared content, exactly one task result, the met claim against the file system, and the observed effect with a
  digest — with a negative control in the same file: a step whose output names a path it did not write records no effect.
- **`tests/receipt_truth_one_door.rs`: the same claim measured through the published door** (#1685). Four cases — CWD
  elsewhere, CWD equal, an absolute path outside the tree, and an approval pause — and it is the test that falsified the
  epic's own hypothesis: the two runs whose outcomes disagreed (`Completed` with a file in a tree the record did not name,
  and a file in the tree it did) printed the **same** sentence, because the per-step set was empty in both.

- **A gate verdict is a file, not scrollback** (#1679). `local-ci --json` printed the object and wrote nothing, and
  `.pi/output/` is gitignored, so a "passed: 126, failed: 0" quoted in a PR body could not be checked after the run that
  produced it exited — the claim outlived its evidence. The object now goes to `.pi/.local-ci-runs/<utc second>-<head>.json`
  as the **same string** that is printed (not a second serialization, so the file and the terminal cannot disagree), the
  path is named on **stderr** so `local-ci --json | tail -1` still parses, and a second run in the same second gets a `-2`
  suffix rather than overwriting the only copy of what the first measured. `--verdict[=<head>]` re-reads what was stored —
  one command, no lock and no build, exit **3** when nothing is stored, because "no verdict" and "a verdict" must not look
  the same. The directory is ignored for the reason `.pi/output/` is, plus one the earlier design did not have to face: the
  gate's own verdict counts uncommitted paths, so a run's own artefact must not make the next verdict describe a dirty tree.
- **The `packaged-surface` stage is priced, so the cost gate stops failing on a stage nobody watched** (#1681). The
  stage ran 3.5 job-minutes on run `45500255709` (main at `06c710e8`, 1 leg) and `.github/ci-budgets.tsv` had no row for
  it, so `ci_budget_report.sh` failed every observation with *"an unpriced stage is a cost nobody is watching"* — a gate
  that is red on its own coverage rather than on a regression. The row is `4`, set from that run per the file's own rule
  (worst run measured, rounded up: a contended 3.5 is a conservative ceiling), and the report now prices it
  (`packaged-surface 3.5 / 4 ok`) with the run exiting 0. Measured both ways: deleting the row returns the finding, and a
  row without `set_from` fails on the row itself.
- **A run that cannot be sealed is refused before it starts, and the absence of a digest says which of three conditions it
  is** (#1675). Measured: a host started without `RIGORIX_HMAC_KEY` accepted a receipt, dispatched the run, wrote
  `state/receipts/<id>.json`, ran the step, and answered `Infrastructure { detail: "the run produced no attestation digest" }`
  — one sentence for three conditions (no key, sealing switched off, a store that refused), and the reason reached only a log
  the caller does not read. `SealOutcome` replaces `Option<String>` on the run: `NotDeclared`, `Sealed { digest }`, or
  `NeverSealed { cause }`, and `SealFailure::code()` is `signing_key_absent` / `sealing_not_wired` / `seal_failed`. The run's
  own door refuses a process that cannot seal **before** the assembly is built (`RunReceiptError::CannotSeal`, code
  `signing_key_absent`, sentence naming `RIGORIX_HMAC_KEY`, nothing written and no step run), and a run that was dispatched
  and then could not be sealed names its execution id and the state (`RunReceiptError::NotSealed`) instead of reporting a
  missing digest. The three causes are decided before the store exists — a switched-off seal no longer writes a record into
  the default directory that nobody has a store to read. The MCP response carries the cause too (`seal_cause`), so a client
  that branches on `not_sealed` no longer has to guess that the missing thing is an environment variable.
- **A state file is owner-only, a refusal names a line, and a resource URI is decoded before it is looked up** (#1658
  items 2, 6 and 7 — the three that were "reported, not reproduced", so each was measured first). Measured: with `umask 022`,
  `std::fs::write` gives **0644** and `create_dir_all` **0755**, so an audit envelope — prompt, paths, findings — was readable
  by every account on the host, and so were templates and receipts; `common::private_fs` now creates state files `0600` and
  their directories `0700`, through the temp file that the atomic rename makes the destination (so a file written before the
  rule is tightened when it is replaced). Measured: `parse_document` put `toml`'s **byte offset** in the `line` field, so a
  type error on line 9 was refused "at line 62"; it now counts newlines, over bytes so a non-ASCII document cannot be
  miscounted. Measured: `rigorix://templates/echo%2Dtemplate` was "not found" because the segment was used literally; it is
  now percent-decoded **before** validation, so an encoded `/` is refused by the same rule as a literal one instead of
  reaching the store. And the cost observer prices **the CI workflow**, not "whatever finished last" (#1670): an image build
  that completed after CI was compared against the CI stage budgets and produced 16 breaches, every one of them "a budget for
  a stage that did not run".
- **Every template action is driven to a real effect, and two booleans stopped being read as strings** (#1660). The
  conformance suite writes a `[[nodes]]` dialect document, reads it back through the store's own `get`, and hands the
  converted step's tool and parameters to the engine's **tool implementation** in a temp workspace — then asserts what
  happened: the bytes on disk, the staged index entry, the commit subject, the file the command created. The action count is
  derived from `TemplateAction`'s own source and must equal the exercised set plus the one action the conversion refuses
  (`lsp_query`), so a tenth action fails the suite until it is driven. Writing it found the class it exists to find:
  `file_patch`'s `before` and `git_commit`'s `auto_stage` were read with `get_string(...) == "true"`, so a plan step carrying
  a JSON boolean — which is what the dialect and every real caller produce — silently got `false`, and an insert-before became
  an insert-after. Their unit tests passed because they built the string. `ToolInput::get_bool` accepts both shapes, and a
  `git_commit` that fails now names git's reason instead of printing `Git commit failed: ` and nothing.
- **The template tool may not lower the bar it is judged by** (#1655, ADR-026). #1655 made an overwrite that drops
  `requires_approval` *visible*. It did not stop it: the store writes `.rigorix/templates`, which `file_write` is already
  refused (any `.rigorix` segment is protected), so the sanctioned writer was performing a write the ordinary writer is
  forbidden to perform. Three changes are now refused by the store before anything is written — an approval removed, a step
  retargeted at another tool, a step deleted — and the refusal names the step, the field and both values. An added step or
  approval, a description edit and a parameter change are applied and reported as before. The remedy for a refusal is the
  operator's edit on disk, deliberately: a request field that permits a downgrade is a field the agent can set.
- **Every child process is spawned with a declared environment, and the declaration is a constructor rather than a
  reminder** (#1661). Measured: 68 `Command::new` sites across the five crates and two policies among them — `run_command`
  cleared the environment, the precondition runner inherited everything until #1653, and every fixed-argv `git` spawn inherited
  the whole parent environment. That last one is not cosmetic: `git commit` runs the repository's hooks, and a hook is a
  program the repository supplies, so `RIGORIX_HMAC_KEY` — the key an audit envelope is signed with — reached it.
  `process_env` now declares git's own plumbing (`GIT_AUTHOR_*`, `GIT_DIR`, `GIT_INDEX_FILE`, …) and refuses the names that
  name *programs* (`GIT_SSH_COMMAND`, `GIT_EXTERNAL_DIFF`, `GIT_ASKPASS`, `GIT_CONFIG_COUNT`); `git_std_command()` and
  `git_tokio_command()` return a command whose environment is already declared, so the "inherited" state is not reachable.
  The guard is `.pi/scripts/validate-spawn-sites.sh`: a production `Command::new(` must declare its environment within 15
  lines, or hold a row in `.pi/spawn-sites.tsv` **with a reason** — a reasonless row and a stale row are both refused. The
  runtime proof is a `pre-commit` hook that dumps its own environment: the dump has no `RIGORIX_HMAC_KEY`, no `GITHUB_TOKEN`,
  no `ANTHROPIC_API_KEY` and no `SSH_AUTH_SOCK`, and does have `GIT_AUTHOR_NAME` and `PATH`.
- **Every guarded route enforces *its own* row, and a preflight is answered from the row too** (#1659, last mile).
  The table made a route without a policy inexpressible; it did not stop a mounted handler from taking the decision from
  `crate::origin` directly — which is what `/events` did, so its `Guarded` row was a declaration nothing read, on the route
  that streams a run's metadata. `/events` and both `OPTIONS` handlers now obtain their answer from
  `policy_for("<their own path>")`, and `server/tests/route_policy.rs` enumerates **the router's own table** and requires
  each handler's body to name the path its row names — derived from the row, never written in the test, because a suite that
  hardcodes `/mcp` proves one route and is exactly how the third one was missed. Also corrected: `protected_shell_refusal`'s
  doc comment carried both the old rule and the new one (#1654); what it cannot see is **command substitution**, which the
  comment now says instead.
- **The audit trail is bounded by a count, a step's `cwd` is refused rather than dropped, and a provider endpoint must be
  verifiable** (#1658, three of the seven bullets). `.rigorix/audit/` grew one file per run, forever: `prune` existed and its
  only call sites were inside the test module, so a request loop grew the host's disk without bound. The store now enforces a
  **count** (`RIGORIX_AUDIT_MAX_ENVELOPES`, default 5 000) on every save, removes the oldest past it, and records that it did
  — a count rather than an age, because retention by age empties the trail after a quiet month while the finding was disk
  growth. A step that declares `cwd` used to run in the engine's directory with the declaration silently dropped (measured:
  zero `.cwd(` call sites in `engine/src`); it is now refused with `cwd_unsupported` and a message saying the step was not
  run, because a step that silently runs somewhere else is the defect. And a precondition provider endpoint must be `https://`
  unless `RIGORIX_PRECONDITION_ALLOW_PLAINTEXT` names the host — the provider's answer gates a step, so an on-path attacker
  would decide it. The runner image is **pinned by digest** in `action.yml` (`@sha256:c581eefa7e1204119c44a8800647347c7163d542b568511b99741b1eb4e8e552`,
  the multi-arch index of 2026-11-24) instead of following the mutable `:latest` tag, with the command to update it written
  beside it — a tag under a registry credential is a place where what every consumer executes can change without a commit.
- **The advertised MCP schema is the contract, `validate_plan` sees an unknown tool, and the caller gets the output**
  (#1657). A schema-conformant client hit four sequential `missing field` errors, one per round trip: the deserializer
  demanded `step.description`, `step.requires_approval`, `constraints.blocked_tools` and `constraints.extensions` while the
  advertised schema called them optional. They are optional now (`#[serde(default)]`), so the document a client builds from
  the schema is the document we accept — and the schema's own `required` sets are pinned by a test so the fix cannot be
  "move the schema to match the deserializer". `rigorix_validate_plan` returned `valid: true` for
  `tool: "definitely_not_a_tool"`; the dispatcher's tool set is now published once
  (`DISPATCHABLE_TOOL_NAMES`, with a test that it equals the dispatcher's own arms) and every unknown tool is reported at
  once with the three closest known names. And `output` — serialized into the DTO and then dropped at the response — is
  returned per step with a 32 KiB cap and an explicit `output_truncated`, so `file_read` no longer reports `Completed` with
  nothing in it.
- **The anchor requires a verifiable channel, refuses the published seed, and states what it trusts** (#1663).
  `RIGORIX_ANCHOR_URL` was required to be nothing in particular, so an on-path attacker could answer the anchor without
  knowing any key — and that answer gates a step. It must now be `https://`, or name its host in
  `RIGORIX_ANCHOR_ALLOW_PLAINTEXT` (a local mock is an explicit decision); a slice whose configured key is the published
  development seed (`07…07`) is refused **by name and fingerprint** rather than verifying; and startup prints the configured
  anchor's key fingerprint once, so an operator can see what they trust instead of inferring it from an old environment
  variable.
- **Every operator TOML refuses unknown keys, and the documentation's config examples are parsed as fixtures** (#1662).
  The operator surface was the *least* strict parser in the tree: `deny_unknown_fields` on the precondition document only, a
  documented key the schema rejects (`action` where the field is `failure` — the README taught it), a typo that parsed to
  zero rules, and `doctor` printing "armed" for that file. Eight operator documents now refuse an unknown key
  (`sequence-policy`, `permissions`, `hooks`, `quality-gates`, `policy`, `capacity`, `effect-commitment`, `preconditions`),
  and a test asserts it per document — naming the type the TOML is **parsed into**, which is the private `Raw*` layer where
  a validated type is not `Deserialize`. The README example is fixed, and a doc-fixture test parses the documented
  `.rigorix/preconditions.toml` blocks so prose and schema cannot drift again.
- **The shell decision is taken on the operand the child will use, and a migrated template cannot drop an approval
  requirement silently** (#1654, #1655, #1656). `run_command` is `sh -c`, so `~`, `$VAR` and globs expand **after** the
  allowlist decision: `cp $CFG .rigorix/hooks.toml` was allowed on the strength of the string `$CFG` and then wrote the
  operator's config. The R5 decision now expands the words first — `~`, `$VAR`/`${VAR}`, and globs against the directory the
  pattern names — using the child's own allowlisted environment, so the values are exactly the ones the shell will see; the
  expansion is used for the decision only and never becomes a string handed to a shell. `rigorix_create_template` now
  **reports what an overwrite changed** in the three fields that govern a run (`tool`, `parameters`, `requires_approval`),
  keeps the previous definition under `.versions/<name>/<epoch>-<digest8>.toml`, and says so in a `governance_warning` when an
  approval requirement was removed. Plan `constraints` are enforced at the one door a plan is parsed through, so
  `blocked_tools` naming a tool the plan uses and `max_tool_calls` below the step count are refused before dispatch — and an
  approval that records nothing (an unknown step name, or a store that stayed empty) is now an error rather than
  `Approval recorded — more steps still pending`.
- **Every mounted route declares its policy, and the router is built from the table** (#1659). The audit's most expensive
  finding on both repositories is one shape — a control on one of several routes: `/mcp` had an origin guard and `/rpc` had
  none. `server/src/route_policy.rs` is now the declaration (path, methods, auth, origin, content types, and a rationale per
  row) and `app::router` **iterates it**, so mounting a route without a policy is not expressible: there is no second place to
  add one, and a literal `.route("/x", …)` fails a test. Handlers take their decision from their own row (`policy_for(path)
  .enforce_origin(&headers)`), so a route cannot declare one thing and enforce another. The table test prints the row it is
  about. Writing it found a hole of exactly the class it exists for: `GET /mcp` and `DELETE /mcp` answered before consulting
  the guard — the table said `Guarded` and two of the three handlers were not.
- **A precondition check no longer inherits the signing key, the operator's tokens or the SSH agent** (#1653). The runner
  spawned its check with the full parent environment — no `env_clear`, no allowlist — so a check script, or any library it
  loaded, held `RIGORIX_HMAC_KEY` (the key that makes evidence verifiable, i.e. the ability to *sign envelopes*), the
  operator's registry and model-provider tokens, and `SSH_AUTH_SOCK`. The register row `precondition:operator-argv` claimed
  "an explicit environment", which was true of `run_command` and false of this spawn. It now uses the **same** allowlist
  (`apply_child_env`: PATH/HOME/LANG/LC_ALL/TMPDIR/SHELL/TERM) plus only the four `RIGORIX_*` step facts the runner sets, and
  the register row states what the child still is not. The test plants the four forbidden variables in the parent and asserts
  their **absence by name**, and asserts the `RIGORIX_` namespace is exactly those four — a rename cannot pass silently.
- **The HTTP front door has one origin decision, and `/rpc` is no longer reachable from any page on the internet** (#1650).
  The guard existed once, in `mcp_http.rs`, and was wired to `/mcp` only: `/rpc` had none, so in free mode — the shipped
  default — a page served from any origin could drive `rigorix.execute`/`rigorix.approve` on `127.0.0.1:3001`, and `/rpc` did
  not require a JSON content type either, so a browser could send it as a **simple request** that never preflights. `/events`
  had no check at all. `server/src/origin.rs` is now the single decision, called by all three routes: no `Origin` is allowed
  (a non-browser client is not the attacker), `Origin: null` is **refused** (a sandboxed iframe or a redirect is not the
  absence of an origin — the old `/mcp` guard allowed it), loopback or same-origin is allowed, anything else is refused naming
  the page's origin, and a body-carrying route refuses a browser request whose content type is not `application/json`.
  `OPTIONS` on `/rpc` and `/mcp` answers an explicit 403 with no CORS grant instead of the 405 that left the preflight-free
  path open. Free mode stays a supported choice and is documented as a **non-claim** in `docs/deployment.md`; a non-loopback
  bind prints one loud line naming what becomes reachable (`rigorix.execute`, `rigorix.approve`, `/events`) and never refuses
  to start. The suite drives the **production** route table and enumerates it from `app.rs`, so a route added later without a
  decision fails a test instead of joining the table unguarded.
# Changelog

All notable changes to Rigorix are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

This file is the in-repo home for release history — the README is a product page
and links here. Each entry lists the pull requests merged and the issues closed in
that version's window, derived from git and the issue tracker, so the entries and
the tags cannot disagree. Backfilled 2026-10-15.

The release train is `rigorix-engine` / `rigorix-mcp` / `rigorix-cli` /
`rigorix-actions`, which version together. `rigorix-actions` is the adapter crate and
the Docker image behind `action.yml`; its version is the version of the engine it
adapts. It was outside the train until 1.11.0, which is why its numbers jump from
1.4.0 to 1.11.0 — for seven weeks it was skipped as "already published".

## [1.16.1] - 2026-11-18

### Fixed

- **The packaged-surface check compiles against the run surface the crate actually has** (#1643). `1.16.0`
  was tagged and published nothing: the release's `check-packaged-surface.sh` fixture — the one artifact
  that proves the *tarball* exposes the door a host compiles against — still called
  `run_receipt(workspace, receipt, Vec::new(), config)` with the `steps` argument #1629 removed, so the
  release failed at `error[E0061]: this function takes 3 arguments but 4 arguments were supplied` before
  `cargo publish` ran. The fixture now calls `run_receipt(workspace, receipt, config)`, and the packaged
  tarball is asserted to expose `receipt::{Receipt, verify, Attestation, run_receipt}` and
  `gate::infrastructure::assemble`. No crate was published under `1.16.0`; the version is skipped rather
  than moved, because a tag is immutable even when the run behind it produced nothing.

## [1.16.0] - 2026-11-18

### Changed

- **The local gate has the noise floor the CI-side gate already had** (#1612, first half). A release-prep run at `23a78b2d`
  passed 126/126 steps and failed three budget rows; two of them — `test` +29 s and `guards` +13 s — are inside the per-stage
  run-to-run spread this project measured and wrote down (0.4–1.3 min, `.github/ci-budgets.tsv`), which is why the CI-side gate
  only fails beyond a 1.5-minute floor (#1523). The local gate had zero tolerance, so it reported its own measurement as a
  regression. `.pi/local-ci-budget.tsv` gains a `band` column, derived and checked rather than typed —
  `band = min(78, warm_ceiling)` for a stage, `0` for `total`, with the `78` read out of the recorded spread by
  `validate-budget-derivation.sh`, which refuses a hand-widened or hand-narrowed band — and the gate now **warns** inside a
  row's band (printing the movement, the ceiling and the band it was compared against) and fails only beyond it. No ceiling
  moved, and no sample was re-derived: `test` and `guards` describe fully warm runs, and a ceiling re-derived from a
  mid-regime run would encode a compile those stages never did.
- **The run-level `total` row is conditioned by the same rule as every stage** (#1612, second half). It split at
  `COLD_CRATES = 100`, so a run that built 31 crates was "warm" and judged against a 12m50s ceiling sampled from runs that
  built nothing, while it took 23m10s — the compile is real and is charged to the run. The threshold is gone: every row, stage
  or run, asks one question, "did this subject pay a compile?", and one crate is a yes. `lint` at 11m21s had already shown
  per-stage conditioning working by passing on the cold column; the run-level row now answers the same way. No ceiling moved —
  the `total` row's cold sample is still the 2409s one — so a 23-minute run that built crates passes and a 23-minute run that
  built nothing still fails.
- **The template conversion is total, and an action it cannot represent is refused instead of becoming `run_command ""`**
  (#1651, critical). `mcp/src/template_tools/infrastructure/filesystem_repository.rs` mapped every action except four into
  `{"command": ""}`, which `sh -c ""` exits 0 from: a `git_stage`/`git_commit`/`file_patch` node reported success while the
  index, the log and the file were untouched, and a `requires_approval` step paused, took a human signature and then committed
  nothing. The catch-all is gone — the match is exhaustive over all ten `TemplateAction` variants, so a new variant is now a
  build error — and each action maps to the tool the engine's dispatcher actually executes, carrying the fields its extractor
  reads (`declared_scope` included, for the effect-naming tools). `ToolCall` is the tool it names; `lsp_query` has no dispatch
  arm and is therefore **refused** with `TemplateError::UnsupportedAction`, naming the action, the file and the nine tools that
  do exist, rather than producing a step that can only fail. A test asserts the conversion suite's length equals the enum's
  variant count, read from the enum's own source.
- **A gate verdict names the tree it was taken on** (owner's rule, 2026-11-24). A `cargo update` ran while a gate was
  mid-flight: `Cargo.lock` changed under it, and the numbers that came out described neither the old tree nor the new one — a
  green whose subject moved is the same class as a skip counted as a pass. `local-ci.sh` now prints
  `tree <sha>, <n> uncommitted path(s)` with every verdict and, under `--json`, emits one line
  `{"verdict":…,"tree":"…","dirty":N,…}` so a quoted number is always checkable against its tree. The functions are tested
  for both states, including **outside a git tree**, where the sha is `unknown` and the count is `0` — an empty answer and a
  zero are different facts.
- **A lock directory is runtime bookkeeping, and the hygiene rule says so instead of listing junk names** (owner's rule,
  2026-11-24). `.pi/.local-ci.lock/{pid,tree}` reached `main` because the guard enumerated what junk *looks like*.
  `validate-repo-hygiene.sh` now refuses **any tracked path with a directory component ending in `.lock`** and **any tracked
  path whose final segment is `pid` or `tree`**, so renaming the parent cannot evade it; the `.gitignore` line added for
  `.pi/.local-ci.lock/` is convenience, not the control. Self-test: two findings planted, both refused.
- **One `.rigorix/**` decision for the shell and the write route, and `doctor` stops calling an empty config armed** (#1652).
  `check_file_write` refused `.rigorix/**` and `check_bash` had no such rule, so `file_write` on
  `.rigorix/preconditions.toml` was denied while `cp` on the same file through `run_command` was allowed — the control was
  held by the type and lost at the seam (the audit's `by_file False` / `by_shell True`). `check_bash` now applies the same R5
  rule to the words a command names, in the same modes, and resolves each path-shaped word so an alias of the protected
  directory is the protected directory; a read (`cat`, `ls`, `grep`) is still allowed, because the file route allows it too.
  A differential test pins the two routes to one answer per mode, and a *control* test keeps an ordinary shell write allowed.
  Separately, **presence is not arming**: a `preconditions.toml` that parses and declares zero `[[preconditions]]` was reported
  by `doctor` as `✓ precondition gate armed`, so every step it would have judged was dispatched unjudged. `PreconditionSetup`
  now carries the rule count from the same parse that armed the gate, `doctor` reports `armed (N precondition(s))`, and the
  zero-rule file is a **failure** that names the file and says the gate "is present and gates nothing". The operator TOML is
  strict: `PreconditionConfig`, `Precondition` and `ProviderSpec` carry `deny_unknown_fields`, so the audit's typo
  (`[[precondition]]` singular, `version = 1`) is a parse error naming the key instead of a silent zero-rule config.
- **The executable resolution requires an executable, and its refusal names what it rejected** (#1646). `resolve_program`
  returned the first `PATH` entry whose **name existed** (`is_file()`), so a non-executable `~/.local/bin/env` — a shell script with
  mode `-rw-r--r--` — shadowed `/usr/bin/env` and every `run-command` of an allowlisted `env` failed with `EACCES`, reported as
  `Failed to execute command 'env': Permission denied`: the command the caller wrote, never the file the resolver chose. A candidate
  must now be an executable file, the search **continues** past one that is only a file, and when nothing can run the refusal names
  every rejected path with its reason. The spawn failure also names the resolved path. `resolve_program_in(program, search)` takes
  the search path explicitly, so both halves are tested without mutating the process environment — including the shape that broke
  the host: a 0644 `shadow-tool` earlier in `PATH` and the real 0755 one later.
- **The suite runs once, and the feature set does not flip (#1647, guardian-framework#105).** `validate-ci.sh` ran
  `cargo build` + `cargo test`, and `validate-integration.sh` ran `cargo test --tests`, in every crate, after the `test` stage had
  already run the suite — and a plain `cargo test` **resets the feature set to the default**, so every test binary the gate had
  just linked was relinked. `.pi/scripts/local-ci.sh` now exports `GUARDIAN_GATE_RAN=1` when the run will execute its `test` stage,
  and only then — a flag set unconditionally would make `--stage lint` skip the tests and run nothing, which is the bug the
  framework shipped first. The two validators skip the build and the suite, print which stage owns that subject, and keep
  everything the gate does not own: workspace shape, clippy, format, audit, and the integration-seam check, which now asserts
  reachability instead of re-running the binaries.
- **The gate run for #1622 was red for a reason that was not in the tree**, and it is filed rather than patched here (see #1646):
  `shell_policy::resolve_program` accepts the first `PATH` entry whose file *exists*, so a non-executable
  `~/.local/bin/env` shadowed `/usr/bin/env` and every `run-command` spawn failed with
  `EACCES` — reported as `Failed to execute command 'env': Permission denied`, naming the command and not the file it
  chose. Bisected by hand (`env -i` passed, the full environment failed, `PATH` was the variable) and disclosed because
  this branch's gate was re-run with `/usr/bin` first to measure the change under test.
- **A budget sample says what machine it was taken on, and a contended host does not judge the code** (#1622). A ceiling is a
  duration; a duration is a measurement of the code only when the host is not also moving — the same portable step ran **2 s alone
  and 45 s inside a run at load 16.15**, and the budget could only report the 45 s and fail the run. Every row's `machine` column
  now carries the load its sample was measured under (`8-core (aarch64, macOS), load 11.01`); `load unrecorded` is legal only for
  samples taken before the counter existed, and `validate-budget-derivation.sh` refuses it after that date, refuses a row that
  states no load at all, and plants both defects in its self-test. A full run prints `the budget was judged at load N on M core(s)`
  and, when load exceeds the core count, the rows it finds over their ceiling are reported as **not judged** — printed, counted
  separately, neither passed nor failed — because "could not measure" is its own state (#1599) whether the missing thing is the
  compile count or a quiet machine. The `packaged` row took the first sample with a load recorded.
- **The packaged surface is compiled before the tag, not after it** (#1643). `1.16.0` was tagged and published nothing:
  `#1629` removed `run_receipt`'s `steps` parameter, the packaged-consumer fixture kept the old call, and
  `.github/scripts/check-packaged-surface.sh` had exactly one caller — `release.yml`, i.e. the event it guards. Every gate was
  green on a tree whose packaged tarball had never been produced. **CI now runs it on every change that can reach the surface**
  (`📦 Packaged surface`, a mandatory stage keyed by new `engine/src/receipt/**` and `engine/src/gate/**` rows in the affected
  map), and `local-ci` gained a `packaged` stage with its own budget row — `cargo package` plus two `cargo check` windows is
  ~75 s, which no existing stage's ceiling covers, and widening a stage to host an unrelated check is how a budget row stops
  describing its subject. A failure now prints the **expected call shape**, the crate, the version and the tarball it checked, so
  fixture drift is a ten-second read instead of an `E0061` investigation; the success line names every path it asserted.
  `RELEASING.md` and the wasm runbook gained the pre-tag block that runs it before a tag exists.
- **An executor's gate is a value the config has to name, not a field it can omit** (#1636). `ParallelExecutionFactoryConfig::precondition`
  was `Option<PreconditionSetup>`, and `None` is what you get by *omitting* the field — so "run ungated" was a decision nobody
  wrote down and a reviewer could not see. It is now `PreconditionArming`, which has **no `Default`**: a hand-built config writes
  `PreconditionArming::absent()`, and `grep -rn 'PreconditionArming::absent()'` is the list of every executor deliberately left
  ungated. The assembly arms it from the operator's file and remains the only place a *loaded* setup is attached. Two tests hold
  both halves: the default writes the absence down and attaches no gate, and an armed config — the same constructor, one
  different value — does attach one.
- **A source file no module declares is gone, and cannot come back unseen** (#1637). `mcp/src/engine_wiring.rs` was a second engine
  composition: `#[cfg(feature = "real-engine")]` on a feature no manifest defined, `build_engine_facade` mentioned once in the
  workspace (its own definition), a `panic!` where the fifth composition's failure would be. No `mod engine_wiring;` existed
  anywhere, so **rustc never compiled it** — which is why no guard could see it: `one_assembly.rs` scans code that compiles, and
  the panic baseline is regenerated from a build. Deleted. The new `.pi/scripts/validate-source-reachability.sh` is the general
  form: every `*.rs` under a crate's `src/` must be reachable from its crate root, with an allow-list that requires a *reason* per
  row and fails on a row that matches nothing. **Two findings from the deletion:** the panic baseline *did* hold a row for the
  file — a site no build ever produced, so that row was generated by reading text — and ADR-024 cited `engine_wiring.rs:66-67` as
  evidence for where the state dir lives, so a decided document rested partly on a file that never ran. Both corrected.
- **The portable slice has one owner, and the pipeline calls it** (#1641). The job restated three of the script's invocations, and
  the warning policy that made #1626's outage possible lived in two places — the job-level `env:` and the script's own `RUSTFLAGS`.
  They agreed the day they disagreed. `ci.yml`'s `portable` job now installs the target and calls
  `.pi/scripts/validate-portable-slice.sh --require-target --with-tests --with-bundle`; `local-ci` calls the same script with
  `--with-tests` instead of restating the test invocation. `--require-target` makes a missing target the run's verdict rather than
  a caveat under a green line, because a job cannot skip its subject. A guard in the shape of `one_assembly.rs`
  (`engine/tests/one_portable_invocation.rs`) fails when `--features portable` or `wasm32-unknown-unknown` appears in the workflow
  outside the owner or an allow-list row with a sentence — and it names the file and line. **Planted and asserted:** restoring the
  old `cargo check` line made it report `ci.yml:251`, and the restored tree passed.
- **The MCP surface carries a receipt, and names which "no digest" state it is in** (#1630, ADR-025 D6). `rigorix_run` built
  `RunFromTemplateInput { … receipt: None }`, so every tool call returned a digest-less record and a caller could not tell "no
  receipt was declared" from "this surface cannot carry one". `rigorix_run` and `rigorix_execute` now accept an optional
  `receipt`, validated through the **crate's** door (`Receipt::from_document`) before the enforcement pre-check and long before
  the graph, so a malformed declaration is refused with the crate's own vocabulary and operands in `data.code` — deliberately
  disjoint from the gate's `precondition_checked` / `precondition_findings` / `precondition_denied`, because a declaration the
  engine could not accept is not a step it declined to run. The response names the state: `receipt_state` is one of
  `not_declared`, `sealed` or `not_sealed`, three facts a caller acts on differently, alongside `receipt_digest` and
  `attestation_digest`. The five `EXECUTION_TOOL_NAMES` do not move and the parameter is optional, so a call that sends none
  behaves exactly as before. An implementation of the façade that has not been taught to carry a declaration *refuses* one
  rather than dropping it — the default `execute_with_receipt` exists so a silently ignored receipt is impossible.
- **The receipt is the runbook: `run_receipt` derives the plan instead of taking one** (#1629, ADR-025 D3). `ReceiptStep` already
  carried `id`, `tool`, `parameters`, `depends_on`, `declared_effects`, `expectation`, `requires_approval` and `timeout_secs` —
  every field a plan step needs — and the surface took a second, caller-supplied `Vec<TemplateStepDef>` beside the declaration.
  While that parameter existed a host could run a plan its receipt did not describe, and the only thing that noticed was
  `verify_against_plan`: a comparison whose failure arrives *after* the effects. `run_receipt(workspace, &receipt, config)` now
  derives the runbook through one total function, `plan_from_receipt`, whose destructuring names **every** field of
  `ReceiptStep` so a future field is a compile error at the mapping site rather than a silently dropped property. A step it
  cannot map (an empty id, an id that repeats) is a typed refusal naming the offending id, before the graph and before any
  state write — refusal, not repair, because a declaration the engine completes on the author's behalf is not one. The one
  field with no counterpart, `expectation.description`, is carried into the runbook's description rather than invented, and
  nothing in the engine reads it.
- **Governance is a type and a guard, not a convention** (#1626, #1627, ADR-025 D2/D5). `OrchestratorServiceImpl::new` accepted a
  caller-built execution service, so "this engine consults ADR-017's gate at dispatch" was a property of a source file. It is now
  two instruments, because neither is sufficient: **`gate::domain::Governed`** is a witness with no content, a private field and
  one `pub(crate)` producer — the assembly — that `OrchestratorServiceImpl::governed` requires, so an orchestrator that has not
  passed the seam order does not typecheck; and **`engine/tests/one_assembly.rs`** is a source scan with
  `engine/.pi/architecture/assembly-allowlist.tsv` as its subject, because a type cannot reach `cfg`-gated code, macro-generated
  code, or a host that writes its own import. The named alternative for a caller that legitimately needs no gate is
  `OrchestratorServiceImpl::ungoverned`: the name is the documentation, and its call sites are counted. The guard reads
  production lines only and **skips** (not truncates at) a `#[cfg(test)]` module — a first version broke at the marker and was
  blind to everything below it, measured by planting a seam at the end of `mcp/src/host/mod.rs` and watching it pass. A row that
  matches nothing is a failure too: a stale permission is how the next bypass gets waved through.
- **One governed assembly: the engine publishes the call every host makes** (#1625, ADR-025 D1/D5). The tree had four assemblies of one
  machine, measured rather than asserted: `mcp::host::build_real_engine` wired nine seams by hand (2 297 lines),
  `actions::main` eight (1 284), `cli::cli_boundary::orchestrator` used `GateSetup` and wired the rest (888), and
  `receipt::api::run_receipt` — the only one that looks like an API, written *after* `GateSetup` existed — attached no
  precondition gate at all (417). A host that reached that fourth one obtained an engine which could not tell "no findings" from
  "no gate": the two are the same output. `gate::infrastructure::assemble(GovernedAssemblyConfig)` is now the door: one `async
  fn`, not a builder, which reads the operator's `.rigorix/` files and attaches the precondition gate, the sequence policy, the
  capacity ledger, the effect commitment, the approval binding, the permission enforcer, the sandbox declaration and the
  recovery recipes **in the order they are consulted**, then constructs the orchestrator and the seal. The workspace root, the
  state directory, the signing key and the permission mode have no default — each one defaulted wrongly produces a run that
  looks governed and is not. All four hosts now call it; `PreconditionSetup::from_env` and `SequencePolicySetup::from_env` appear
  nowhere outside the engine. `run_receipt` gained what the assembly made visible: `RunReceiptError::RefusedAtGate`, because a
  step refused before dispatch is not a step that ran.
- **A step result says *why* it failed, so a host can match a code instead of a sentence** (#1625). The dispatcher has recorded
  the reason a step was refused (`precondition_denied`, `sandbox_undeclared`) since the precondition gate landed; the
  orchestrator's mapping dropped the field, so every host saw only the prose — the same defect class as an abbreviated digest,
  a fact present and unusable. `TaskResult` now carries `failure_type: Option<String>`, and `TaskResult::refusal(..)` fills it.
  This is a **host-visible behaviour change**: `rigorix_mcp`, `rigorix_cli` and `rigorix_actions` receive the code, and
  `RunReceiptError::RefusedAtGate { step, code, detail }` is that code surfaced to a receipt's caller.
- **The attestation store has a read side, and the location rule has one owner** (#1628, ADR-025 D4). `FileAttestationStore`
  exposed `put` and no `get`, so the only way to obtain a sealed attestation was to know where the store had put it — and
  `receipt::api::run_receipt` did exactly that, spelling `<state dir>/attestations/<id>.json` in a second file. Two files held
  one rule and the copy outside the store was the one that would be edited. `get(execution_id)` now returns the same
  `StoredAttestation` the writer returns, carrying the sealed **bytes**, so "what the store wrote" and "what a verifier
  receives" cannot diverge; the location rule is one private function called from both sides, so the state-directory refusal
  applies to a reader as well as a writer. A miss is `UnknownExecution` — typed, so "never sealed" is distinguishable from
  "cannot read", which is the question a host displaying a finished run and a verifier handed a digest from last week each
  ask. An execution id that is not a file stem (`../escape`, `a/b`) is refused by name rather than sanitised: `get` takes a
  string where `put` took a `Uuid`, so the read side is the one place a caller could hand in a path. A test asserts that no
  production file outside the store spells the directory — skipping comment lines, because three of its first four findings
  were prose naming the path, not code producing it.
- **The crate has a documented run surface: `receipt::run_receipt`** (#1619). `rigorix-engine 1.15.0` publishes the receipt
  type, `verify`, `Attestation` and `refuse_foreign_execution`, so a consumer could **author** a declaration and **check** one —
  and could not **run** one. The only worked composition in this workspace is `mcp::host::build_real_engine`, four hundred lines
  of audit queue, hook runner, LLM classifier and policy wiring, and the orchestrator's own constructor takes eight
  collaborators. A host that links the crate wrote R0 by hand, verified it, and had no call to make; the harness is the first
  such host. `receipt::run_receipt(workspace, &receipt, steps, RunReceiptConfig)` now runs it, seals the attestation and returns
  it **read back through `verify_attestation`**, so a caller holds what any verifier would compute rather than a second copy.
  The three decisions a host may not delegate have no defaults: `state_dir` (a directory inside the workspace lets the agent
  rewrite the seal), `audit_key` (`None` is an unsigned run, and the store refuses rather than writing an unsealed record), and
  `permission_mode` (an enforcer that was never built is a skipped gate). It does not plan: the steps are supplied by the
  receipt, and `planning::application::SuppliedStepsPlanning` refuses every planning method with the reason, so a run that
  reaches planning fails with a sentence instead of a plan built from an empty classifier. The MCP/CLI façade still sends
  `receipt: None`, now with the paragraph that says why (an R0 behind a tool parameter is a contract change across five published
  channels, and the façade reports `receipt_digest: None` for every run it starts). The packaged-artifact check compiles the call
  from the tarball, so a release that lost the run door fails before publish.
- **The run-level budget row is consistent with its own decomposition** (#1618). `total` carried band 0 while the eight stage
  rows it bounds carried 394 s between them, against a total ceiling of 770 s that was itself 9 s below the 779 s of stage
  ceilings it bounds. Two reachable states therefore failed the run while no stage failed: every stage exactly at its ceiling
  (779 s against 770 s), and every stage moving inside its own band (up to 394 s of movements each individually classified as
  noise). `total`'s band is now **the sum of the stage bands**, so the run can only fail when the stages agree something is
  wrong, and a run-level failure names the rows that contributed — a stage over its own ceiling, or the count of rows whose
  movements accumulated. `validate-budget-derivation.sh` now recomputes the sum and refuses a total band that does not follow
  its stages (a stage row that moves the sum is caught at the total instead of silently absorbed) and a total ceiling plus band
  below the sum of the stage ceilings, which is a bound on a decomposition of itself. The guard's summary stopped printing a
  hand-maintained `12/12` that was already wrong at fifteen cases.
- **The npm verification window is measured, and the release page no longer waits on propagation** (#1613).
  `verify-published` polled 8 × 15 s — two minutes — and `rigorix-gate@1.15.0`, published correctly, was still not served at the end
  of it (release run 43872574813) while the registry served it minutes later. Because `github-release` was `needs:
  [verify-published]`, that two-minute race left the tag with six published crates and **no release page** — the state #1503 exists
  to end, produced by a clock rather than by a broken publish. The window is now 16 × 30 s = 8 min, from that observed propagation,
  and overridable (`RIGORIX_NPM_ATTEMPTS`, `RIGORIX_NPM_INTERVAL_SECONDS`) so the next measurement needs no code change. A timeout
  is now **distinguishable from a wrong artifact**: exit 75 means the registry did not serve the version, so nothing about the
  artifact was judged; exit 1 still means it was fetched and is wrong, and only that stops the page. The page is created on either
  answer, and a new `verify-propagation` job asks the same question *after* it exists — a slow registry reddens the run without
  taking the artifact's address away.
- **The recorded-digest check knows what a digest is *for*** (#1614). `v1.15.0` published correctly — six crates, the npm
  package, the release page with the wasm and its `.sha256` — and then failed verification on two prefixes at
  `CHANGELOG.md:384-386`, both quoting the before/after of the canonical-bytes constant to narrate a mutation. Neither was a pin;
  rule 4 refuses *any* abbreviation in the tag's section, which is right for an artifact digest and wrong for a number nobody
  offered as one. The refusal is now scoped by sentence: a prefix whose sentence names this release's artifact is refused, a
  prefix about a constant, a fixture or another tag is skipped **and the skip is printed with its reason**, because a silent
  skip is a hole a reader cannot see. Every full digest is still compared to the page regardless of subject — a 64-character
  number in a release section that is not the page's is still the #1509 defect. The check also gained `--pre-tag`, which asks
  the half of the rule that needs no page of `[Unreleased]` on `main` (wired into `wasi/ci/run-wasi-gates.sh`), so the failure
  mode that can only happen after publication now happens before it.
- **`docs/runbook.md` states what a red gate means for a tag** (#1612, found while cutting 1.15.0). The rule was "a release
  whose own gate is red is a release note that lies", and 1.15.0 was cut with the local gate red — because the red was an
  instrument defect already filed, while the artifact's claims were green under four independent checks. The precedence is now
  written down: a red *claim* stops the tag, a red *instrument* may be cut over when it is attributable to a filed defect and
  the artifact's own checks are green, and the release notes say which.

## [1.15.0] - 2026-11-16

### Added

- **Execution receipts and signed attestations** — `rigorix_engine::receipt::{Receipt, verify, Attestation}`,
  and `refuse_foreign_execution` beside them. A host writes R0 (a declaration: workspace identity, declared effects per step,
  a budget, and a quality claim marked with whose claim it is); the engine verifies it as a whole before the graph exists,
  executes, and signs R1 — an attestation of what it observed (`observed_effects`, `undeclared_writes`, the quality level
  with the step that established it). The receipt is a capability: one that authorises a different run is refused at R0.
  `roles` is not part of the canonical bytes (schema version 2; no published version carried version 1). The surface the
  release claims is asserted from the **packaged** crate before publish, with default features and again with `portable`,
  which is the build in which the module is absent.

### Changed

- **The approval-resume path re-sends the run's own attribution instead of `None`** (#1609). A paused run wrote an
  `ExecutionState`; the resume path then built a second audit envelope for the same `execution_id` with `author: None` and
  `repository: None` written as literals, while the run door had filled both from the tool parameters — so the audit chain
  held two envelopes that disagreed in exactly the fields answering "who did this, on what repository". The paused state now
  carries both (`ExecutionState::{repository, author}`, additive and serde-defaulted: an old state file still loads, and its
  `None` means the run recorded nothing), the hydrate path carries them into the session, `GetExecutionStateOutput` and the
  MCP `ExecutionStateInfo` surface them, and the resume arm reads them through `resume_attribution(&state)`. They are **not**
  re-derived at resume time: `git config user.email` answers "who is running this process now", which after a handoff is a
  different person from the one who triggered the run, and the envelope is evidence about the trigger.
- **A stage's ceiling is selected by that stage's own compiled count, not the run's** (#1604). The gate computed one
  regime for the run (`local-ci.sh:993-1000`) and applied its column to every stage, but the subject of a ceiling is a
  stage, and stages are exactly what differ: on 2026-11-16 the run at `0976e62f` was `warm` (19 crates, cold at 100+) while
  `lint` built all 19 of them and took 8m25s — judged against a 1m48s ceiling sampled from four runs whose `lint` built
  nothing. The run was warm; the experiment was not. Each stage now selects its column from `compiled_by_stage` (0 crates →
  the nothing-built column, 1 or more → the built-something column, unmeasured → the looser one), the results table prints
  that choice per stage (`cold(19)`, `warm(0)`, `cold(?)`), and `total` keeps the run-level regime because it is the one
  row whose subject really is the whole run. `.pi/local-ci-budget.tsv` carries `warm_compiled` and `cold_compiled` beside
  each sample, so a ceiling cannot be read without knowing the experiment it came from, and
  `validate-budget-derivation.sh` refuses a warm stage sample that compiled crates, a cold one that compiled nothing, and a
  `total` warm sample from a run at or above `COLD_CRATES`. Every existing sample cell records `unmeasured`, which is a
  fact and not a gap: those runs predate the counter that can see a compile (#1599), so the conditioning cannot be
  certified for them — the guard prints how many cells that is rather than letting a warm sample and a blind counter look
  alike. A stage that ran **no cargo at all** is a third fact and is not `unmeasured`: `docs` and `integration` log zero
  cargo invocations, built nothing and had nothing to measure, so they stay on the nothing-built column — a run measured
  them at `warm(0)` where the first version of the selector called them blind and judged them on the looser ceiling. **No ceiling was raised**: the numbers are unchanged, and the re-baseline that follows must be measured under the
  corrected conditioning.

- **`Receipt.roles` is gone, and the receipt schema is version 2** (#1586). The field sat in every receipt's canonical
  bytes, was produced by no host in this repository (`Role { … }` existed only in two test literals), read by no engine
  code, and every receipt the system could write serialised `"roles": []`. Had a host filled it, the engine would have
  signed `context_window` and `structured_output` — an integer and a boolean it cannot observe — as bare facts, while
  `quality_required` next to them carries a `source:` for exactly that reason. ADR-024 §11 assigns roles to the harness, so
  the field is removed and `RECEIPT_SCHEMA_VERSION` moves to 2: a version number denotes one artifact. No released artifact
  writes receipts (the module landed after `v1.14.3`), which is what makes the shape change free now.

- **The runner's own cargo invocations report what they built, and "did this stage invoke cargo?" is a record rather
  than a reading** (#1606). `#1599` put the counter inside the per-crate wrapper, so the four stages that call cargo
  directly — `build` compiling the portable slice for 1m26s, `lint`'s clippy, `test`'s `cargo test` fallback — reported
  nothing and were permanently `unmeasured`, judged on the looser column. The counter now lives in
  `.pi/scripts/languages/rust/cargo-count.sh`, sourced by both the wrapper and the runner (one implementation, two
  callers, no second copy of the rule to disagree), and the runner routes its builds through `run_cargo`. `cargo audit`
  compiles nothing by definition, so it reports 0 through `run_cargo_nobuild` instead of being filed as blind; `cargo fmt`,
  `cargo llvm-cov` and `cargo nextest` are excluded **by name** in `validate-cargo-diagnostics.sh`, whose subject now
  includes all six runner copies. With every invocation reporting, the text sniffer that guessed "ran no cargo" is
  deleted: each cargo step writes `cargo-step: <label>` into its own transcript, so the fact is the tool's record. The
  `unmeasured` state survives — a cargo process that dies before printing is still blind — and is seeded by a self-test.
  Measured after the change: `build` `warm(0)` and `security` `warm(0)` (both were `cold(?)`), `lint` unchanged at
  `cold(19)`, `coverage` still `cold(?)` because its `cargo llvm-cov` lives inside `coverage.sh` and cannot be counted
  from the runner — recorded rather than hidden.

### Added

- **The R0 receipt has a published schema, a golden pair and a canonical vector** (#1590). ADR-024 splits a run between a
  host that writes the declaration (R0) and the engine that verifies and signs the observation (R1); the engine's half was
  complete and the *contract* a host must satisfy was readable only as Rust. `engine/schema/receipt.schema.json` is now
  **derived from `Receipt`** (`schemars`, native-only — the `receipt` module is not in the portable slice) and compared with
  the checked-in file by a test, so a field added to the type fails the build until the artifact moves with it.
  `engine/schema/receipt.json` is a document the engine accepts, `engine/schema/refused/*.json` are one-byte variants it
  refuses (an old `schema_version`, a `workspace.kind` outside the closed vocabulary, a pinned digest that disagrees, an
  unknown step, a mismatched workspace, truncated JSON), and `engine/schema/manifest.tsv` names each fixture's door and the
  `ReceiptRefusal::kind()` it must produce — a variant, not a message. A recorded digest over the documented canonical
  ordering lets a producer in another language check its own canonicalisation without running the engine. The declaration
  also refuses an unknown member now (`#[serde(deny_unknown_fields)]`): a signed receipt that silently drops a field the
  author wrote is a declaration about something the signer believed it had said.

### Fixed

- **A compile is counted from cargo's own stream, and a masked one is no longer called cheap** (#1599). The budget's
  crate counter grepped `Compiling` out of a stage transcript, and cargo writes that to stderr — which every cargo
  invocation in `languages/rust/validate-ci.sh` discarded with `2>/dev/null`. A stage that compiled for eleven minutes
  counted zero crates, the run was judged **warm**, and the warm ceilings were applied to a cold run: the failure the two
  regime columns exist to prevent, re-entering through the instrument. The wrapper now runs cargo with
  `--message-format=json-render-diagnostics` — rustc's diagnostics still render, so a failed step still says why — and
  reports `cargo <subcommand>: N crate(s) built` from the non-fresh `compiler-artifact` messages, deduplicated by package.
  `local-ci.sh` reads that line, and a run where no step reported one is **unmeasured** and judged on the cold column,
  because calling an unmeasured run warm is how this started. A new gating guard, `validate-cargo-diagnostics.sh`, holds
  every mirrored copy to both rules.

### Changed

- **The cost workflow is an observation with two thresholds, and it attributes what it reports** (#1523). The nightly
  job claimed to be a gate while running only on a schedule, so nothing on the merge path ever read it, and a single
  number per stage could not say whether the work grew or the ceiling was stale. It is now named `💸 Cost (observation)`
  and has two thresholds, stated in the workflow file: an overage of up to 1.5 minutes **warns** — that is the measured
  run-to-run variance this repository records (0.4–1.3 min per stage) — and past it the run **fails**. Under that rule
  `conformance` 7.8/7 and `integration` 11.4/10 are warnings, and no ceiling moved. Every over-budget row now prints the
  per-job times that make it up, because a stage figure that is over says nothing about which job to look at. The
  duplicated measurement paragraph in `.github/ci-budgets.tsv` is gone.

### Fixed

- **`rigorix-server` refuses its command line instead of discarding it** (#1589). `main.rs` read no arguments, so
  `--port 3011` bound `127.0.0.1:3001` without a word and `--help` started a server. The environment variable
  (`RIGORIX_SERVER_BIND`) is the supported surface, so an unrecognised argument is now a refusal: exit 2, naming the
  argument, the address it would have used and the variable that actually sets it. `--help` prints the surface and exits 0
  without binding, and the startup log line says whether the address came from the variable or from the default. The tests
  run the binary under a watchdog, because a test whose subject is "the process does not start" must not block when it does.

### Fixed

- **A receipt is compared with the plan before anything runs** (#1588). The steps that execute come from the plan; the
  declared effects an attestation measures `undeclared_writes` against come from the receipt — and nothing compared the
  two, so a receipt naming a different step set handed the auditor a declaration about a run that did not happen, and a
  step the plan gates behind an approval could be approved under a declaration that omitted the requirement.
  `verify_against_plan` runs in R0, right after `verify` and before the graph, the plan-time gates and any state write,
  and refuses with `StepNotInPlan`, `PlanStepNotDeclared` or `ApprovalRequirementMismatch`. The comparison is positional:
  order decides which step runs first against a tree pinned for that order, so a reordering is a divergence. ADR-024
  §5a records the rule and why `expectation` has no counterpart to compare against.

- **The Action publishes the level the engine classified, and publishes nothing when there is none** (#1587). The
  `quality_level` step output was a constant on both paths: `quality_level: None` in `main.rs` and `Some("workspace")` in
  the PR comment, while the engine classified a level and logged it. `write_quality_outputs` now writes the received claim
  as received — the level and, beside it, `quality_source` (`engine` or `caller`, so a defaulted floor cannot read as an
  observation) — and writes **no key at all** when the run produced no claim: absence is absence, not an empty string and
  not a default level. The PR comment prints the received level, and says `not reported by the engine` when there is none
  instead of `unknown`.

- **The quality level is derived from a recorded outcome, not from a counter or a status** (#1585). Both producers
  fabricated the classifier's six booleans: `workspace_tests_run: input.iteration > 2` in the validation loop and
  `final_status != ExecutionStatus::Failed` in the orchestrator, with `lint_passed` the literal `false` at both — so
  `MergeReady` was unreachable and "workspace tests passed" was a statement about the loop's bookkeeping. The subject is
  now `Vec<RecordedOutcome>` (step, tool, what it ran, whether it passed), the tier is derived from the passing outcomes
  with the step ids named in the explanation, and a failing run never raises a tier. The output carries `source`
  (`Engine` only when derived from outcomes, `Caller` when there were none) and `evidence` (the deciding step ids), and
  the orchestrator returns the classification on `RunOutput.quality` instead of dropping it into a `tracing::info!`.

- **The budget table states the rule its numbers follow, and a guard checks it** (#1582). Seven of eighteen
  ceilings were not the number the header stated: six were one second tighter than `ceil(1.10 × slowest)` — what a
  truncated multiplication produces — one was a floating-point residue (`ceil(1.10 × 700)` is 771 because `700 × 1.1`
  is `770.0000000000001`), and `coverage` cold was one second *looser*, hand-edited to `warm + 1` by the pass that
  added the sixth cold run. The table now states one rule — `ceiling = floor(11 × slowest / 10)`, cold at or above
  warm — in integer arithmetic a reader can re-derive in a shell, and every cell follows it. Floor rather than ceil
  because the margin is a margin and not a target: every recorded run still fits inside the result (warmest `lint`
  99s under 108, coldest `guards` 201s under 221), and a ceiling that rounds up grows a second per derivation.
  `.pi/scripts/validate-budget-derivation.sh` recomputes every cell from `runs`/`slowest` and exits 1 on a
  one-second disagreement — including for a header that stops stating the rule and a stage row that disappears.

- **A second runner called `local-ci.sh` is gone** (#1583). Five identical copies under `.pi/scripts/ci/` scanned
  every `stage_*.sh` and answered a different question than CI does — no stage list, no guards, no budget, no
  `--self-test` — and nothing in the tree invoked them. A contributor who typed the path their memory supplied got
  `PASSED`-shaped output from a program that enforced nothing. Deleted rather than wrapped: five copies with no
  caller are maintenance that only gets cheaper to remove.

- **`local-ci`'s budget measures the regime it enforces in, and states its sample** (#1562, #1568). One ceiling per
  stage could not bound two different experiments: a warm run and a run that recompiles the workspace. The single
  column compared a warm number against a cold run and called the rebuild a regression — 36-minute runs on a stale cache
  passed every step and failed the budget. `.pi/local-ci-budget.tsv` now carries `warm_ceiling`, `warm_runs`,
  `warm_slowest` and the same three for cold, and the runner derives the regime from what it measured: it counts the
  crates each stage compiled (`compiled` is a column in the results table), prints `regime: warm|cold` on every run
  including green ones, and applies the matching ceilings. A ceiling carries its provenance into the failure message —
  `guards: 2m31s > warm ceiling 1m24s — the warm sample is 4 run(s), slowest 1m16s` — where the old message said only
  that some number was bigger than another. A run that compiles nothing is judged warm however long it takes, so
  slowness cannot earn the generous ceiling. Eight self-test cases pin the decisions, including the two runs that made
  the old column wrong (11m40s warm, 36m28s cold — both pass) and a 36-minute run that compiled nothing (fails).

- **Reading a legacy template no longer re-stamps its creation time** (#1563, read direction). The `get` fallback
  converted an engine document (`[[nodes]]`) through `engine_template_to_plan_template`, which set both timestamps to
  `Utc::now()` — so the same file reported a new `created_at` on every read, the create defect with the sign flipped:
  there the caller's clock was discarded, here the document's. `document_timestamps` reads the document's own
  `created_at`/`updated_at` — the engine's `Template` type has no such fields, so they can only come from the document —
  and stamps only a document that has none. One test reads a fixture stamped 2000-01-01 twice, two seconds apart, and
  asserts the recorded instant both times rather than that the two reads agree.

- **One create door, one rule for a template's timestamps** (#1563). The TOML path stamped `created_at`/`updated_at`
  at the moment of reading — its own comment says a plan template's timestamps describe *the host's copy, not the
  document* — while the JSON create path demanded the caller supply them. A client sending the shape the SDK documents
  (`{name, description, steps}`) was refused with `missing field 'created_at'`, and one that invented timestamps had its
  invented clock stored as the host's. `PlanTemplate::stamp_host_timestamps` is now the single owner of that rule and
  both doors call `from_create_json`, which stamps and then delegates; a supplied value is overwritten rather than
  refused, because refusing an extra field turns a harmless call into a failure. `from_json` — the read door — still
  requires both, so a stored document without them is refused rather than silently re-stamped, and the type gains no
  `#[serde(default = …)]`: a corrupt record and a fresh one must not look alike. The tool's own create input is stamped
  at the door a client actually knocks on, which is where the refusal used to happen — while parsing the arguments,
  before any handler ran.

- **A check that has not reported yet is no longer a failed check** (#1560). The rollup aggregation in
  `mr-validation.sh` sent every entry without a `conclusion`/`state`/`status` to the string `unknown`, and its final
  `else` — the arm that absorbs whatever nobody enumerated — read `unknown` as `failure`. A rollup is never fully
  populated at creation, so the first minute of every pull request read as `CI checks failed`; and because the same
  filter answered `unknown` when `gh` or `jq` failed, an unreachable GitHub was reported as the PR's code failing.
  The verdict is now a closed vocabulary — `success`, `pending`, `failure`, `undetermined`, and `empty` — with an
  unresolved entry counted and named (`2 of 4 have not reported`), an empty rollup saying the subject is empty rather
  than passing, and a failed read reported as `could not determine` with the command's own error text. Six fixtures in
  `--self-test` assert the printed verdict, in the root tree and in all five crate copies.

- **A stage reports the failures inside it, not its own last command** (#1572's run). `stage_end` recorded
  the end timestamp and returned that command's status, which is always 0 — so a run printed
  `✅ stage lint — 17 passed` next to a `FAIL validate-ci.sh (engine) — exit 1` row, and the green line was
  the one a reader watches. The stage's status is now its steps' status (`stage_has_failures` over the
  stage's own record), asserted in the self-test with a passing and a failing record: 18/18 cases in each
  of the six mirrored copies. The run-level verdict was already right — it sums the same records — which is
  exactly why the discrepancy survived: two readers of one fact, disagreeing.

- **A state directory that disappears under a running server no longer loses the record** (#1572). Every
  store in `state_persistence` created its directory in its constructor and then assumed the guarantee held
  for the life of the process — so a deployment that recreates its runtime directory per run made a
  governed run execute its steps and *then* fail with `Failed to write temp state file …: No such file or
  directory`. `save`, `save_record`, `save_graph` and `put` now re-create their own directory before
  writing, which keeps the three outcomes three (a refusal before dispatch, a completed record, or half of
  each) instead of collapsing into the third. The construction-time refusal names the resolved path and
  `RIGORIX_STATE_DIR`, because that is when an operator can still act on it.
  Reproduced before it was fixed: removing the directory after construction and saving again fails with the
  issue's exact message, and the test that pins it is the mutation — `test_save_recreates_a_directory_removed_after_construction`.
  A workspace whose own directory name begins with a dot is covered too: its state directory keeps the
  leading dot in the slug, and a slug that stripped it would have changed where every record lives —
  asserted in `receipt_verification_test.rs` rather than assumed.

- **`local-ci` reclaims a lock whose holder is gone, and names the run an interruption left behind**
  (#1567). The lock refused the next run whenever `.pi/.local-ci.lock` existed, including when the pid in
  it was dead — so an interrupted run (Ctrl-C, a closed terminal) needed a manual `rm` from a message that
  had just told the operator to "remove the lock if that pid is gone". The pid is now checked with
  `kill -0`: a dead holder is reclaimed with a line naming it, a live one still refuses.
  The next start also **names an unfinished run**: a `.run-*` directory without a `.complete` marker means
  a stage started and the run never finished, and `target/` is then in the state where the next `cargo`
  invocation fails with `extern location for <crate> does not exist` — an error about a dependency, never
  about the interruption. The note points at `cargo clean` and says why `cargo clean -p <crate>` only
  reveals the next gap. Finished runs write the marker, so the note fires only on a real interruption.
  Four new self-test cases in each of the six mirrored copies: a dead holder is reclaimed, the reclaim
  names it, an unfinished run is named, and a finished one is not — 16/16 in every tree.

### Added

- **A progress callback can be unregistered, because the handle that registers it removes it** (#1573).
  `on_progress` returned nothing and the registry was a `Vec` nothing removed from, so every caller left its
  callback behind forever — once for the TUI, and once per receipt-driven run since #1570. It now returns a
  `ProgressSubscription` whose `Drop` removes the callback, marked `#[must_use]` because discarding the handle
  is the leak itself; the orchestrator holds one for the run, so the early returns release it too.
  The registry is a `HashMap` keyed by a monotonic id (a position in a `Vec` shifts under removal, and
  `notify_progress` would then skip or repeat callbacks), `notify_progress` clones the arcs out and drops the
  lock before calling, and the subscription holds a **weak** reference so it cannot keep its executor alive.
  Three tests: a dropped subscription stops receiving progress, a callback that unsubscribes during
  notification neither deadlocks nor starves the others, and eight subscriptions dropped leave the registry
  empty — the last being the issue's own acceptance criterion, which counting notifications cannot answer
  (silence and absence look the same).

- **A settlement is sealed under the receipt it answers** (#1569). `FileSystemSettlementStore::put` wrote
  unconditionally, so a second `open` for the same execution under a different receipt replaced the effects
  and the terminal state the first run left — the record changing the story of what the run was admitted
  under. The write now reads first and refuses a different `receipt_digest` with
  `StateError::SettlementSealedChanged`, naming both digests; a record that cannot be parsed is
  `CorruptedState` rather than an invitation to overwrite it.
  What is compared is the receipt digest, not the file: a settlement accrues effects and a terminal over its
  life, so byte equality would refuse the close that makes the record useful. The guard is at both layers —
  `SettlementService::open` refuses before constructing anything, so a different store cannot skip the check,
  and the adapter refuses before replacing anything, so a file written by something else cannot replace a
  seal. Each layer has its own test, because the use case's guard alone stays green with the adapter's
  removed: measured, and it is why the second test exists.

- **The attestation records what the run wrote, and the surface hosts use can see it** (#1570, ADR-024 §4).
  `observed_effects` is no longer an empty list: the engine snapshots the run's changed paths before and
  after execution, digests the bytes of each at seal time, and records them on the attestation.
  Per-step attribution uses the executor's own progress transitions — a step's window is the interval
  between its `Running` and terminal states — and is **exact only where that window intersects no other
  step's**. On a `depends_on` frontier the windows overlap, so each step carries the union and its
  `expectation_detail` names the steps it shared with: a per-step set that silently includes another
  step's writes is a false accusation, and one that omits them is a false exoneration.
  `undeclared_writes` names — once, at the run level — every path the run changed that no step declared,
  which is the finding a frontier can make without knowing which step wrote it. Content digests are read
  without following a symlinked component, and an empty digest means "could not be read at seal time",
  never "the digest of empty bytes".
  `ExecutionResult.attestation_digest` crosses to MCP, so a client can tell a sealed run from an
  unsealed one: the record lives in a directory the client does not read, and without the field a
  sealed run and an unsealed one were the same response. The five tool names are unchanged.

- **The receipt itself is sealed, so the envelope's digest names bytes that exist** (#1570, ADR-024 §6 rule 2).
  `run_from_template` verified the declaration in memory and carried only its digest, so "the run was
  admitted under this declaration" was a claim about a document nobody had kept. `FileReceiptStore` now
  seals `<state dir>/receipts/<execution_id>.json` at R0 — after `verify`, before any gate, any state
  write and any graph — and the file is the receipt's **canonical bytes**, so a reader recovers the
  value rather than a re-serialisation that happens to parse.
  R0 reads the file back and compares it against the value it verified: a store that cannot return its
  own seal fails the run, because a digest naming bytes that do not exist is the state the rule exists
  to end. The store reads before it writes, as the attestation store does — the same canonical body is
  already sealed and nothing is written, a different one is `SealedDigestChanged` **before anything
  runs**, and a state directory that resolves inside the workspace is refused before a directory is
  created. That last one changes a P3 test's subject on purpose: a store that cannot seal is now a
  refusal of the run rather than a withheld record.
  ADR-024 §6 rule 2 moves from a rule to what the code does, and names the one part it does not: the
  fixture digests are not written separately because they are a field of the receipt
  (`fixture_digests`), so sealing the document seals them.

- **A seal is authoritative: re-sealing an execution with a different digest is refused** (#1527, P4).
  `FileAttestationStore::put` reads the record already on disk and verifies it with the deployment's
  key before replacing anything, so the digest it compares is the one the record actually has rather
  than a name or a timestamp. The same canonical body is accepted as **already sealed** and nothing is
  written — the same observation twice is one fact, not two records. A different body is
  `ReceiptRefusal::SealedDigestChanged`, naming the execution and both digests, and the original seal
  is left untouched. The variant has exactly one construction site — the store — so the reachability
  scan that refused it in #1548 now keeps it honest in the other direction.
  `AttestationStoreError::Refused(ReceiptRefusal)` replaces P3's copied rule, so the store's rules are
  stated once, in the vocabulary a caller already branches on. ADR-024 §6 rule 3's "not implemented"
  sentence is corrected in this commit, which is the commit that gives it a subject; rule 2 (the sealed
  *receipt* in the state directory) remains a rule, so this is item 3 and not all of §6.

- **The attestation is sealed beside the repository, and the envelope references its digest** (#1527, P3).
  A receipt-driven run now writes `<state dir>/attestations/<execution_id>.json` through
  `FileAttestationStore`, and `RunOutput::attestation_digest` plus the audit envelope carry that
  record's **digest** — never a copy, so there is one sealed record and no second trail. `<state dir>`
  is `default_state_dir`'s answer: `RIGORIX_STATE_DIR`, or a sibling of the repository, outside every
  workspace. The store refuses three things before writing a byte: a state directory that **resolves**
  inside the workspace (ADR-024 §6 rule 1, and the first production site for
  `StateDirInsideWorkspace`), an **unsigned** attestation — the module's only reader requires a
  signature, and signing is never simulated — and a write that failed, naming the stage (`create`,
  `write`, `rename`) instead of saying "persistence failed".
  This corrects a module doc that claimed the opposite: `receipt/infrastructure/mod.rs` said the
  attestation would live "beside the audit envelope, in the same repository", which is inside the tree
  the agent's write tools are contained to. The envelope store is also ADR-016's `local_unanchored`
  regime by design; a signed observation of what a run did has a different home, and the correction
  ships in the commit that writes the first record.
  A receipt must also name **this** execution (`refuse_foreign_execution`): a receipt for another run
  is refused before its workspace is resolved, because an attestation built from it would file this
  run's observations under that run's id. It is a separate function rather than a third argument to
  `verify`, so a test can hand it a different id and watch the refusal.
  Four cases in `receipt_gate.rs`: the record verifies with the key and its digest is the one the run
  reports; nothing is written without a key and no digest is claimed; a state directory inside the
  workspace is refused on resolved paths (removing the check turns the case red); and a receipt for
  another execution is refused with nothing dispatched.

- **A run declares its receipt, and the declaration is verified before the graph exists** (#1527, P2).
  `RunFromTemplateInput` gained `receipt: Option<Receipt>`, and `run_from_template` verifies it as R0 —
  before the identity gate, the sequence-policy pipeline, any state write and
  `build_graph_from_steps`. A refusal is `OrchestratorError::ReceiptRefused { kinds, detail }`,
  carrying every refusal rather than the first, and it means nothing ran: the gates were never
  consulted, no graph was built, no node started, no envelope was written. The identity a receipt is
  compared against is the engine's own — `git rev-parse HEAD^{tree}` in the repository the caller
  named (`receipt::workspace_identity`) — never a string the receipt carries, and an identity that
  cannot be computed is `WorkspaceIdentityUnavailable`, a refusal of the run rather than of the
  document.
  The verified digest reaches three places and no fourth: `RunOutput::receipt_digest`, the MCP
  `ExecutionResult::receipt_digest` (a **field**, because the five `EXECUTION_TOOL_NAMES` are a
  cross-repository contract — now asserted literally in `frozen_surface` so an added name fails a
  test rather than a client), and the audit envelope's `receipt_digest` reference from P1.
  Three cases in `orchestrator_impl/tests/receipt_gate.rs`, and the ordering is what they assert:
  a refused receipt means the executor was never called and the policy gates were never consulted,
  paired with a control that runs (one executor call, the gates consulted in order, the digest on the
  envelope). Moving `verify` after `build_graph` turns the refusal case red on the gate assertion —
  the executor counter alone would have stayed at zero, which is why the gate count is the assertion.
  The receipt's steps are **not** yet the plan: R0 proves the declaration was admissible, and
  deriving the runbook from it is a later change.

- **The audit envelope's receipt and attestation references are reachable, not hardcoded** (#1527, P1).
  `receipt_digest` and `attestation_digest` were appended to `AuditEnvelope` in #1528 and set to `None`
  in every build path, so no envelope could name the declaration it was admitted under. They are now
  fields on `BuildEnvelopeInput` and the factory copies them, which is the wiring P2 needs; the live
  path still supplies `None`, so every envelope written today keeps byte-identical canonical bytes —
  an absent `Option` is omitted from the canonical form entirely. Two tests own the claim rather than
  illustrating it: `canonical_bytes_without_a_receipt_match_the_recorded_vector` compares the digest of
  the canonical bytes against a **recorded constant** (reordering one field in `AuditEnvelope` changed
  that constant and failed the test, which is what the test is for — a value derived from the
  function under test passes for any field order), and
  `a_supplied_receipt_digest_is_inside_the_signed_bytes` asserts both references appear in the HMAC'd
  bytes and that changing one character of the receipt reference breaks verification.

- **A fenced block is a quotation or a result, not an unproven claim** (#1558). The check added in
  #1549 refused every fenced block that did not begin with the invocation that printed it, which read
  a quoted issue template, spec section or ADR excerpt as a false claim — and because
  `mr-validation.sh` treats a refusal as a failed step, it stopped merges on bodies that asserted
  nothing. The rule is now about the block's content: a **result** (first line the invocation) is one
  claim and its contents are not re-scanned, so a record can still show the check refusing something;
  a **quotation** asserts nothing, but its contents are judged by the same rule as prose, so
  `merged at deadbeef` cannot be laundered through a fence; and a quotation with no claim inside is
  skipped, with the skip printed (`1 block(s) skipped: no invocation on the first line and no claim
  inside`), because a silent skip is a hole a reader cannot see. The bite is unchanged: a delivered
  record that carried three unnamed counts still exits 1 with all three named.

- **A delivery record is now checkable, and the check distinguishes three states of a sha** (#1549).
  `bash .pi/scripts/validate-delivery-record.sh <path>` (also `-` for stdin, `--pr <n>`, `--comment <url>`)
  refuses a record whose numbers do not resolve. A sha in a claim position — "merged at", "landed as",
  "on main at", "green at", "→", "(commit|sha|squash) <hex>", or a status word followed by one — must be a
  commit, and the three ways it can fail are three messages: `never pushed` when the object database has
  no such commit, `off-branch` naming the branch that contains it and the squash `main` carries, and
  `on main` when it resolves. Tokens outside a claim position are not assertions, so a digest prefix, a
  fixture id or a RUSTSEC number passes; an all-digit token in a claim position is refused as "not a sha",
  because a run id is written the same way. A count (`126/0`, `18/18`, "45 cases") and a guard verdict are
  held to the same rule as a sha: they must name the producer that printed them, on their own line or the
  line above, which is the half a sha check would have missed — one guard's internal `17/17` was reported
  as the suite's result for exactly that reason. A text with no claims at all is exit 1, not a pass.
  `--self-test` proves six cases in a temporary repository (branch sha, absent sha, prose digest, bare
  count, count with a producer, no claims) plus two usage refusals, so the proof does not depend on this
  repository's history. Registered advisory with `run_here=no` — its subject is a record, which a build
  does not have — and called from `mr-validation.sh`, which is where a record exists.

- **The two graph properties #1526 did not prove are now measured, not asserted** (#1537). A diamond
  (`a` → `b`, `c` → `d`) executed under a concurrency cap of two has **intersecting** intervals for
  `b` and `c`, taken from the `node_started`/`node_completed` events the executor already publishes;
  the same four steps as a chain do not intersect, and that control is a test that runs — an
  assertion that also passes on a chain certifies nothing. Deleting the dependency edges and letting
  the run go sequential makes the first assertion fail with the two intervals named, which is the
  mutation it was shown to catch. A join carrying `requires_approval` has **no** interval while the
  run is paused and one after `approve_node` + `resume_execution`: the assertion is the absence of a
  dispatch rather than a session state, because a session can read `Paused` after the node was
  spawned. The seam is the event stream, not a fake `Tool` — the executor does not consult
  `ToolRegistryService` (`service_impl/tools.rs:187-211` dispatches over a fixed `match tool_name`
  with `unknown_tool` as its fallback), so a double registered through the registry would record
  nothing. No production file changed.

- **`local-ci` says what it costs, and refuses to run twice in one tree.** A run now prints every
  step's duration, times each stage, and ends with a table of stage, steps, pass, fail, duration and
  share of the run — so a four-minute stage is attributed instead of discovered. A four-minute
  `cargo llvm-cov` is presented as a four-minute second build graph rather than as "coverage". Stages
  that share no state (lint, docs, security, guards) run concurrently under `--jobs` (default: the
  smaller of 4 and the core count); `--jobs 1` is the serial order this runner had before, and the
  comment in the script records why `build` is deliberately *not* in the concurrent wave — it was
  measured there first and four cargo invocations contending on one `target/` lock took 43m53s.
  `.pi/local-ci-budget.tsv` holds a measured warm number and a ceiling per stage (125 % of the larger
  of that run and the cold run measured the same day); the run fails naming the stage, its time and
  its ceiling. A run also takes a lock (`mkdir` + pid, portable to macOS) and a second concurrent run
  in the same tree is refused with the holding pid, because two runs share `target/` and
  `target/llvm-cov-target/` and a test binary replaced mid-run fails with no test name. A failing
  step now says *how* it failed — `killed by SIGKILL (exit 137)` rather than `exit: 137` — and the
  runner's own self-test (`local-ci.sh --self-test`, run inside the guards stage) proves the lock
  refusal, the release, the status pass-through and the signal names against fixtures in a temporary
  tree (#1551, #1552). The table now names **two** totals, because a run has two costs: `stage time`
  is the work done and is what the shares are of, `wall clock` is what the contributor waited, and
  the difference is printed as the overlap when stages ran in a wave. `.pi/local-ci-budget.tsv` gained
  the row that actually bounds the loop: `total`, its ceiling derived from six warm full runs (a
  single run cannot set it — coverage varies 3m29–4m56, 41–57 % of the total) and enforced like the
  rest. Removing `build` from the wave schedule was a real bug this work introduced and then caught:
  the run reported **111** checks instead of 126 and passed, because the summary only described the
  stages that had written a result. A stage that was scheduled and wrote nothing is now a failure
  naming it, and the self-test seeds that fixture (#1551).

- **Two `receipt` refusals that could never be produced are gone or given a subject.** `ReceiptRefusal`
  declared twelve variants; ten were reachable. `SealedDigestChanged` was ADR-024 §6's re-seal rule
  with no seal record to compare against — a verdict a caller could branch on and never receive — so
  it is removed and the rule is recorded in the ADR as not implemented. `UnsupportedWorkspaceKind`
  was pre-empted by serde: the closed `WorkspaceKind` derives `Deserialize`, so an unknown kind failed
  as `unknown variant ..., expected commit_tree` — serde's sentence, in serde's words, from a
  vocabulary that says unknown = refuse. It now has a door, `WorkspaceKind::from_name` /
  `Workspace::from_name`, and `Receipt::from_document` runs it over the raw field before the typed
  parse, so a document with `kind: repository_tree` is told the kind it named and the kinds this
  engine implements. A document that is not readable JSON is `MalformedDocument`, carrying the
  parser's message, so a caller reads one vocabulary instead of one vocabulary plus serde's. A test
  scans the enum's own arms and fails on any variant with no construction site outside
  `domain/refusal.rs` (#1548).

- **`local-ci` runs the gating guard set, and refuses to disagree with the pipeline about whether a
  gate exists.** The local runner executed fmt, clippy, builds, tests, doctests, `cargo audit` and the
  security validator — and none of the eighteen scripts `.pi/guards.tsv` marks `gating` with
  `run_here=yes`. So `0 failed` locally and a red `🔒 Audit` job were both true at once, and that
  happened on five commits in two sessions while the report said "all gating guards passed". A new
  `guards` stage (Stage 4c) runs `validate-guards.sh`, its self-test and `--coverage`; the stage is
  not behind a flag, because an opt-in gate is a default of "ignore". `validate-guards.sh --coverage`
  reads the registry and the runner and fails naming any gating row no local run executes — matching
  whole paths, so `engine/.pi/scripts/validate-adr-references.sh` cannot be covered by a root script
  of the same name — and its own self-test builds a fixture registry and a fixture runner to prove
  the check bites, with a control fixture that must pass. Every gating guard is now reported with its
  name and verdict (`✅ [sink-register] …`), and a failing stage's one-line summary quotes the failure
  rather than the tail of the log, which used to end in the last guard that passed (#1546).

- **A check that public text names only published repositories.** `.pi/scripts/validate-public-references.sh`
  reads every repository-shaped token in governed text (`.md`, `.tsv`, `.yml`, `.yaml`, workflows
  included) and requires it in `.pi/public-repositories.tsv`, where each name carries its kind and
  the command that showed it is public. A private repository fails **by absence**, which is why the
  rule can live in a public repository at all — a denylist would write the private names down. Each
  `repository` row stores the `gh repo view`/`gh repo list` result rather than the claim, so a name
  that stops being public is one row and a failing build, not a memory (#1513).

### Security

- **A non-advisory `cargo audit` failure printed nothing.** The security validator built its failure
  detail with `DETAIL=$(… | grep … | head | sed)` under `set -euo pipefail`: when the audit fails for
  a reason that matches none of those patterns — a fetch failure, a registry outage, a lockfile
  error — `grep` exits 1, the assignment ends the script, and `fail` never prints. Exit 1, no
  message, no summary, the log stopping at the section header. The pipeline now carries `|| true`
  with the reason, its header states the policy it implements instead of "findings WARN and do not
  fail the build", and `--self-test` reproduces the silent abort with a stub `cargo` and asserts
  that a `FAIL` line and the remedy are printed (#1531, following #1522/#1530).

- **`rustix` 1.1.4 → 1.1.6 (RUSTSEC-2026-0486).** `cargo audit --deny warnings` — the policy
  `hardening.yml` enforces — failed at the tip on an "unsound" advisory: `xattr` functions marked
  unwritten bytes as initialized when given a zero-length buffer. Fixed in 1.1.6, so this is a
  lockfile bump, not a suppression. The local security validator used to downgrade *the same
  finding* to a warning, so `.ci/local-ci.sh` was green on a tree the pipeline called unsafe; it
  now runs `cargo audit --deny warnings` too, names the crate and the advisory id, and fails
  (#1522).

### Added

- **One settlement per execution, and an ambiguity that survives a restart.** `effect-commitment`
  answered "was this effect committed?" per dispatch but not "how did this run end?", so a crashed
  run left settled records and no statement about the run they belong to — and a second run could
  start over an effect whose fate is unknown. `ExecutionSettlement` is the aggregate that references
  record ids (the records stay the per-effect truth), opened **before** the first dispatch and
  written on every effect, so a crash has something to reopen into. A reopened store reads a record
  with no terminal as `Ambiguous`, not as "still running", and `refuse_resume` refuses a second run
  for the same receipt naming the ambiguous record ids. The settlement is a durable record in
  `state_persistence` — atomic temp-plus-rename, in the state directory ADR-024 §6 keeps outside the
  workspace — not a field on the effect ledger, whose only local adapter is a `HashMap` that a crash
  erases. The audit envelope gained the additive references (`settlement_id`, `settlement_digest`,
  `receipt_digest`, `attestation_digest`) that old envelopes verify without. The crash case is
  modelled by re-opening the store, because `rigorix-engine` is a library with no `[[bin]]` to kill
  (#1528).

- **An execution receipt the engine can check, and an attestation it can sign.** A host that submits
  an execution declares what it expects; until now the engine had nothing to compare that against
  and nothing it could sign, so "the execution did what was asked" was a claim made by the side that
  asked. `receipt::domain::Receipt` is the declaration — steps with their dependencies, declared
  effect paths and content digests, expectations, `workspace { kind, value }`, a sandbox whose
  `none` regime is deliberately unrepresentable, roles and a declared-only budget — pinned by a
  digest over one canonical form. `verify` returns a `VerifiedReceipt` or every refusal it met
  (`SchemaVersion`, `DigestMismatch`, `WorkspaceMismatch`, `UnknownStep`, `DependencyCycle`,
  `SandboxMissing`, `SecretInParameters`, `UndeclaredWrite`, `ContentDigestMismatch`), and a
  credential in a parameter is refused at construction, quoting the path and never the value.
  `Attestation` is the observation and has no `Default`, no public constructor and no `Deserialize`
  — the only path from bytes to a value is `verify_attestation`, which checks the HMAC first; a
  quality level is recorded as `source: Engine { step_id }` only when a step in that execution
  established it above the caller's claim, and otherwise stays `source: Caller` with no field
  reading as passed. The durable store also moves **out of the workspace**
  (`<repo>/../.execution-state/<repo>`, `RIGORIX_STATE_DIR` overrides), because the agent's write
  tools are contained to `workspace_root` and a seal the agent can rewrite is not a seal; existing
  `.rigorix/state` content is not migrated, and the rule compares resolved paths so a `sub/../`
  spelling does not escape it (#1527).

- **One template document schema, with a version.** The word "template" named two artifacts with two
  parsers: `[[nodes]]` in the engine's registry (with `depends_on`) and `[[steps]]` in the demo
  documents (`tool` + `[steps.parameters]`), bridged by a converter in the host crate. Neither
  carried a version, so a field added to one was ignored by the other through `serde(default)` — a
  drift that read as compatibility. `templates/application/template_document.rs` now owns the one
  schema: both spellings parse into one `Template` (`[[steps]]` is the linear case), an invocation is
  exactly one of a typed `action` or a `tool` call, and `schema_version` is required, first in the
  canonical bytes, with an unknown value refused as `UnsupportedSchemaVersion` naming the supported
  set. A `[[steps]]` document without a version *is* v1 — the exemption is by dialect and recorded,
  not a per-field default — so the demo documents parse unmodified. The host-side converter is
  deleted; the MCP converter now calls the engine parser, and a test asserts no file outside
  `engine/src/templates/` deserializes a template document with `toml::from_str` (#1529).

- **A caller-supplied plan can carry a dependency graph.** `OrchestratorService::run_from_template`
  executed plans whose steps could not depend on one another: `build_graph_from_steps` chained them
  in list order, so every branching plan was flattened into a line and a host could not express a
  concurrency frontier or the difference between "b failed, d was never attempted" and "d failed
  after c". `TemplateStepDef` gains `depends_on` (names other steps, `serde(default)`), and
  `orchestrator::domain::step_graph` resolves names to the ids the graph allocates, refusing the
  four ways a dependency set can be wrong — unknown name, self-edge, duplicate step name, cycle —
  each with its own variant and a message naming the offending step. A plan that declares no
  dependency keeps the frozen sequential contract byte-for-byte, which is pinned by an edge-set
  comparison and by the untouched chaining test (#1526).

- **The ADR guard reads both registers.** ADR numbering is tree-local, so
  `wasm/.pi/architecture/decisions/` is a different set carrying the same numbers — and nothing read
  it. Measured there: four citations that led nowhere (an `ADR-016` that set does not contain, a
  crate-relative `@canonical` path that resolves from no root the guard knows, and two labels naming
  nothing in their target). All are fixed, thirteen crate-relative `@canonical` markers now resolve
  from the repository root, and `validate-adr-references.sh` checks both registers by default — each
  with its own labels file, because an engine record must not license a wasm label (#1520).
  `--adr-dir` still means exactly one, and the exit code is preserved per register so a malformed
  register cannot read as a violation.

- **The specification's closed vocabularies are compared with their owners in code.** Nothing checked
  the third direction: `GateId::as_str` and `RefusalKind::as_str` are exhaustive and serde-equal by
  compile error inside the code, but a sixteenth kind could compile, serialize and be accepted by
  every verifier while a reader of the specification saw fifteen. `engine/.pi/scripts/validate-spec-vocabulary.sh`
  compares the §L gate identifiers and the RS-111 wire words against those two accessors, in both
  directions, naming the word; a code-only kind reports *"a new kind needs a specification version
  that names it (RS-108), not a table row"*. Six seeds, and the guard is registered gating. The eight
  `EvidenceKind` variants are **not** compared: RS-108 names the vocabulary but the restructured
  specification no longer enumerates it — reported, not invented (#1512).

### Fixed

- **Four coverage artifacts were tracked, because a `.gitignore` line was not a pattern.**
  `.gitignore:96` read `profraw  # coverage artifacts (cargo-llvm-cov)`. `.gitignore` has no inline
  comments, so that line matched a file literally named `profraw  # coverage artifacts
  (cargo-llvm-cov)` and ignored nothing — four `.profraw` files were committed through three pull
  requests before anyone noticed. The pattern is `*.profraw` / `*.profdata` now, the artifacts are
  removed from the index, and `.pi/scripts/validate-repo-hygiene.sh` (gating) fails on an inline
  comment in `.gitignore` or on any tracked file that an ignore pattern matches — a pattern that
  silently matches nothing is the same defect class as a guard that silently reads nothing.

- **A shell script is governed public text.** The public-reference guard governed `.md`, `.tsv`,
  `.yml` and `.yaml`, and excluded "source code" — which left `.sh` classified by neither, and the
  flagship demo's entry point (`demo/anchor-e2e/run.sh`) named the private repository in a `mktemp`
  prefix two lines above the neutral form it already used for the seed body, and again in the
  anchor binary's path. A shell script is a runbook: a person reads it and pastes it. The temp
  prefixes are neutral now and the binary is configured (`ENT_BIN`, else the single executable
  `cargo build` produced) rather than spelled, because its name belongs to a repository this tree
  may not name. The guard's own fixtures use a placeholder, never a real name, and the guard does
  not read itself — a plant must stay unregistered — with the exclusion stated and seeded (#1524).

- **A documentation change now runs the documentation guard.** `.github/ci-affected.tsv` sent
  `docs/**` to the `docs` job, which runs three per-crate validators and **not**
  `.pi/scripts/validate-docs.sh` — a gating guard, and gating guards run only in `Audit`. A pull
  request that rewrote seven specification documents therefore reported success without running the
  validator whose subject is documentation (#1514). The map's rows now carry `audit` wherever a
  `run_here=yes` guard reads their contents, and the class is checkable rather than remembered:
  `.pi/guard-subjects.tsv` says what each of the sixteen guards reads, and
  `.github/scripts/check_affected_map.sh` fails when a guard's subject does not reach `audit`, when
  a declared glob matches no tracked path, and when a guard that runs here declares nothing
  (rules 5 with seeds S6/S7). The cost is stated rather than hidden: `Audit` is now selected by
  more changes, because a guard that does not run is not a gate.

### Changed

- **The SDK-schema conformance stage no longer needs a credential.** `rigorix-sdk` is public, so the
  job clones it with the workflow's own `contents: read` instead of `secrets.RIGORIX_SDK_TOKEN`.
  Two consequences: one fewer long-lived PAT, and the stage can now run on a **fork PR**, where a
  secret does not exist and the job previously read as an infrastructure error. `RIGORIX_SDK_SCHEMAS`
  and `--manifest-path rigorix-sdk/rust/…` are unchanged — they are the SDK's documented names
  (`rust/RELEASING.md` §3). The `rigorix-sdk/**` row in `ci-affected.tsv` is deleted: no diff in
  this repository can contain that path, so it could never select a job.
- **The anchor E2E names its repository from a variable.** `.github/workflows/anchor-e2e.yml`
  reached the private enterprise repository through a literal owner/name and a PAT in the clone URL;
  it now reads `vars.ENTERPRISE_REPOSITORY` and clones to `$RUNNER_TEMP/enterprise`, with a comment
  that names the symptom when the variable is unset. The job still runs only on `workflow_dispatch`
  and the weekly schedule, and still skips cleanly. The private repository's name and the two
  proposed crates that carried it as a prefix are rewritten to public-safe wording in 33 files.

## [1.14.3] - 2026-11-09


### Security

- **`.rigorix/` protection is decided on the resolved path (#1493).** The write path was
  checked as a *string* (`.rigorix` as a path segment) and then resolved through the
  filesystem, so `ln -s .rigorix tmp` followed by a write to `tmp/hooks.toml` installed a
  `PreToolUse` hook that the next host start runs with the engine's privileges. Protection now
  applies to the effective path, and absolute writes are resolved by walking every component
  from a trusted base with `O_NOFOLLOW`. Sibling control files (`sequence-policy.toml`,
  `approvals.json`, `effect-commitment.toml`) are covered by the same rule.
- **The dispatcher's `file_append`, `file_patch` and `edit_file` steps mutate through the
  validated handle (#1494).** They were raw path writes: append wrote *through* a symlink
  leaf, and `fs::write` truncated in place so a concurrent reader could see a partial file.
- **The dispatcher's `git` steps no longer inherit the engine environment (#1494).** Five
  `git` spawns inherited `RIGORIX_HMAC_KEY` — the key that signs the audit envelopes meant to
  constrain them — and resolved `git` through the inherited `PATH`. They now use a fixed
  program resolved in the engine's `PATH`, argv rather than a string, and the standard child
  environment allowlist. **This can break a deployment** whose git operations authenticate
  through an ssh-agent or a `GIT_*` variable: those are no longer visible to the child.
- **`git_read` is a read that cannot write, and `-c` is judged by its position (#1500, #1501,
  #1502).** The allowlist answered "can this execute?" and not "can this write?": measured on
  2.50.1, `git symbolic-ref HEAD refs/heads/extra` moved HEAD, `git tag -d v1` deleted the tag,
  `git branch newb` created one, and `git log --output=<path>` wrote a file anywhere the engine's
  uid can write — all through a step whose name is `git_read`. Write flags are now refused by
  name (`--output`, `--ext-diff`, `-d`/`-D`, `--set-upstream-to`, …), short write flags are
  refused only for the ref subcommands that write (`-c`, `-C`, `-m` are read flags for `log`,
  `diff` and `grep`), and `branch`/`tag` must name their read form (`--list`, `--contains`, …).
  `-c` before the subcommand is the config form and is refused; after it, it is the
  subcommand's own flag — the previous scan refused `git grep -c` and told the author they had
  tried to set a config value. **Breaking:** a `git_read` step using `--output`, a ref-deleting
  flag, a bare `branch <name>`, or `branch`/`tag` without a read selector is now refused.
- **The record says what contains a repository-named program (#1500, #1502).** It named "an
  alias in `.git/config`", which reads as *"only if the step names an alias"*; the measured
  trigger is an ordinary read subcommand — `git config core.fsmonitor <script>` then
  `git status`, `git config diff.external <script>` then `git diff` — both executed. The row and
  ADR-023 §6.4 now name the class with the measured commands.
- **`git_read` can no longer name a program, and every step that can execute now needs a
  declared boundary (#1498).** `git -c alias.pwn='!touch /tmp/x' pwn` created the file: git's
  argv can name a program, a `!`-prefixed alias runs through a shell, and the step was exempt
  from the `RIGORIX_SANDBOX` requirement that `run_command` has had since #1487. `git_read` now
  accepts only read subcommands and refuses `-c`/`--config`/`--config-env`, `--exec-path`,
  `--upload-pack`, `--receive-pack`, `--paginate`, `--open-files-in-pager`, `--git-dir`,
  `--work-tree` and `ext::` by name. The declaration gate now covers every kind that can spawn
  (`run_command`, `git_read`, `git_stage`, `git_commit`), keyed on the capability rather than
  the step's name. **Breaking:** a deployment that runs git steps without `RIGORIX_SANDBOX` set
  will have those steps refused. A git alias or hook defined in the repository is still code
  the agent can write; the declared isolation is the boundary for that, and the register row
  says so.
- **`.rigorix` writes are refused for a relative path judged against the process directory
  (#1493).** `is_within_workspace` canonicalized a relative path against the process's working
  directory instead of the workspace root it is relative to.

### Changed (breaking)

- **`run_command` steps require `RIGORIX_SANDBOX`.** The step dispatcher that runs a plan's
  `run_command` node is a shell by design, so the boundary was never the allowlist — it is
  the deployment's declared isolation, and until #1487 that declaration was required of the
  tool (#1478) and never of the path every plan actually uses. A step with no declaration
  (or `none`) now fails with the failure type `sandbox_undeclared` before anything is
  spawned; the hosts print the remedy once at startup. The declared regime is recorded in
  the audit envelope's metadata. Set `RIGORIX_SANDBOX=container` (or `vm`) in any deployment
  that runs `run_command` steps.
- **An unrecognized `RIGORIX_PERMISSION_MODE` is a startup error.** `read-only`, `readOnly`
  and typos used to be absorbed by `_ => PermissionMode::WorkspaceWrite` — a near-miss
  became a permission grant. Accepted values are `read_only`, `workspace_write`,
  `danger_full_access` (`dangerous_full_access` also accepted).
- **A host that cannot build its permission enforcer fails to start** instead of warning
  and continuing with mode gating skipped.

### Added

- **The WASI artifact is published as a release asset (#1503).** `package-wasi` has existed in
  `release.yml` since #1465 and had never executed: `v1.14.2` carries no assets at all, so
  every consumer of `rigorix_gate_wasi.wasm` had to build it from a commit. The tag carrying
  this section is the first to execute the job. Every step of it was verified locally before
  that tag was cut — build through `wasi/ci/build.sh`, import record, size ceiling,
  builder-path scan, both conformance modes (5/5 vectors through `node:wasi`), and the digest
  — and `verify-release-asset` reads the page back afterwards, so the claim is checked rather
  than announced.
- **`wasi/ci/check-release-asset.sh` — the release page, read back (#1503).** Claim 12 in
  `wasi/ci/run-wasi-gates.sh`: download the two assets the page advertises, check the digest
  file against the module, and compare the published digest with the artifact the release run
  built. It exists because `check-release-wiring.sh` reads *YAML* and was green for two
  releases while the page carried nothing — a job read from a workflow is not a job that runs.
  `run-wasi-gates.sh --release <tag>` asks it; without the flag the claim is named as not
  applicable rather than counted as a pass.
- **`verify-release-asset`** in `release.yml` runs it on every tag with `if: always()`, so
  "crates published, page missing" is a red run that names the state instead of a silence.
- **The release page states the digest** in its notes, not only in a sibling `.sha256` file.

### Changed

- **The WASI artifact's digest changes with this release, and the page states which one it is.**
  `v1.14.3` (`c8d162e1`) carries:
  `ab77bb821bcff564dd2302a43cf3a73930cfd5ec94925b78328770a8023b7928` — 1,899,431 bytes, built by
  `package-wasi` on `ubuntu-latest`. That is the number a download produces, and the number to
  quote: the build is reproducible **per platform and toolchain**, not in the abstract (the same
  tag rebuilt on macOS with the same rustc pin is a different file). A downstream vendor pinned
  to the previous release's digest must re-vendor against this one. `wasi/ci/check-recorded-digest.sh`
  compares the digests these docs record with the page, so this sentence cannot drift again
  (#1509).

## [1.14.2] - 2026-11-07

### Added

- **ADR-023 — the sink boundary (#1496).** Twenty-two ADRs described how the engine decides
  things; none described where it stops deciding and the operating system starts. ADR-023
  records the mitigation kinds and what each actually guarantees, why filtering is never
  recorded as isolation, that a register row is written about a *call site* rather than a
  module, and the three residuals this design accepts with reasons (the `sh -c` grain in the
  dispatcher, path-versus-inode for spawned programs, and the trusted base). ADR-006 gains an
  amendment extending the handle rule to caller-supplied trees; ADR-017 gains an amendment that
  keeps its default caveat verbatim and adds the dispatcher's new fail-closed default.
- **Every production sink names its register row (#1494).** `// sink: <id>` on or above each
  boundary crossing, enforced by guard rule 5: a call site with no claim fails, and an anchor
  naming another module's row fails. 94 sites.
- **`rigorix-server` joins the train and is published for the first time.** The OSS reference execution host — `POST /rpc` over the frozen `rigorix.*` catalog, plus SSE, with the same host composition the stdio MCP binary uses — was written and tested (63 tests) but carried `publish = false`, so the only way to run a host was to build it from a checkout. A host that nobody can install is a claim nobody can point a client at, and every language SDK's protocol client needs one. Its first published version is `1.14.2`, the same number as the train it now rides: `rigorix-actions` set that precedent when it joined at 1.11.0.


## [1.14.1] - 2026-11-07

### Fixed

- **The refusal kind on the wire was `Debug` lowercased, so every multi-word kind shipped run together.** `capacity_exceeded` arrived as `capacityexceeded`, `precondition_failed` as `preconditionfailed`, and a host matching the documented snake_case word matched nothing — failing open, because an unrecognised kind is either ignored or read as unknown. It also contradicted the field beside it: `detail.kind` said `capacity` (serde, correct) while `kind` said `capacityexceeded` for the same refusal (#1464).
- Found by replaying `vec-0002` through the **published** npm tarball rather than the tree — the crate's own tests asserted the enum and never the string, and no test read the wire word. `RefusalKind::as_str` is now the one exhaustive owner of the word (a sixteenth kind cannot be added without deciding it), the DTO calls it, and a frozen table asserts all fifteen against both the wire and serde.


## [1.14.0] - 2026-11-07

### Added

- **The crate composes all four families at the moment of consequence.** `GatePorts` gains `capacity` and `effect` as *fact* ports — they return an `Exposure` and a `CommittedEffect`, never a verdict — and `compose` decides them as steps 3 and 4 after preconditions and sequence (#1455). The arithmetic is `Exposure::would_fit` (`capacity_ledger/domain/exposure.rs:72`), the ledger's own function; the gate does not re-derive a cap, and the boundary is inclusive because that function says `available() >= amount`. `GateId` gains `Capacity` and `Effects` (2 → 4).
- **The refusal names its operands as typed fields.** `RefusalDetail::{Capacity{requested, claimed, hard_limit, overage}, DuplicateEffect{record_id, instant}}` reaches the wire beside the step, projected from the payload the crate already held (#1462). One read of that payload produces both `kind` and `detail`, so a refusal cannot name one obligation in the kind and a different one in the numbers. Wording stays static and value-free (NFR-003); a test asserts the reason string quotes no operand.
- **The declared world can declare capacity and a prior commitment.** `FixtureDeclaration` gains `capacity` and `effects` sections, wired through `FixtureWorld::ports()` (#1456). `RefusalKind` gains `CapacityExceeded` and `DuplicateEffect` (13 → 15), `EvidenceKind` gains `Capacity` and `Effects` (6 → 8).
- **A missing operand refuses as a port failure, never as a zero.** `overage: 0` reads as inside the cap, so a partial payload must not keep claiming the obligation answered: the projection downgrades the kind to `PortUnavailable` rather than inventing the number (#1462).
- Two conformance vectors recorded through the CLI, `vec-0002` (capacity) and `vec-0003` (duplicate effect), each with `produced_by {command, commit}` (#1457).

### Fixed

- **The conformance harness validated three vectors while replaying one.** `run-conformance.sh` globbed every vector for provenance, then replayed `vec-0001` from a hardcoded path — a recorded vector with a zeroed `sha256` still reported 12/12. The harness now enumerates the committed vectors and replays each, with a wrong-golden seed per vector, so a gate that never had a subject cannot pass (#1457).
- **A refusal's operands were unreachable from a host.** The engine computed them, the crate held them in the opaque payload, and the DTO dropped them: a refusal could say *"capacity exceeded"* and not by how much. The typed `detail` field closes that (#1462).
- Coverage floors were raised to their measurements and re-dated (`domain` 92.89, `application` 100.00, `interface` 89.76 for `rigorix-gate-wasm`); `validate-coverage-floors.sh` confirms nothing was lowered. The regression that made this necessary was nineteen lines of projection with no test crossing it — CI caught `interface` at 85.37.


### Fixed

- Ten doctests in `rigorix_engine` were ```ignore, which is not a slow example but an example that is **never compiled**. Two were factually wrong about the API they documented (`MockClassifier::with_low_confidence` does not exist; `OrchestratorBuilder::new` is a trait method whose impl is `OrchestratorBuilderImpl`), and nothing could have noticed. All ten now compile: seven run, three are ```no_run (a live provider, an async runtime, real services). The doctest floor rises 6 → 16, and `run-doctests.sh` now fails on any ```ignore fence with no row in `.pi/doctest-exemptions.tsv` (#1379)
- ADR-014 §1 carried two bare counts that never moved when #1374 re-derived the inventory: "Of those 25, only 11 leave for a forbidden crate" sat in the same paragraph as the corrected "12 of 22" and "10 of 22", arithmetically self-consistent and factually wrong. The guard checked ratio-shaped tokens and `N of M` but not a bare "N modules". It now derives `modules`, `items`, `dependencies`, `crates`, `direct` and `closure`, checks every bare count against the derived value, resolves the pronominal and elliptical forms (`Of those 22`, `only 10 leave for a forbidden crate`, `6 because they need`), and fails with a named reason when a count has no derivable subject (#1377)
- The spike report's M1 inventory bullet still stated "25 of 38 modules excluded, 11 of them for a forbidden crate" as a current count. It keeps the branch-era figures and gains the correction (22 and 10, from #1374's `--gates`, which found three `whole module` rows that the build does not remove) at all three sites, per the report's convention that a superseded number stays visible with its correction attached (#1378)

### Added

- `gate::evaluate_gate_sync` — the bridge for a runtime with no executor. It polls the async composition once with a no-op waker; a composition that pends returns a typed `GateError::NotReady` rather than hanging (wasm has nothing to drive a future) or panicking (ADR-012 forbids a panic as a control path). The property behind it is asserted by polling every port the slice can construct and requiring `Ready` on the first poll, so a port that starts awaiting real I/O fails at the definition rather than in a browser (#1389)
- `gate::RunContext` and the envelope step: when a caller supplies the facts a gate cannot derive (template, prompt, source/repository, author, token totals, duration, commit, key source), the engine assembles and signs the record through `AuditEnvelopeFactoryImpl` and returns it as `GateDecision::envelope_evidence`. Without one the decision carries the digest alone. This is the second composition #1381 could not see at the time: two runtimes building their own `BuildEnvelopeInput` would agree on `decision_digest` and differ in the signed bytes (#1389)
- `GateDecision` equality is now defined by what a verifier sees — verdict, findings, canonical bytes, hash — rather than by the envelope's internal fields (#1389)

### Fixed

- `rigorix_engine::gate` — one composition for a gate decision, so a second runtime can decide the same way rather than imitate it. `evaluate_gate` runs `preconditions` → `requirements` in a fixed fail-closed order and returns the findings in that order plus a SHA-256 over the decision's canonical bytes; `GateSetup::from_env` is the single composition root that knows a malformed `preconditions.toml` arms a fail-closed gate rather than none (#1381)
- `gate` is 9 new tests, including the two that hold the order: an order-recording port (`the_order_is_preconditions_then_requirements`) and a behaviour (`a_refusal_precondition_is_not_displaced_by_a_requirement_promotion`). Swapping the two composition blocks fails four of them (#1381)

### Changed

- A `promote` rule is no longer recorded as "passed, dispatch". `GateVerdict` gains `Promote` and `GateOutcome` gains `Promoted`, so the third outcome the specification names has a home in the type; the composition maps `RequirementAction::Promote` to it instead of folding it into `Passed` via a `matches!(action, Deny)` check. `permits_dispatch()` is `Dispatch` only, and `awaits_approval()` names the new state, so a caller cannot read "not refused" as "may proceed". The decision digest covers the third verdict: two decisions differing only by a promotion are not the same decision (#1392)
- The compiler states the exhaustiveness the flattening hid: adding `Promote` failed three `match` sites (`gate/application/envelope.rs`, and two in the gate tests), because a two-valued enum with a `matches!` check has no missing arm to fail on (#1392)
- The CLI no longer composes the gate: `cli/src/cli_boundary/orchestrator.rs` asks `GateSetup` for both ports and hands them on, so `grep -c sequence_policy` on that file is `0` and the ordering has one home. Its test suite passes with **zero edits** — `git diff --stat cli/tests cli/src/cli_boundary/tests.rs` is empty (#1382)
- A new top-level module moves the portable denominator: `gate` stays in the slice, so the inventory is **22 of 39** public modules and **23** gated inner items (was 38 and 22). The bare-count guard from #1377 caught the drift on the first run and every derived site was updated with it (#1381)

### Also added (previous release train)

- `rigorix-engine` has the `portable` feature ADR-014 §1 decided on: `cargo check -p rigorix-engine --features portable --target wasm32-unknown-unknown` succeeds, the wasm32 normal+build graph excludes `tree-sitter`, `reqwest`, `ring`, `libc`, `prometheus` and `tracing-appender`, and the slice's own 880 tests run natively (`cargo test --features portable --tests`). Native-only dependencies moved under `cfg(not(target_arch = "wasm32"))`, `tokio` narrowed for the browser, and 170 `cfg(not(feature = "portable"))` sites gate the excluded modules and items (#1374)
- `validate-portable-inventory.sh --gates` compares `engine/.pi/portable-inventory.tsv` with the code in both directions: a gate without a manifest row fails, and a row without a gate fails — the compiler can only name a build script when a gate is missing (#1374)
- CI stage `portable` (mandatory): builds the slice for wasm32, asserts the graph, runs the slice's tests natively, and runs `--gates`

### Fixed

- The exclusion manifest claimed three modules were excluded "wholesale" that the build does not remove: `dag_engine` (nothing inside it is gated; gating it does not compile — `crate::dag_engine` and `super::GatingMode` are used by modules that stay), `event_system` (one inner item is gated) and `observability` (its `metrics` submodule goes, logging stays). They are item rows now, so the counts are 22 of 38 modules and 22 inner items rather than 25 and 20, and the ADR's derived ratios follow (#1374)

### Changed

- The test loops run `cargo nextest` (pinned 0.9.151, pin verified at install) instead of `cargo test`, in CI's test and integration stages and in `local-ci.sh`; `cargo test` still works and is the announced fallback when the tool is absent. A separate **required** `bash .pi/scripts/run-doctests.sh` step carries the doc tests nextest does not run: it prints discovered/executed/ignored per crate and fails when a crate falls below its floor in `.pi/doctest-floors.tsv` (#1373)
- Doc tests are a smaller channel than they look: `cargo test --doc --workspace` reports **16 discovered, 6 executed, 10 ignored** — the ignored ones are ```ignore examples on public APIs (`PinnedInputs::with_pinned_inputs`, `Secret`, `RecoveryContext`, …), which are never compiled. The floor is over *executed*, because a count of discovered tests is not a count of tests that ran (#1373)
- `rigorix-cli`'s opt-in feature is renamed `spike-m2` → `pinned-inputs`, and `rigorix pinned-refusal` becomes the documented CLI surface of ADR-014's pinned-input carrier rather than a measurement leftover. Still non-default and still hidden: a default build's commands, flags and behaviour are unchanged, and `cli/tests/pinned_inputs_surface.rs` now fails if the default build accepts the command or the feature silently becomes default (#1369)

### Fixed

- 177 arithmetic commands in the repository's shell scripts no longer end their script under `errexit`: `(( X++ ))` returns 1 when the result is 0, so the first increment of a zeroed counter failed. `bash 3.2` (macOS) hides it; the `bash 4.4+` on CI ended the script silently, before any verdict was printed — `validate_agent_output.sh` printed 0 lines there against 21 on a Mac. Ten of the sites were `log_pass() { …; ((PASS++)); }` one-liners, which returned 1 on **every** shell: `stage_docs_policy.sh` died after its first passing check on macOS too. A guard (`.pi/scripts/validate-shell-exit-status.sh`, 6-case self-test) now runs in CI beside the gate and fails with `path:line` (#1291)
- A superseded CI run no longer accuses the commit: the Final Gate skips when a dependency was `cancelled` — the scheduler's fact, not the change's — and a `📋 Stage report` job prints the per-stage results that the skipped gate cannot (#1289)
- Preflight's budget is a margin over the measured runtime (20 min job backstop, per-step budgets) instead of a 10-minute timeout inside its own cold-cache runtime, and a timeout is reported as a named budget verdict rather than a failure of the change (#1286)

## [1.13.0] - 2026-11-05

### Added

- **One gate entry point for every runtime.** `engine::gate::application::evaluate_gate` takes ports and is the only composition; the CLI calls it (#1381, #1382) and `rigorix-gate-wasm`'s `EngineGate` calls it (#1383), with a synchronous façade for hosts that cannot await (#1389).
- **The gate has a domain.** `gate::domain` names what the context decides: three verdicts with `Promote` distinct from `Dispatch` (#1392), `Refused` distinct from `CouldNotEvaluate` (#1393), and a digest over `{verdict, findings}` and nothing ambient (#1406).
- **A declared fixture world that both runtimes construct.** `gate::application::fixtures` reads a vector's declaration — providers, observation instants, ids, pins — so `rigorix gate-vector` and the crate replay the same world (#1414, #1416).
- **Conformance names its producer.** Every vector carries `expected_decision` and `produced_by {command, commit}`, and the harness refuses provenance it cannot check (#1385).
- `rigorix-gate-wasm` joins the release train and publishes to npm beside the crates (#1346).

### Changed

- **`gate_unavailable` means "this build cannot evaluate"** and nothing else; a refusal and an inability are different answers (#1384).
- **The specification is 0.3.0.** It records producer/verifier deployment modes, the decision instant as evidence rather than as a property of the record, refused-versus-unavailable, and the `Refusal` glossary entry (#1387).
- The size budget records one artifact per build triple: the ceiling, the budget and the absence of builder paths are the gates, and a cross-host byte equality is no longer claimed (#1408, #1409, #1417).

### Fixed

- CI reports what it ran: the verdict names the failing stage first, `lint` is a leaf for every stage, a test stage with no subject fails instead of passing, doctests are a counted channel, and the forbidden-crate list has one owner (#1411, #1412, #1421, #1427).
- `main` no longer cancels the verification of the merge before it — a pull request shares one concurrency group, every other run gets a group of its own (#1422).

## [1.12.1] - 2026-11-02

### Fixed

- `rigorix_auth_status` reports the recorded cause beside `unverified` for a **JWKS** failure as well as a discovery failure, and the L1 refusal quotes it instead of naming a discovery attempt that may have succeeded. Before this, a session that had logged in and then lost its IdP reported `reason: null` — the field was empty exactly when an operator needed it — and the refusal blamed the wrong stage (#1285)

## [1.12.0] - 2026-11-01

### Changed

- Approval refs state `intent_hash_provenance` (`derived` / `asserted`), required in the envelope and SDK schema. The OSS engine emits `derived`; an asserted hash is RS-013 attribution and does not satisfy RS-011 (#1243).

- **Breaking: approving now requires a provisioned approval binding and an approver identity.** An approval that cannot be bound to the resolved intent and attributed to a person is refused, with a per-step reason naming `RIGORIX_APPROVAL_BINDING`, `RIGORIX_HMAC_KEY`, `rigorix key`, or the missing identity (#1235). Before upgrading, run `rigorix key`, export the printed key as `RIGORIX_HMAC_KEY`, set `RIGORIX_APPROVAL_BINDING=1`, and restart. `rigorix doctor` reports the active mode and the remediation (#1235); see [docs/upgrade-notes.md](docs/upgrade-notes.md).
- The MCP resume path no longer synthesizes an `approval_recorded` event: the engine that granted the approval publishes the one event, carrying `node_id`, `intent_hash` and `approver_id`; the resumer's attestation stays in `identity` (#1234).

### Fixed

- An identity provider that is unreachable when the MCP server starts no longer disables attestation for the life of the process: discovery is re-attempted on a cooldown, and the L1 refusal distinguishes "no credential" (`unauthenticated`) from "the claim is present and could not be checked" (`unverified`), naming the recovery that can help rather than sending a logged-in caller to log in (#1277)
- `demo/anchor-e2e` seeds its genesis envelope through the engine's own `AuditEnvelope` and signature, so the demo reaches the four outcomes it asserts instead of stopping at a 400 it discarded (#1278)

- A consumption ledger without the `{version, entries, mac}` wrapper is refused instead of adopted, naming the file and `rigorix approve ledger migrate`; migration is explicit and verifies when already sealed (#1247)
- Ledger migration compares its marker set with the authenticated store: it reports `adopted N of M terminal record(s)`, refuses a terminal record with no marker by node and step, and only seals with `--accept-missing`, which names what stays unprotected (#1249)
- Migration no longer prints `N of 0`: an absent store names the missing path and an empty store says no terminal records were available, so the report distinguishes "nothing compared" from "nothing to cover" (#1251)
- The approval store and consumption ledger are written by read-modify-write under an exclusive file lock, with a unique temp path per write; a second writer no longer drops another writer's records or consumption markers (#1254)
- Loading checks the ledger in both directions: a terminal record with no marker is refused with node, step and ledger path, and names `approve ledger migrate`; `--accept-missing` now adopts those records into the ledger so the documented override actually unblocks load (#1255)
- `approve ledger migrate` treats an absent or empty ledger as a successful no-op with exit 0, and reports ledger failures as ledger failures rather than an unavailable approval store; corrupt, unreadable, unsealed and MAC-mismatched ledgers still fail (#1256)
- Migration reports markers and store records as populations — markers adopted, terminal records covered, markers with no record in the store — instead of `adopted N of M`; an unmatched count names a reset store or a ledger from another store, and is reported on the already-sealed path too (#1253)
- Approval reads re-read the store and ledger under a shared file lock, so an open session sees another session's records and markers; consumption is insert-if-absent and a replay is refused with node, step and ledger, leaving the first marker's `recorded_at` untouched (#1261)
- A configured consumption ledger whose file is absent now refuses terminal records with `ConsumptionLedgerMissing`, naming the path and unchecked count, instead of treating every approval as unspent; no terminal records remains an allowed empty case and `doctor` reports the gap (#1264)
- A refused approval consumption is recorded as a named `NodeFailed` event on the run that was refused; its node result and state become failed instead of completed, and its dependents are skipped. `AlreadyConsumed` stays benign only for approvals this executor consumed itself (#1263)
- Consumption markers now carry the settling `(dag_id, node_id, attempt)`; benign replay classification reads that marker instead of a process-wide node set, so a second session in one process is refused like a second process, and `NodeFailed` records the real attempt (#1267)
- Settlement lookup is keyed by the approval's `(node_id, nonce)` rather than the latest marker timestamp, so an older marker written later cannot turn an idempotent settlement into a refusal (#1271)
- `rigorix doctor` reports how many consumption markers name a settlement and how many do not; the verdict is `verified with gaps` when any cannot, with the capability gap on its own line and the exit unchanged (#1272, #1275)
- Removed the unused `legacy_approvals_requiring_reapproval` helper; legacy approvals are refused by `verify_intent` exactly as before (#1273)
- The consumption ledger is `{version, entries, mac}` with a whole-set MAC: deleting a marker changes the authenticated bytes and refuses the store with a diagnosis naming both paths; an absent ledger remains a valid first run (#1244)
- Approval MAC material is derived from the record's serialization minus `mac`, so a field added to `ApprovalRecord` is protected automatically; version 1 material is retained only to verify existing records (#1240)
- Terminal approval transitions are recorded in a consumption ledger outside the store file; restoring an authentic older store now fails with `RecordRollback` instead of restoring a consumed approval, and `doctor` classifies the store and ledger by writability (#1241)
- Approval records carry an HMAC over their lifecycle fields (`status`, `expires_at`, `nonce`, identity and intent); a consumed record edited back to `pending` or an extended expiry is refused on load with a named diagnosis, and the store path is configurable via `RIGORIX_APPROVAL_STORE` so it can live outside the agent-writable workspace (#1237)
- The approval-binding key and the envelope-signing key are resolved as one run key; a configured mismatch fails at startup without printing either value, and `doctor` prints a SHA-256 fingerprint of each and whether they agree (#1238)
- A refused step records exactly one terminal `node_failed` event, even through the approval/resume path; the synthesized floor is joined to the gate's event by `node_id` and de-duplicated (#1232)

- A run refused at dispatch writes a terminal `node_failed` event, and audit status derives from failure evidence rather than a marker allowlist — so the signed record and summary call a refusal `Failed`, not `Completed` (#1230)

- An envelope carrying `scope_check` verifies with `rigorix-verifier` 0.8.1, and a chain containing one verifies end to end; 0.8.0 dropped the unknown field during canonicalization and broke both (#1222) ([#1226](https://github.com/arman-jalili/rigorix-oss/pull/1226))
- `rigorix_audit_summary` returns structured JSON: an empty trail is zeroes and a failure is an error, never `null` (#1224)
- A run's drained event stream is filtered to its own execution, so an approved run no longer leaks its precondition findings into the next run's **written envelope**; the regression now asserts the file's `precondition_findings[].step`, not the derived read surface (#1223)
- `rigorix_read_audit` and `rigorix_audit_summary` read the persisted signed envelope as their source of truth, so a fresh process reads the record it did not write; an unknown id is still `not found` (#1227)

- The specification's framing documents were brought in line with its requirements: six levels everywhere, a claim template that can express Level 6, a Level 6 evidence row, claim discipline bound to every level, the unsettled interval in scope, renumbered non-claims, the stale RS-052 gap row and T11 residual removed, the PyPI caveat stated, and the requirement count corrected to 55. The status line no longer forbids citation (#1218)

- `rigorix-actions` joins the release train: it had been excluded from the version gate, so nothing bumped it and `publish-crate.sh` skipped it as already published for four releases (1.4.0, uploaded 2026-09-06, while `actions/` gained 307 lines). Its stale `rigorix-engine` pin is now guarded by `validate-workspace-pins.sh`, and 1.11.0 is published. The generated release notes, README, CONTRIBUTING, RELEASING, and the action README now all say the same thing: four crates, one version (#1216) ([#1217](https://github.com/arman-jalili/rigorix-oss/pull/1217))

- The `receipt_reader` config example names the settlement axis (`none` without a reader) separately from durability, and the consequence-gating spec states `1.9.0 and later` instead of stopping at 1.10.0 (#1214) ([#1215](https://github.com/arman-jalili/rigorix-oss/pull/1215))

## [1.11.0] - 2026-10-24

[1.11.0]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.11.0

### Added

- **Capacity ledger bounded context (ADR-018):** frozen contract, in-process and HTTP adapters, intent-derived keys, service-owned `ReservationGuard`, a rolling exposure window, and the ambiguous lapsed-lease state (#1020–#1034, #1049–#1054) ([#1035](https://github.com/arman-jalili/rigorix-oss/pull/1035), [#1065](https://github.com/arman-jalili/rigorix-oss/pull/1065))
- **Effect commitment bounded context (ADR-019):** write-ahead record, four-state machine with non-terminal `Ambiguous`, resolver authority, dependent and retry fences, L1/L2/L3 adapters, armed in all three composition roots, with a runbook and DR plan (#1112–#1135) ([#1136](https://github.com/arman-jalili/rigorix-oss/pull/1136), [#1162](https://github.com/arman-jalili/rigorix-oss/pull/1162))
- Enforcement budgets are evaluated before every tool call on both dispatch paths; recovery recipes are opt-in (#1108) ([#1111](https://github.com/arman-jalili/rigorix-oss/pull/1111))
- `rigorix doctor`, an `init` seam inventory, and `rigorix key` that emits the HMAC key the engine reads (#1101–#1103) ([#1105](https://github.com/arman-jalili/rigorix-oss/pull/1105)–[#1107](https://github.com/arman-jalili/rigorix-oss/pull/1107))
- Process-spawn guard: clippy denies spawning outside the approved sinks, one mechanical guard per escaped failure class, and stable baselines (#1082, #1083, #1089) ([#1084](https://github.com/arman-jalili/rigorix-oss/pull/1084)–[#1088](https://github.com/arman-jalili/rigorix-oss/pull/1088))
- Plan creation declares the effect scope of file writes, patches, and stages, so the R5 oracle can report an out-of-scope effect (#1175) ([#1180](https://github.com/arman-jalili/rigorix-oss/pull/1180))
- `rigorix doctor` reports the effect-commitment seam and its derived ceiling (#1176) ([#1180](https://github.com/arman-jalili/rigorix-oss/pull/1180))
- `doctor` reports durability and settlement as separate axes, with the restart cost (#1182) ([#1184](https://github.com/arman-jalili/rigorix-oss/pull/1184))
- The approve surface accepts an optional approver-declared scope, merged with the planner's and covered by the intent hash; opt-in strict mode refuses an empty scope (#1190) ([#1194](https://github.com/arman-jalili/rigorix-oss/pull/1194))

### Fixed

- Effect-commitment runtime gaps: capacity holds reuse the intent key, orphaned `Dispatched` records are swept, the intent key reaches process providers, and an unreachable `http` backend is refused at startup (#1163–#1166) ([#1167](https://github.com/arman-jalili/rigorix-oss/pull/1167))
- The `Dispatched` sweep is gated on ledger ownership, so an L2 client cannot judge another process's clock (#1173) ([#1180](https://github.com/arman-jalili/rigorix-oss/pull/1180))
- The provider contract states the implemented process channel and marks `Idempotency-Key` reserved (#1174) ([#1180](https://github.com/arman-jalili/rigorix-oss/pull/1180))
- Recovery reports `Unsupported` instead of `Recovered` for repairs it cannot perform (#1157) ([#1168](https://github.com/arman-jalili/rigorix-oss/pull/1168))
- `--enforcement` is refused with an actionable message, and the refusal renders without gaps (#1156, #1171) ([#1169](https://github.com/arman-jalili/rigorix-oss/pull/1169), [#1172](https://github.com/arman-jalili/rigorix-oss/pull/1172))
- Process-spawn allow comments match the code; a hook that closes stdin before reading is a normal early exit (#1159) ([#1170](https://github.com/arman-jalili/rigorix-oss/pull/1170))
- Run-command rejects compound shell strings and clears the child environment (#1067, #1068); approval binding refuses without an HMAC key (#1070); the scope oracle is wired in all roots and sees staged changes (#1072, #1099); the anchor label requires a verified head (#1071) ([#1084](https://github.com/arman-jalili/rigorix-oss/pull/1084)–[#1106](https://github.com/arman-jalili/rigorix-oss/pull/1106))
- TLS trust path takes the two 2026-10 RUSTSEC fixes (#1110) ([#1110](https://github.com/arman-jalili/rigorix-oss/pull/1110))
- The wiring claim for the `Dispatched` sweep states both branches instead of "every root sweeps" (#1183) ([#1184](https://github.com/arman-jalili/rigorix-oss/pull/1184))
- The cli and server event bridges classify `EffectScopeChecked`, and a workspace compile gate catches the next unhandled public-enum variant (#1195) ([#1197](https://github.com/arman-jalili/rigorix-oss/pull/1197))
- Dependency audit is green again: `ctutils` is 0.4.4, and `ratatui` 0.30.2 removes `lru` 0.12 and `paste`; the remaining unmaintained advisories are reviewed ignores in `.cargo/audit.toml` with tracking issues and an expiry (#1198) ([#1201](https://github.com/arman-jalili/rigorix-oss/pull/1201))
- `rigorix-actions` parses YAML with `serde-saphyr` instead of the unmaintained `serde_yaml`/`unsafe-libyaml` (#1199); `rigorix-mcp` uses `keyring-core` with the Linux kernel keyutils store instead of the unmaintained `zbus`/`zvariant` chain (#1200) ([#1204](https://github.com/arman-jalili/rigorix-oss/pull/1204))
- `local-ci --stage security` runs the same `cargo audit --deny warnings` as Hardening (#1202); `validate-decision-expiry.sh` fails a lapsed advisory ignore or an invalid `docs/issues` status, with a self-test (#1203) ([#1204](https://github.com/arman-jalili/rigorix-oss/pull/1204))
- `action.yml` YAML 1.1 scalar resolution is documented and pinned by tests: `yes/no/on/off/y/n` are booleans, `010` is a number, duplicate keys fail loudly (#1205); `local-ci` rejects unknown arguments and stage names instead of running the whole suite (#1206) ([#1207](https://github.com/arman-jalili/rigorix-oss/pull/1207))
- `tokio` 1.52.3 → 1.54.1 closes RUSTSEC-2026-0386 (`AsyncFd` I/O safety); the strict audit gate caught it locally (#1207) ([#1207](https://github.com/arman-jalili/rigorix-oss/pull/1207))
- Server HTTP/SSE is now exercised end-to-end over a real socket, including a `Last-Event-ID` reconnect, and the action binary is driven with a fixture workflow environment and asserted through its outputs and exit code (#1209) ([#1210](https://github.com/arman-jalili/rigorix-oss/pull/1210))
- The dispatch path has a criterion baseline: `enforcement_path` measures `execute_graph` with the effect seam absent and present at 1/10/100 nodes, with the numbers recorded in the execution-engine module doc (#1208) ([#1211](https://github.com/arman-jalili/rigorix-oss/pull/1211))
- The dispatch benchmark's module doc now records the method and its noise floor instead of a non-reproducing table: the seam delta was below the harness's resolution at N ≤ 100, and criterion defaults (not 50 samples) are what the bench runs (#1212) ([#1213](https://github.com/arman-jalili/rigorix-oss/pull/1213))
- An armed commitment seam no longer disables retries: a `NotCommitted` attempt is retryable as a new attempt record under the same intent key, while `Committed` and `Ambiguous` stay refused (#1196) ([#1197](https://github.com/arman-jalili/rigorix-oss/pull/1197))
- `execute_node` runs the effect write-ahead and settle through the shared gate path (#1185) ([#1191](https://github.com/arman-jalili/rigorix-oss/pull/1191))
- The intent key is derived once and used by the record, provider, and receipt reader; the placeholder is gone (#1187) ([#1191](https://github.com/arman-jalili/rigorix-oss/pull/1191))
- The signed envelope records whether the scope check ran (`checked` / `not_declared` / `unavailable`), not only whether it found violations (#1189) ([#1194](https://github.com/arman-jalili/rigorix-oss/pull/1194))

### Internal

- The effect-commitment and capacity-ledger contract proofs gate through `.pi/guards.tsv` and `.pi/scripts/validate-guards.sh`, with seeded-failure self-tests (#1186) ([#1192](https://github.com/arman-jalili/rigorix-oss/pull/1192))
- Nine effect-commitment issue packets are `done` with a `closed_reason`, and `engine/.pi/issues/README.md` states the closing convention (#1188) ([#1193](https://github.com/arman-jalili/rigorix-oss/pull/1193))

<details><summary>Issues closed in this release (112)</summary>

- #1212 — the recorded enforcement-path baseline does not reproduce: the 26% seam cost re-measures as 3% inside overlapping CIs, and the doc claims 50 samples the bench never sets
- #1208 — no benchmark covers the enforcement path: criterion measures topological_sort and seal_graph, not the five gates every dispatch passes
- #1209 — the server HTTP/SSE surface and the actions entrypoint have no end-to-end test: 6 of 190 test files spawn a process, 1 binds a socket
- #1206 — local-ci silently ignores unknown arguments, so a typo runs the whole suite instead of one stage
- #1205 — the YAML parser swap silently changes scalar resolution: yes/no/on/off become booleans, 010 becomes 10.0, duplicate keys now hard-error
- #1203 — decision expiry is a comment and issue front matter is unvalidated: nothing reads `.cargo/audit.toml` dates or `docs/issues/**` status
- #1202 — the strict audit gate has no local stand-in: local-ci runs plain `cargo audit`, Hardening denies warnings
- #1200 — mcp: review the Linux keyring chain (zbus/zvariant unmaintained; RUSTSEC-2026-0370/71/72)
- #1199 — actions: migrate off serde_yaml 0.9 (unmaintained; RUSTSEC-2024-0449)
- #1198 — main is red for dependency advisories, not code: ctutils 0.4.2 (patch available) fails Audit, and Hardening --deny warnings fails on five unmaintained/unsound crates
- #1196 — with effect-commitment armed, a node cannot retry after a definite failure: the fence allows NotCommitted, begin_effect refuses every terminal record
- #1195 — main is red: ExecutionEvent::EffectScopeChecked was added without updating the two event bridges, failing 9 CI and Hardening jobs
- #1190 — the approve surface cannot declare a scope, so run_command steps have no way to be verified — the runbook says the approve surface may set one
- #1189 — the signed envelope records scope violations but not whether the check ran — "no violations" is indistinguishable from "never checked"
- #1188 — nine engine issue packets for effect-commitment still say status:planned after the epic merged, and closed_reason was not applied
- #1187 — the provider and the receipt reader use the placeholder {dag_id}:{node_id}:pending, not the intent-derived key — a changed payload collides
- #1186 — the 150-check contract proof never runs in CI: root-only script, crate-scoped loops, and a root loop that is continue-on-error + || true
- #1185 — execute_node runs the shared gate sequence but not the effect-commitment write-ahead — the #1074 divergence, one layer down
- #1183 — W17 says every composition root sweeps orphaned Dispatched records; at L2 none does, and the guard only checks that the evidence path exists
- #1182 — the ceiling is one scalar for two orthogonal axes: doctor prints L3 for a deployment with no durability, and derive's comment states a rule the code does not implement
- #1178 — the CHANGELOG's Unreleased section is empty although a whole context and three fix batches landed since 1.10.0
- #1177 — the OSS wiring-claims manifest has no effect-commitment row, and three shipped modules still say Status: Planned
- #1176 — doctor reports every seam except effect-commitment, so the newest enforcement boundary and its claim ceiling are invisible
- #1175 — the effect-scope oracle is wired in every root and nothing produces a declared_scope — the scope control cannot fire, and the docs call it by design
- #1174 — the provider contract says HTTP providers receive Idempotency-Key, but no execution path sends HTTP — the only sender is a test
- #1173 — the Dispatched sweep runs in every client root against the local clock; at L2 the service must own it, or roots fence each other live work
- #1171 — the --enforcement refusal renders with 18-space gaps, and the comment beside the working path still says the flag selects a preset
- #1166 — backend.kind = "http" points at a ledger service that does not exist in OSS, and no deployment ships a config — every run is L1 and the L2 path is unreachable
- #1165 — the intent key is never sent to the provider, so the receipt reader idempotency-key lookup can only miss — L3 is unreachable by construction
- #1164 — nothing reconciles Dispatched records after a crash: may_retry only blocks Ambiguous, so a resumed run re-dispatches an effect that may already have happened
- #1163 — capacity holds use a per-attempt UUID while the effect record uses an intent key: a crash after reserve leaves an unrecoverable hold, and a resumed dispatch holds twice
- #1160 — .pi/INDEX.md and the architecture-coordinator agent reference four files that exist under no path — decide delete or instantiate
- #1159 — git_read_tool: the comment justifying its process-spawn allow says sh -c, but the code is argv-only — the review note contradicts the thing it certifies
- #1157 — recovery: execute_step returns Ok for five repairs without performing them — the seam is wired, reports success, and repairs nothing
- #1156 — cli: --enforcement is a documented override that is threaded and never read — passing it changes nothing
- #1135 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #1134 — Proofing: Validation scripts + CI integration
- #1133 — Implement CompositionRoots — effect-commitment
- #1132 — Implement NodeStateVocabulary — effect-commitment
- #1131 — Implement RetryFence — effect-commitment
- #1130 — Implement DependentFence — effect-commitment
- #1129 — Implement DispatchSeam — effect-commitment
- #1128 — Implement EffectCommitmentLedger — effect-commitment
- #1127 — Implement DefaultEffectCommitmentFactory — effect-commitment
- #1126 — Implement EffectCommitmentConfig — effect-commitment
- #1125 — Implement ProviderReceiptReader — effect-commitment
- #1124 — Implement HttpEffectLedger — effect-commitment
- #1123 — Implement InMemoryEffectLedger — effect-commitment
- #1122 — Implement ReconciliationPolicy — effect-commitment
- #1121 — Implement IntentKeyDerivation — effect-commitment
- #1120 — Implement EffectCommitmentService — effect-commitment
- #1119 — Implement CommitmentError — effect-commitment
- #1118 — Implement ResolverIdentity — effect-commitment
- #1117 — Implement ObservedOutcome — effect-commitment
- #1116 — Implement EffectRecord — effect-commitment
- #1115 — Implement EffectState — effect-commitment
- #1114 — Implement EffectIntent — effect-commitment
- #1113 — Contract Freeze: Define interfaces and contracts
- #1112 — Epic: effect-commitment
- #1108 — enforcement/recovery: wire the two modules that no entry point constructed (budgets pre-dispatch, recovery opt-in)
- #1104 — integration: the MCP gateway is the only adapter surface — record whether that is the ceiling or a gap
- #1103 — cli: no `rigorix doctor` — nothing can answer 'is enforcement actually armed in this repo?'
- #1102 — cli: `rigorix key` prints a random UUID that nothing consumes — 26 readers of RIGORIX_HMAC_KEY, zero of this value
- #1101 — cli: `rigorix init` scaffolds no enforcement configuration and names none of the env vars that arm it
- #1100 — audit: verify every module doc and ADR claim of end-to-end wiring against the call graph, then fix or delete what does not hold
- #1099 — approval: the effect-scope oracle still ships disabled in all three entry points — #1072 closed COMPLETED with the wiring half deferred
- #1096 — .pi/context/domain-workflow.md points at two .pi/ paths that live under engine/ — one also names the wrong file
- #1094 — demo/capacity-ledger/README.md points at two paths that do not exist — both are missing the engine/ prefix
- #1090 — the fix for retry-replaces-guard (found by the capacity demo) has no test — a future edit to the guard registry silently reopens it
- #1089 — the panic baseline is still keyed by file:line, so any edit above a site reads as a new panic — the unsafe baseline was re-keyed, this one was not
- #1083 — clippy.toml: ban process-spawn types and methods outside the approved module, so a new spawn site cannot bypass the shell policy
- #1082 — spike: catalogue the failure classes that escaped gates and reviews, and build one guard per class
- #1081 — tests: three precondition runner tests spawn /bin/sh on a wall-clock budget and time out under full-suite parallelism
- #1074 — execution-engine: the public execute_node trait method runs a node without the approval, precondition, sequence or capacity gates
- #1073 — audit: verify_authority_fact_bundle proves the projection matches the supplied history, not that the history came from the anchor
- #1072 — approval: the git effect-scope oracle is disabled in every production entry point, and its diff misses staged changes and uses one baseline per loop
- #1071 — audit: an envelope is labelled HistoryIntegrity::Anchored whenever the anchor is in anchored mode, even when no verified head exists
- #1070 — approval: RIGORIX_APPROVAL_BINDING=1 with no HMAC key logs a warning and silently falls back to unbound approval
- #1069 — sequence_policy: the R3 companion obligation is satisfied by a step existing anywhere in the plan — not by ordering, dependency, or success
- #1068 — run_command: the child process inherits the engine environment, including RIGORIX_HMAC_KEY and anchor credentials
- #1067 — run_command: the allowlist checks a prefix of a compound shell string, and check_bash is fed the JSON intent instead of the command
- #1066 — enforcement: the BudgetScope docs instruct operators to use shared_contested, which validation always refuses
- #1061 — enforcement: BudgetScope::SharedContested defers the limit and nothing takes over — no binding to a capacity-ledger resource
- #1060 — docs: ADR-018 and the gap ledger still claim the deleted persistence ports exist
- #1054 — capacity_ledger: ReservationGuard drop performs a fire-and-forget async release and swallows the failure
- #1053 — capacity_ledger: 'single-execution atomicity' understates the in-process guarantee, and the cross-session case is untested
- #1052 — capacity_ledger: reusing an idempotency key with a different amount silently returns the original reservation
- #1051 — capacity_ledger: ResourceSpec.window is accepted and echoed but never enforced — committed exposure never ages out
- #1050 — capacity_ledger: a lapsed lease is treated as proof the effect did not happen (no ambiguous-outcome state)
- #1049 — capacity_ledger: ReserveCapacityOutput::guard is always None — the DTO advertises an RAII handle that does not exist
- #1034 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #1033 — Proofing: Validation scripts + CI integration
- #1032 — Implement CapacityLedger — capacity-ledger
- #1031 — Implement HttpLedger — capacity-ledger
- #1030 — Implement InProcessLedger — capacity-ledger
- #1029 — Implement ReservationGuard — capacity-ledger
- #1028 — Implement CapacityLedgerService — capacity-ledger
- #1027 — Implement LedgerError — capacity-ledger
- #1026 — Implement IdempotencyKey — capacity-ledger
- #1025 — Implement Exposure — capacity-ledger
- #1024 — Implement Grant — capacity-ledger
- #1023 — Implement Reservation — capacity-ledger
- #1022 — Implement Resource — capacity-ledger
- #1021 — Contract Freeze: Define interfaces and contracts
- #1020 — Epic: capacity_ledger
- #1019 — enforcement: resolve the 'reserved for a future implementation' per-tool call counter
- #1018 — [deferred] README: restore a runnable demo once the capacity-ledger demo exists
- #1017 — enforcement: ResourceBudget is a counter, not a reservation — supersede it via the capacity ledger
- #1016 — persistence ports: LlmBudgetRepository and CapacityLedgerRepository are both declared and neither has a caller
- #1015 — design: distributed capacity ledger — cross-session aggregate enforcement (ADR-018)
- #1013 — Competitive positioning: replace the category-error comparison table, and give release notes a durable home
- #1012 — Documentation hygiene: the README must convert, and every doc must be verified against code

</details>


## [1.10.0] - 2026-10-14

[1.10.0]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.10.0

### Added

- Production panic surface + self-owned guard gating (#997, #998) ([#999](https://github.com/arman-jalili/rigorix-oss/pull/999))
- Consequence-gating batch — spec, providers, fact projection (#1000–#1002) ([#1003](https://github.com/arman-jalili/rigorix-oss/pull/1003))
- Surface the authority-fact projection; make it re-derivable (#1001, #1006) ([#1008](https://github.com/arman-jalili/rigorix-oss/pull/1008))
- Serve the frozen authority-fact method (#1010, #1009) ([#1011](https://github.com/arman-jalili/rigorix-oss/pull/1011))

### Fixed

- Validator single source of truth + a deterministic staleness test (#1004, #1005) ([#1007](https://github.com/arman-jalili/rigorix-oss/pull/1007))

<details><summary>Issues closed in this release (10)</summary>

- #997 — Production panic surface: 41 baselined sites; poisoned-lock panics in server are the reachable class
- #998 — Self-owned vulnerability checks: make the guards that exist actually gate (and grow the set)
- #1000 — Precondition providers: an operator-configured external determination service as a precondition, never an inherited verdict
- #1001 — Authority-fact projection: a third-party-verifiable export of signed history as attributable present-state facts
- #1002 — Publish Consequence Gating as a versioned, citable specification with a falsifiable validation protocol and explicit claim ceilings
- #1004 — The mirrored .pi/scripts validators have no single source of truth — five trees drifted into 2–4 variants each
- #1005 — Flaky test: mcp test_schema_cache_is_stale asserts on a zero-duration window, so it races the clock
- #1006 — Authority-fact projection surfaces: CLI command + MCP tool (the MCP tool is a frozen-catalog change across three repos)
- #1009 — Server: add the frozen rigorix.audit.authorityFacts method to the catalog and expose its MCP tool
- #1010 — MCP: implement the frozen rigorix_audit_authority_facts tool (descriptor + host routing)

</details>

## [1.9.5] - 2026-10-11

[1.9.5]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.9.5

### Added

- Structured attribution reason on findings ([#995](https://github.com/arman-jalili/rigorix-oss/pull/995))
- Optional MCP Streamable HTTP adapter ([#996](https://github.com/arman-jalili/rigorix-oss/pull/996))

<details><summary>Issues closed in this release (2)</summary>

- #915 — OSS-MCP-STREAMABLE-HTTP: optional MCP Streamable HTTP transport (trigger-gated, ADR-0001 D4)
- #994 — Attribution absence has three causes and one empty state — add a structured reason code (contract change)

</details>

## [1.9.4] - 2026-10-08

[1.9.4]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.9.4

## [1.9.3] - 2026-10-08

[1.9.3]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.9.3

## [1.9.2] - 2026-10-08

[1.9.2]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.9.2

### Added

- Bind the trust boundary to the check artifact, not argv[0] ([#993](https://github.com/arman-jalili/rigorix-oss/pull/993))

### Changed

- 984: document the authority boundary as a mode → guarantee matrix ([#988](https://github.com/arman-jalili/rigorix-oss/pull/988))
- 985: flip the --isolated boundary row to available ([#989](https://github.com/arman-jalili/rigorix-oss/pull/989))
- 986: refuse a check writable by the engine's euid (require_immutable_check) ([#990](https://github.com/arman-jalili/rigorix-oss/pull/990))
- 987: bind check + authority digests into signed precondition evidence ([#991](https://github.com/arman-jalili/rigorix-oss/pull/991))

<details><summary>Issues closed in this release (5)</summary>

- #984 — Document the authority boundary as a per-mode strength matrix (not a snapshot claim)
- #985 — Ship an isolation recipe: setup-authority.sh --isolated (root-owned, non-writable)
- #986 — Engine: detect a check writable by the agent's UID and refuse/flag it
- #987 — Signed attestation: bind the check identity + authority digest into the envelope (OSS + SDK)
- #992 — Interpreter-based checks bypass the trust boundary and mis-bind attribution (command[0] only)

</details>

## [1.9.1] - 2026-10-06

[1.9.1]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.9.1

## [1.9.0] - 2026-10-06

[1.9.0]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.9.0

### Added

- Present a bearer credential to the anchor (RIGORIX_ANCHOR_TOKEN) — fixes OSS↔enterprise wire ([#924](https://github.com/arman-jalili/rigorix-oss/pull/924))
- #912 OSS-ANCHOR-WIRE-E2E — live anchored-path E2E + demo ([#925](https://github.com/arman-jalili/rigorix-oss/pull/925))
- ACT-1 PreconditionSetup + factory wiring (ISSUE-PF-ACT-1) ([#974](https://github.com/arman-jalili/rigorix-oss/pull/974))
- ACT-2 wire PreconditionSetup into composition roots ([#975](https://github.com/arman-jalili/rigorix-oss/pull/975))

### Changed

- [Issue #938] Contract Freeze: consequence-gating ([#952](https://github.com/arman-jalili/rigorix-oss/pull/952))
- [Issue #939] Implement Precondition — consequence-gating ([#953](https://github.com/arman-jalili/rigorix-oss/pull/953))
- [Issue #940] Implement PreconditionRepository — consequence-gating ([#954](https://github.com/arman-jalili/rigorix-oss/pull/954))
- [Issue #941] Implement PreconditionRunner — consequence-gating ([#955](https://github.com/arman-jalili/rigorix-oss/pull/955))
- [Issue #942] Implement PreconditionService — consequence-gating ([#956](https://github.com/arman-jalili/rigorix-oss/pull/956))
- [Issue #943] Implement DispatchGate — consequence-gating ([#957](https://github.com/arman-jalili/rigorix-oss/pull/957))
- [Issue #944] Implement PreconditionFinding — consequence-gating ([#958](https://github.com/arman-jalili/rigorix-oss/pull/958))
- [Issue #945] Implement GatingMode — consequence-gating ([#959](https://github.com/arman-jalili/rigorix-oss/pull/959))
- [Issue #946] Implement CompanionStepObligation — consequence-gating ([#960](https://github.com/arman-jalili/rigorix-oss/pull/960))
- [Issue #947] Implement PreconditionError — consequence-gating ([#961](https://github.com/arman-jalili/rigorix-oss/pull/961))
- [Issue #948] Implement PreconditionSurfaces — consequence-gating ([#962](https://github.com/arman-jalili/rigorix-oss/pull/962))
- [Issue #949] Implement HardeningConfig — consequence-gating ([#963](https://github.com/arman-jalili/rigorix-oss/pull/963))
- [Issue #950] Proofing & CI Enforcement — consequence-gating ([#964](https://github.com/arman-jalili/rigorix-oss/pull/964))
- [Issue #951] Architecture Readiness — consequence-gating ([#965](https://github.com/arman-jalili/rigorix-oss/pull/965))

### Fixed

- #913 OSS-SERVER-SSE-AUTH — gate GET /events ([#919](https://github.com/arman-jalili/rigorix-oss/pull/919))
- Make architecture + canonical workspace- and cwd-aware ([#927](https://github.com/arman-jalili/rigorix-oss/pull/927))
- Re-home R2/R3 contract checks after REL relocations ([#981](https://github.com/arman-jalili/rigorix-oss/pull/981))
- Preserve finding arrays on approval-resume re-emission ([#983](https://github.com/arman-jalili/rigorix-oss/pull/983))

### Docs

- REN-1 rename module doc to precondition.md + refs ([#977](https://github.com/arman-jalili/rigorix-oss/pull/977))

### Internal

- Bump rigorix-verifier to 0.2 (SDK anchored verification) ([#918](https://github.com/arman-jalili/rigorix-oss/pull/918))
- #917 OSS-REFACTOR-TESTS — externalize the 3 in-module test files ([#920](https://github.com/arman-jalili/rigorix-oss/pull/920))
- #916 OSS-REFACTOR-ORCHESTRATOR — split orchestrator_impl.rs ([#921](https://github.com/arman-jalili/rigorix-oss/pull/921))
- Split execution_engine/service_impl.rs (Tier 1 #2) ([#922](https://github.com/arman-jalili/rigorix-oss/pull/922))
- Extract generator.rs scanning helpers (Tier 2 #4) ([#923](https://github.com/arman-jalili/rigorix-oss/pull/923))
- ACT-3 end-to-end composition reachability + evidence ([#976](https://github.com/arman-jalili/rigorix-oss/pull/976))
- REN-2 rename source refs, tests dir, and CI scripts ([#978](https://github.com/arman-jalili/rigorix-oss/pull/978))
- REL-1 relocate R2 GatingMode out of precondition ([#979](https://github.com/arman-jalili/rigorix-oss/pull/979))
- REL-2 relocate R3 companion obligation into requirements ([#980](https://github.com/arman-jalili/rigorix-oss/pull/980))

<details><summary>Issues closed in this release (39)</summary>

- #912 — OSS-ANCHOR-WIRE-E2E: live anchored-path E2E — rigorix-server anchor client ↔ enterprise Execution API (+ demo)
- #913 — OSS-SERVER-SSE-AUTH: gate `GET /events` (fail-closed) or enforce localhost-only
- #914 — OSS-REFACTOR-PROGRAM: 19 files >1000 LOC — validated inventory + risk-ordered sequencing
- #916 — OSS-REFACTOR-ORCHESTRATOR: split orchestrator_impl.rs (4166 LOC)
- #917 — OSS-REFACTOR-TESTS: externalize the 3 in-module test files >1000 LOC (pure move)
- #926 — OSS-VALIDATORS-WORKSPACE: architecture + canonical validators are dead gates (flat-layer / cwd assumption)
- #928 — Epic: consequence-gating
- #929 — Contract Freeze: Define interfaces and contracts
- #930 — Implement Domain Layer (`domain/`) — template
- #931 — Implement Application Layer (`application/`) — template
- #932 — Implement Infrastructure Layer (`infrastructure/`) — template
- #933 — Implement [Component Name] — template
- #934 — Implement [ComponentName] — template
- #935 — Proofing: Validation scripts + CI integration
- #936 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #937 — Epic: consequence-gating
- #938 — Contract Freeze: Define interfaces and contracts
- #939 — Implement Precondition — consequence-gating
- #940 — Implement PreconditionRepository — consequence-gating
- #941 — Implement PreconditionRunner — consequence-gating
- #942 — Implement PreconditionService — consequence-gating
- #943 — Implement DispatchGate — consequence-gating
- #944 — Implement PreconditionFinding — consequence-gating
- #945 — Implement GatingMode — consequence-gating
- #946 — Implement CompanionStepObligation — consequence-gating
- #947 — Implement PreconditionError — consequence-gating
- #948 — Implement PreconditionSurfaces — consequence-gating
- #949 — Implement HardeningConfig — consequence-gating
- #950 — Proofing: Validation scripts + CI integration
- #951 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #966 — Epic: precondition activation + module rename (ADR-017 follow-ups)
- #967 — ACT: PreconditionSetup + ParallelExecutionFactoryConfig wiring
- #968 — ACT: wire precondition setup into composition roots (MCP/CLI/actions/server)
- #969 — ACT: end-to-end reachability test (gate armed from config, refusal + evidence)
- #970 — REN: rename module doc to precondition.md + architecture references
- #971 — REN: update canonical comments, tests dir, and CI script names
- #972 — REL (optional): relocate R2 GatingMode to execution_engine/dag_engine
- #973 — REL (optional): relocate R3 companion-step obligation into sequence_policy
- #982 — Evidence preservation: approval-resume re-emission drops ALL finding arrays (ADR-013/015/017)

</details>

## [1.8.0] - 2026-09-26

[1.8.0]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.8.0

### Added

- #899 OSS-AUDIT-C — ADR-016 Phase C anchored mode ([#908](https://github.com/arman-jalili/rigorix-oss/pull/908))

### Docs

- Close out audit-integrity Phase A–C in the docs ([#910](https://github.com/arman-jalili/rigorix-oss/pull/910))

### Internal

- Catalog parity is a subset, not equality ([#906](https://github.com/arman-jalili/rigorix-oss/pull/906))
- #907 OSS-CATALOG-SUBSET-VERIFIER — adopt the shared subset guard ([#909](https://github.com/arman-jalili/rigorix-oss/pull/909))
- 1.8.0 — ADR-016 Phase C + Phase B ledger ([#911](https://github.com/arman-jalili/rigorix-oss/pull/911))

<details><summary>Issues closed in this release (3)</summary>

- #899 — OSS-AUDIT-C: Audit integrity Phase C — anchored mode (anchor client + AnchoredHistoryAdapter + fail-closed)
- #905 — OSS-CATALOG-SUBSET: the OSS server catalog is a SUBSET of the frozen `rigorix.*` catalog
- #907 — OSS-CATALOG-SUBSET-VERIFIER: adopt `rigorix-verifier::verify_catalog_subset` (drop the inline re-check)

</details>

## [1.7.0] - 2026-09-24

[1.7.0]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.7.0

### Added

- OSS reference execution host skeleton (#888 PR B) ([#892](https://github.com/arman-jalili/rigorix-oss/pull/892))
- GET /events SSE push channel (#888 PR E) ([#894](https://github.com/arman-jalili/rigorix-oss/pull/894))
- ADR-016 Phase A — verify-on-read + local chain + unanchored mode ([#902](https://github.com/arman-jalili/rigorix-oss/pull/902))
- Wire engine event bus → SSE EventHub ([#903](https://github.com/arman-jalili/rigorix-oss/pull/903))

### Fixed

- Repair red main — Docker workspace copy + env-lock test race (+ image build on PRs) ([#896](https://github.com/arman-jalili/rigorix-oss/pull/896))
- Enforce ADR-014 retention coupling at composition ([#901](https://github.com/arman-jalili/rigorix-oss/pull/901))

### Docs

- Audit integrity model — ledger / projection / cache + trust anchor ([#897](https://github.com/arman-jalili/rigorix-oss/pull/897))

### Internal

- Extract host composition into the library (#888 PR A) ([#891](https://github.com/arman-jalili/rigorix-oss/pull/891))
- Method-surface coverage for execution/audit/template (#888 PR C+D) ([#893](https://github.com/arman-jalili/rigorix-oss/pull/893))
- 1.7.0 — audit integrity Phase A, live server events, chain re-emission fix ([#904](https://github.com/arman-jalili/rigorix-oss/pull/904))

<details><summary>Issues closed in this release (4)</summary>

- #888 — OSS-C2: rigorix-server — OSS reference execution host (axum JSON-RPC + SSE)
- #895 — GAP-A-29: ADR-014 retention coupling is unenforced — validate_retention is dead code (no retention config, no pruning caller)
- #898 — OSS-AUDIT-A: Audit integrity Phase A (OSS) — verify-on-read + local chain + local_unanchored mode
- #900 — OSS-SERVER-EVENTS: Wire the engine event bus → server EventHub (live GET /events)

</details>

## [1.6.0] - 2026-09-22

[1.6.0]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.6.0

### Added

- Implement #884 - operator-controlled step requirements (ADR-015) ([#886](https://github.com/arman-jalili/rigorix-oss/pull/886))
- Implement #889 - enterprise policy bundle ingestion + conformance round-trip ([#890](https://github.com/arman-jalili/rigorix-oss/pull/890))

### Docs

- Operator-controlled step requirements ([#885](https://github.com/arman-jalili/rigorix-oss/pull/885))

### Internal

- Cover the R9 step-requirement shapes (ADR-015 AC) ([#887](https://github.com/arman-jalili/rigorix-oss/pull/887))

<details><summary>Issues closed in this release (2)</summary>

- #884 — F-20260921-02 (GAP-A-28): Operator-controlled step requirements (ADR-015)
- #889 — OSS-C5: Engine consumes an enterprise-exported policy bundle — conformance round-trip

</details>

## [1.5.0] - 2026-09-21

[1.5.0]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.5.0

### Added

- Real LLM planning, SSE removal, session handshake, e2e hygiene (#724 #727 #739 #742) ([#762](https://github.com/arman-jalili/rigorix-oss/pull/762))
- Wire RiskClassifier into gate path + fix layering violations (#735 #738) ([#763](https://github.com/arman-jalili/rigorix-oss/pull/763))
- Backend selection in EvaluateInput ([#765](https://github.com/arman-jalili/rigorix-oss/pull/765))
- Governance Mode A — diff analysis + policy evaluation ([#766](https://github.com/arman-jalili/rigorix-oss/pull/766))
- Implement indexer stack — IndexerService + 3 repositories ([#767](https://github.com/arman-jalili/rigorix-oss/pull/767))
- Implement 9 unbuilt repository traits across modules ([#768](https://github.com/arman-jalili/rigorix-oss/pull/768))
- Wire FailureClassifierService into the retry loop ([#769](https://github.com/arman-jalili/rigorix-oss/pull/769))
- Filesystem TemplateRepository in the engine ([#770](https://github.com/arman-jalili/rigorix-oss/pull/770))
- Gap-ledger remainder — A-02/A-20/A-22 + M-09 ADRs + tooling ([#778](https://github.com/arman-jalili/rigorix-oss/pull/778))
- ADR-011 dispatch wiring — ApprovalService at the choke point (opt-in) ([#809](https://github.com/arman-jalili/rigorix-oss/pull/809))
- Approval evidence events + envelope schema (ADR-011) ([#811](https://github.com/arman-jalili/rigorix-oss/pull/811))
- R5 effect-scope oracle — git-diff changed-path oracle + engine hook ([#812](https://github.com/arman-jalili/rigorix-oss/pull/812))
- Production approval binding flip — factory attach + env-driven (ADR-011) ([#813](https://github.com/arman-jalili/rigorix-oss/pull/813))
- Envelope population + boundary identity passthrough (ADR-011) ([#814](https://github.com/arman-jalili/rigorix-oss/pull/814))
- Rigorix_approve_execution surfaces approver identity (ADR-011 R3) ([#815](https://github.com/arman-jalili/rigorix-oss/pull/815))
- Cross-run conflicting-action rules over the signed audit trail ([#872](https://github.com/arman-jalili/rigorix-oss/pull/872))
- Contract-sync conformance — engine output vs rigorix-sdk schemas (F-20260907-01/02) ([#879](https://github.com/arman-jalili/rigorix-oss/pull/879))
- ADR-014 effect-identity matching (value-identity predicate + effect-keyed history) ([#881](https://github.com/arman-jalili/rigorix-oss/pull/881))
- Record the run's /effect_key on the signed envelope (completes ADR-014) ([#882](https://github.com/arman-jalili/rigorix-oss/pull/882))
- Retention validator + catalog drift test + effect-key fixture ([#883](https://github.com/arman-jalili/rigorix-oss/pull/883))

### Changed

- [Issue #700] Contract Freeze: identity — interfaces, DTOs, schemas ([#709](https://github.com/arman-jalili/rigorix-oss/pull/709))
- [Issue #701] Implement IdentityClaim — is_valid, redacted_summary, envelope identity block ([#710](https://github.com/arman-jalili/rigorix-oss/pull/710))
- [Issue #702] Implement IdentitySource — attestation degradation to Unverified (explicit, no error) ([#711](https://github.com/arman-jalili/rigorix-oss/pull/711))
- [Issue #703] Implement IdentityAttestationService — JWKS verification (valid→Verified, tampered→Unverified) ([#712](https://github.com/arman-jalili/rigorix-oss/pull/712))
- [Issue #704] Implement TokenVerifier — complete unit coverage (NullVerifier + JwksVerifier) ([#713](https://github.com/arman-jalili/rigorix-oss/pull/713))
- [Issue #705] Implement IdentityRepository — FileSystemIdentityRepository (atomic write-rename) ([#714](https://github.com/arman-jalili/rigorix-oss/pull/714))
- [Issue #706] Implement IdentityError — recovery semantics + CoreOrchestratorError wiring ([#715](https://github.com/arman-jalili/rigorix-oss/pull/715))
- [Issue #707] Identity Proofing & CI Enforcement — contract + coverage scripts, stage 34 ([#716](https://github.com/arman-jalili/rigorix-oss/pull/716))
- [Issue #708] Architecture Readiness — identity runbook, DR plan, observability, docs sync ([#717](https://github.com/arman-jalili/rigorix-oss/pull/717))
- [Issue #786] Contract Freeze: Define interfaces and contracts — approval contracts frozen ([#798](https://github.com/arman-jalili/rigorix-oss/pull/798))
- [Issue #787] Implement ExecutionIntent — approval ([#799](https://github.com/arman-jalili/rigorix-oss/pull/799))
- [Issue #788] Implement IntentHash — approval ([#800](https://github.com/arman-jalili/rigorix-oss/pull/800))
- [Issue #789] Implement ApprovalRecord — approval ([#801](https://github.com/arman-jalili/rigorix-oss/pull/801))
- [Issue #790] Implement DecisionContext — approval ([#802](https://github.com/arman-jalili/rigorix-oss/pull/802))
- [Issue #791] Implement ScopeViolation — approval ([#803](https://github.com/arman-jalili/rigorix-oss/pull/803))
- [Issue #792] Implement ApprovalService — approval ([#804](https://github.com/arman-jalili/rigorix-oss/pull/804))
- [Issue #793] Implement ApproveInput / ApproveOutput — approval ([#805](https://github.com/arman-jalili/rigorix-oss/pull/805))
- [Issue #794] Implement ApprovalError — approval ([#806](https://github.com/arman-jalili/rigorix-oss/pull/806))
- [Issue #795] Proofing: Validation scripts + CI integration — approval ([#807](https://github.com/arman-jalili/rigorix-oss/pull/807))
- [Issue #796] Architecture Readiness: Runbook, DR, docs, CI enforcement — approval ([#808](https://github.com/arman-jalili/rigorix-oss/pull/808))
- [Issue #820] Contract Freeze: Define interfaces and contracts — auth contracts frozen ([#828](https://github.com/arman-jalili/rigorix-oss/pull/828))
- [Issue #821] Implement AuthService (Application) — ISSUE-AUTH-1 ([#829](https://github.com/arman-jalili/rigorix-oss/pull/829))
- [Issue #822] Implement IdpClient (Infrastructure) — ISSUE-AUTH-2 ([#830](https://github.com/arman-jalili/rigorix-oss/pull/830))
- [Issue #823] Implement KeychainStore (Infrastructure) — ISSUE-AUTH-3 ([#831](https://github.com/arman-jalili/rigorix-oss/pull/831))
- [Issue #824] Implement TokenProvider (Infrastructure) — ISSUE-AUTH-4 ([#832](https://github.com/arman-jalili/rigorix-oss/pull/832))
- [Issue #825] Implement AuthHandler / SSE Auth (Interfaces) — ISSUE-AUTH-5 ([#833](https://github.com/arman-jalili/rigorix-oss/pull/833))
- [Issue #826] Proofing & CI Enforcement — auth contracts ([#834](https://github.com/arman-jalili/rigorix-oss/pull/834))
- [Issue #827] Architecture Readiness — auth runbook, DR plan, docs sync ([#835](https://github.com/arman-jalili/rigorix-oss/pull/835))
- [Issue #838] Contract Freeze: Define interfaces and contracts — sequence-policy contracts frozen ([#853](https://github.com/arman-jalili/rigorix-oss/pull/853))
- [Issue #839] ISSUE-SEQUENCE-POLICY-1: Implement SequenceRule — TOML parse + round trip ([#854](https://github.com/arman-jalili/rigorix-oss/pull/854))
- [Issue #840] ISSUE-SEQUENCE-POLICY-2: Implement SequencePolicyService — evaluate_plan/evaluate_prefix ([#855](https://github.com/arman-jalili/rigorix-oss/pull/855))
- [Issue #841] ISSUE-SEQUENCE-POLICY-3: Implement SequencePolicyError — close acceptance ([#856](https://github.com/arman-jalili/rigorix-oss/pull/856))
- [Issue #842] ISSUE-SEQUENCE-POLICY-4: Implement StepPredicate matching ([#857](https://github.com/arman-jalili/rigorix-oss/pull/857))
- [Issue #843] ISSUE-SEQUENCE-POLICY-5: Implement Matcher — windowed matching + determinism ([#858](https://github.com/arman-jalili/rigorix-oss/pull/858))
- [Issue #844] ISSUE-SEQUENCE-POLICY-6: Orchestrator R2 — plan-time promote/deny gate ([#859](https://github.com/arman-jalili/rigorix-oss/pull/859))
- [Issue #845] ISSUE-SEQUENCE-POLICY-7: MCP validate_plan structured sequence findings ([#860](https://github.com/arman-jalili/rigorix-oss/pull/860))
- [Issue #846] ISSUE-SEQUENCE-POLICY-8: Execution Engine R3 run-time prefix gate ([#861](https://github.com/arman-jalili/rigorix-oss/pull/861))
- [Issue #847] ISSUE-SEQUENCE-POLICY-9: Fail-closed corrupt config refuses plan ([#862](https://github.com/arman-jalili/rigorix-oss/pull/862))
- [Issue #848] ISSUE-SEQUENCE-POLICY-10: Fail-open-absent — run executes unchanged ([#863](https://github.com/arman-jalili/rigorix-oss/pull/863))
- [Issue #849] ISSUE-SEQUENCE-POLICY-11: Audit R6 — envelope events + redacted summaries ([#864](https://github.com/arman-jalili/rigorix-oss/pull/864))
- [Issue #850] ISSUE-SEQUENCE-POLICY-12: Permission R5 — deny .rigorix/** agent writes by default ([#865](https://github.com/arman-jalili/rigorix-oss/pull/865))
- [Issue #851] Proofing & CI enforcement: sequence-policy ([#866](https://github.com/arman-jalili/rigorix-oss/pull/866))
- [Issue #852] Architecture Readiness: runbook, DR, observability, docs — sequence-policy ([#867](https://github.com/arman-jalili/rigorix-oss/pull/867))

### Fixed

- Exec-engine integrity — unknown-tool/missing-node failures, config_override, hydrate started_at (#718 #719 #720 #750) ([#759](https://github.com/arman-jalili/rigorix-oss/pull/759))
- Hooks — pipe deadlock + PreToolUse/PostToolUse in parallel dispatch (#721 #722) ([#760](https://github.com/arman-jalili/rigorix-oss/pull/760))
- Audit evidence — full-envelope HMAC, lifecycle events, degraded marker (#723 #755 #734 #752) ([#761](https://github.com/arman-jalili/rigorix-oss/pull/761))
- Make the conventions actually pass — CI red since #773 gated them ([#784](https://github.com/arman-jalili/rigorix-oss/pull/784))
- Restore guardian-manifest.json tracking ([#797](https://github.com/arman-jalili/rigorix-oss/pull/797))
- Atomic call-limit check — concurrent reserve() could over-commit ([#810](https://github.com/arman-jalili/rigorix-oss/pull/810))
- Wire the evidence producers — ApprovalRecorded + ScopeViolationRecorded now publish ([#816](https://github.com/arman-jalili/rigorix-oss/pull/816))
- Cargo fmt the merged approval-wiring lines (mcp/cli/actions) ([#817](https://github.com/arman-jalili/rigorix-oss/pull/817))
- Coverage.sh --lcov produced an empty percentage + wrong output dir ([#836](https://github.com/arman-jalili/rigorix-oss/pull/836))
- Scope EngineFacade method count to the trait impl region ([#868](https://github.com/arman-jalili/rigorix-oss/pull/868))
- Runtime wiring for sequence-policy + auth epics; workspace 1.4.0 ([#869](https://github.com/arman-jalili/rigorix-oss/pull/869))
- IdpConfig accepts loopback HTTP for local mock IdPs ([#870](https://github.com/arman-jalili/rigorix-oss/pull/870))
- Sign envelopes + template-level history + shared event bus ([#873](https://github.com/arman-jalili/rigorix-oss/pull/873))
- Per-run drain windows + ADR local-validation acceptance ([#874](https://github.com/arman-jalili/rigorix-oss/pull/874))

### Docs

- Reconcile README/HOW/AGENTS/ADR drift with the code (#743 #745 #747 #754) ([#772](https://github.com/arman-jalili/rigorix-oss/pull/772))
- Freeze SDK + server-mode strategy (2026-09-06) ([#875](https://github.com/arman-jalili/rigorix-oss/pull/875))
- Catalog design frozen (rigorix-sdk ADR-0001) ([#880](https://github.com/arman-jalili/rigorix-oss/pull/880))

### Internal

- Replace blocking std IO on the async runtime — tokio::fs + process timeouts ([#764](https://github.com/arman-jalili/rigorix-oss/pull/764))
- Test-hardening: TDD stub correction, state_persistence suite, live generator, adversarial tests (#741 #753 #748 #740) ([#771](https://github.com/arman-jalili/rigorix-oss/pull/771))
- Make proofing gate + reconcile stale claims ([#773](https://github.com/arman-jalili/rigorix-oss/pull/773))
- Repo hygiene — .gitignore repair, untrack runtime state + demo media ([#774](https://github.com/arman-jalili/rigorix-oss/pull/774))
- Typed errors instead of panics on the evidence path ([#775](https://github.com/arman-jalili/rigorix-oss/pull/775))
- Wire real coverage measurement into CI ([#779](https://github.com/arman-jalili/rigorix-oss/pull/779))
- Remove 39 heuristic *_coverage.sh scripts — superseded by real coverage ([#780](https://github.com/arman-jalili/rigorix-oss/pull/780))
- L-08 global unwrap pass — 105 production sites → typed errors ([#781](https://github.com/arman-jalili/rigorix-oss/pull/781))
- M-15 canonicalize ExecutionState node-state persistence ([#782](https://github.com/arman-jalili/rigorix-oss/pull/782))
- Release prep — bump crates to 1.3.0 ([#783](https://github.com/arman-jalili/rigorix-oss/pull/783))
- Debug build by default — --release becomes opt-in ([#818](https://github.com/arman-jalili/rigorix-oss/pull/818))

<details><summary>Issues closed in this release (94)</summary>

- #699 — Epic: identity
- #700 — Contract Freeze: Define interfaces and contracts
- #701 — Implement IdentityClaim — identity
- #702 — Implement IdentitySource — identity
- #703 — Implement IdentityAttestationService — identity
- #704 — Implement TokenVerifier — identity
- #705 — Implement IdentityRepository — identity
- #706 — Implement IdentityError — identity
- #707 — Proofing: Validation scripts + CI integration
- #708 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #718 — [GAP-A-01] unknown tool must fail, not report success
- #719 — [GAP-A-02] missing graph/node must fail, not return placeholder
- #720 — [GAP-A-03] config_override must be applied or removed
- #721 — [GAP-A-04] hook-runner subprocess pipe deadlock
- #722 — [GAP-A-05] wire PreToolUse/PostToolUse hooks into parallel dispatch
- #723 — [GAP-A-06] envelope HMAC must cover the full canonical payload
- #724 — [GAP-A-07] wire real LLM planning into MCP build_real_engine
- #725 — [GAP-A-08] implement governance action mode (Mode A)
- #726 — [GAP-A-09] budget accounting atomicity + production RAII guard
- #727 — [GAP-A-10] implement SSE transport or drop the flag
- #728 — [GAP-A-11] implement parsed-but-unread config flags
- #729 — [GAP-A-12] replace blocking std IO on the async runtime
- #730 — [GAP-A-13] add backend selection to scored_evaluation API
- #731 — [GAP-A-14] enforce time limits + prove enforcement blocks
- #732 — [GAP-A-15] implement repo_engine indexer stack (4 traits)
- #733 — [GAP-A-16] implement + wire ~10 repository traits
- #734 — [GAP-A-17] wire AuditEvent emission
- #735 — [GAP-A-18] connect RiskClassifier into risk-gating path
- #736 — [GAP-A-19] wire FailureClassifierService into retry loop
- #737 — [GAP-A-20] implement filesystem TemplateRepository in engine
- #738 — [GAP-A-21] fix 2 domain->application layering violations
- #739 — [GAP-A-22] wire session creation into MCP initialize handshake
- #740 — [GAP-A-23] adversarial tests for enforcement-critical paths
- #741 — [GAP-A-24] remove or convert 24 inert assert(false) stubs
- #742 — [GAP-A-25] mcp e2e: shared helpers, polling, tempdirs
- #743 — [GAP-A-26] fix binary name mismatch (rigorix vs rigorix-cli)
- #744 — [GAP-A-27] fix stale claims; make CI proofing actually gate
- #745 — [GAP-A-28] reconcile crate/module count drift
- #746 — [GAP-A-29] repo hygiene: .gitignore, .mov, committed state
- #747 — [GAP-A-30] fix misc doc drift (badge, SECURITY, comment, crypto versions)
- #748 — [GAP-H-03] planning: add live TemplateGenerator tests (Claude)
- #749 — [GAP-H-07] approve_node must enforce the requires_approval gate
- #750 — [GAP-H-08] hydrate_execution must preserve persisted started_at
- #751 — [GAP-L-08] reduce unwrap/expect/panic on dispatch and evidence paths
- #752 — [GAP-L-09] verify git_commit/git_branch population in audit envelope
- #753 — [GAP-M-01] state_persistence: add dedicated test file
- #754 — [GAP-M-09] docs: reconcile ADR statuses with implementation
- #755 — [GAP-M-12] envelope signing must be required for approval-bearing runs
- #756 — [GAP-M-13] wire planning_prompt_content capture (or decision_context reuse)
- #757 — [GAP-M-14] approval/evidence event-publish failures must be observable
- #758 — [GAP-M-15] consolidate ExecutionState dual node-state persistence
- #776 — [GAP-M-12] require signing for approval-bearing audit runs; add evidence: degraded marker
- #777 — [GAP-L-08] global unwrap/expect/panic elimination backlog (beyond dispatch/evidence path)
- #785 — Epic: approval
- #786 — Contract Freeze: Define interfaces and contracts
- #787 — Implement ExecutionIntent — approval
- #788 — Implement IntentHash — approval
- #789 — Implement ApprovalRecord — approval
- #790 — Implement DecisionContext — approval
- #791 — Implement ScopeViolation — approval
- #792 — Implement ApprovalService — approval
- #793 — Implement ApproveInput / ApproveOutput — approval
- #794 — Implement ApprovalError — approval
- #795 — Proofing: Validation scripts + CI integration
- #796 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #819 — Epic: auth
- #820 — Contract Freeze: Define interfaces and contracts
- #821 — AuthService (Application): Orchestrates the identity lifecycle: login (device flow), refresh, status, logou
- #822 — IdpClient (Infrastructure): OIDC device flow client for any IdP the dev/org configures
- #823 — KeychainStore (Infrastructure): Long-lived credential custody — the refresh token lives HERE, never in config fi
- #824 — TokenProvider (Infrastructure): Short-TTL access token custody in-memory — what the agent-visible surface can pr
- #825 — AuthHandler / SSE Auth (Interfaces): MCP tool handlers + optional SSE transport gate
- #826 — Proofing: Validation scripts + CI integration
- #827 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #837 — Epic: sequence-policy
- #838 — Contract Freeze: Define interfaces and contracts
- #839 — Implement SequenceRule — sequence-policy
- #840 — Implement SequencePolicyService — sequence-policy
- #841 — Implement SequencePolicyError — sequence-policy
- #842 — Implement StepPredicate — sequence-policy
- #843 — Implement Matcher — sequence-policy
- #844 — Implement Orchestrator (R2) — sequence-policy
- #845 — Implement MCP surface — sequence-policy
- #846 — Implement Execution Engine (R3) — sequence-policy
- #847 — Implement Fail-closed — sequence-policy
- #848 — Implement Fail-open-absent — sequence-policy
- #849 — Implement Audit (R6) — sequence-policy
- #850 — Implement Permission (R5) — sequence-policy
- #851 — Proofing: Validation scripts + CI integration
- #852 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #871 — R7: cross-run conflicting-action rules — audit trail as policy input (sequence-policy module)
- #876 — F-20260907-01: [rigorix-oss] Envelope-v2 conformance — engine output vs rigorix-sdk schemas + real signed fixtures
- #877 — F-20260907-02: [rigorix-oss] Policy/claims conformance — engine types vs rigorix-sdk policy.json + claims.json v1
- #878 — F-20260907-05: [rigorix-oss] Identity gate for consequential runs + principal hygiene (unauthenticated seat-mutation bypass)

</details>

## [1.2.0] - 2026-08-21

[1.2.0]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.2.0

## [1.1.0] - 2026-08-06

[1.1.0]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.1.0

### Added

- Contract freeze — all interfaces defined ([#695](https://github.com/arman-jalili/rigorix-oss/pull/695))
- Domain layer implementation ([#696](https://github.com/arman-jalili/rigorix-oss/pull/696))
- Batch — all pre-implemented components ([#697](https://github.com/arman-jalili/rigorix-oss/pull/697))
- Implement all remaining components ([#698](https://github.com/arman-jalili/rigorix-oss/pull/698))

<details><summary>Issues closed in this release (22)</summary>

- #673 — Epic: scored-evaluation
- #674 — Contract Freeze: Define interfaces and contracts
- #675 — Implement Domain Layer (`domain/`) — scored-evaluation
- #676 — Implement Application Layer (`application/`) — scored-evaluation
- #677 — Implement Infrastructure Layer (`infrastructure/`) — scored-evaluation
- #678 — Implement ScoredEvaluationNode — scored-evaluation
- #679 — Implement Rubric — scored-evaluation
- #680 — Implement ScoringResult — scored-evaluation
- #681 — Implement ScoringBackend (Trait) — scored-evaluation
- #682 — Implement ScoredEvaluationEvent — scored-evaluation
- #683 — Implement ScoredEvaluationError — scored-evaluation
- #684 — Implement ScoredEvaluationService — scored-evaluation
- #685 — Implement EvaluateInput / EvaluateOutput — scored-evaluation
- #686 — Implement MCPBackend — scored-evaluation
- #687 — Implement HTTPBackend — scored-evaluation
- #688 — Implement LocalBackend — scored-evaluation
- #689 — Implement ScoreDimension — scored-evaluation
- #690 — Implement ScoringBackend — scored-evaluation
- #691 — Implement ScoreAbove policy condition — scored-evaluation
- #692 — Implement ScoreBelow policy condition — scored-evaluation
- #693 — Proofing: Validation scripts + CI integration
- #694 — Architecture Readiness: Runbook, DR, docs, CI enforcement

</details>

## [1.0.0] - 2026-07-14

[1.0.0]: https://github.com/arman-jalili/rigorix-oss/releases/tag/v1.0.0

### Added

- Implement ConfigService with multi-source loading ([#8](https://github.com/arman-jalili/rigorix-oss/pull/8))
- Implement SecretService with env var loading ([#9](https://github.com/arman-jalili/rigorix-oss/pull/9))
- Add configuration proofing CI scripts ([#10](https://github.com/arman-jalili/rigorix-oss/pull/10))
- Architecture readiness — docs, changelog, proofing ([#11](https://github.com/arman-jalili/rigorix-oss/pull/11))
- Contract freeze for audit module ([#17](https://github.com/arman-jalili/rigorix-oss/pull/17))
- AuditEnvelope implementation ([#18](https://github.com/arman-jalili/rigorix-oss/pull/18))
- Proofing validation scripts + CI integration for audit ([#19](https://github.com/arman-jalili/rigorix-oss/pull/19))
- Architecture readiness for audit module ([#20](https://github.com/arman-jalili/rigorix-oss/pull/20))
- Contract freeze for failure-classification ([#39](https://github.com/arman-jalili/rigorix-oss/pull/39))
- Implement FailureType classification services ([#40](https://github.com/arman-jalili/rigorix-oss/pull/40))
- Implement RetryStrategy with full integration tests ([#41](https://github.com/arman-jalili/rigorix-oss/pull/41))
- Implement classify_failure() free function ([#42](https://github.com/arman-jalili/rigorix-oss/pull/42))
- Add failure-classification proofing scripts + CI integration ([#43](https://github.com/arman-jalili/rigorix-oss/pull/43))
- Architecture readiness for failure-classification module ([#44](https://github.com/arman-jalili/rigorix-oss/pull/44))
- Contract freeze enforcement module ([#62](https://github.com/arman-jalili/rigorix-oss/pull/62))
- Implement EnforcementConfig with preset builders and validation ([#63](https://github.com/arman-jalili/rigorix-oss/pull/63))
- Implement ExecutionEnforcer with runtime enforcement ([#64](https://github.com/arman-jalili/rigorix-oss/pull/64))
- Create enforcement proofing CI scripts ([#65](https://github.com/arman-jalili/rigorix-oss/pull/65))
- Architecture readiness for enforcement module ([#66](https://github.com/arman-jalili/rigorix-oss/pull/66))
- Freeze contracts for budget-tracking epic (LlmBudget, LlmBudgetReservation) ([#73](https://github.com/arman-jalili/rigorix-oss/pull/73))
- Implement LlmBudget and LlmBudgetReservation ([#74](https://github.com/arman-jalili/rigorix-oss/pull/74))
- Add proofing scripts and CI integration for budget-tracking ([#75](https://github.com/arman-jalili/rigorix-oss/pull/75))
- Architecture readiness for budget-tracking (runbook, DR plan, docs) ([#76](https://github.com/arman-jalili/rigorix-oss/pull/76))
- Contract freeze risk-gating module (#issue-contract-freeze) ([#95](https://github.com/arman-jalili/rigorix-oss/pull/95))
- Implement RiskClassifier component ([#96](https://github.com/arman-jalili/rigorix-oss/pull/96))
- Complete RiskLevel domain entity with comprehensive tests ([#97](https://github.com/arman-jalili/rigorix-oss/pull/97))
- Complete RiskConfig domain entity with comprehensive tests ([#98](https://github.com/arman-jalili/rigorix-oss/pull/98))
- Add risk-gating proofing scripts and CI stage ([#99](https://github.com/arman-jalili/rigorix-oss/pull/99))
- Architecture readiness for risk-gating epic ([#100](https://github.com/arman-jalili/rigorix-oss/pull/100))
- Contract freeze — dag-engine interfaces and DTOs ([#118](https://github.com/arman-jalili/rigorix-oss/pull/118))
- Implement TaskGraph #114 — topo sort, cycle detection, ready queue ([#119](https://github.com/arman-jalili/rigorix-oss/pull/119))
- Implement ExecutionPolicyService #115 — retry decisions, backoff, validation ([#120](https://github.com/arman-jalili/rigorix-oss/pull/120))
- Add dag-engine proofing scripts #116 — contract check, coverage, CI ([#121](https://github.com/arman-jalili/rigorix-oss/pull/121))
- Architecture readiness #117 — runbook, DR plan, doc sync ([#122](https://github.com/arman-jalili/rigorix-oss/pull/122))
- Contract freeze for tool-system ([#129](https://github.com/arman-jalili/rigorix-oss/pull/129))
- Implement Tool Trait concrete tools ([#130](https://github.com/arman-jalili/rigorix-oss/pull/130))
- Implement TemplateParser ([#131](https://github.com/arman-jalili/rigorix-oss/pull/131))
- Implement TemplateEngine ([#132](https://github.com/arman-jalili/rigorix-oss/pull/132))
- Proofing scripts ([#133](https://github.com/arman-jalili/rigorix-oss/pull/133))
- Architecture-readiness for template-system ([#134](https://github.com/arman-jalili/rigorix-oss/pull/134))
- Implement ToolRegistry ([#135](https://github.com/arman-jalili/rigorix-oss/pull/135))
- Tool-system proofing scripts and architecture-readiness (#127, #128) ([#136](https://github.com/arman-jalili/rigorix-oss/pull/136))
- Freeze template-generation contracts (TemplateGenerator, generation service, symbol validation) ([#167](https://github.com/arman-jalili/rigorix-oss/pull/167))
- Implement TemplateGenerator trait with comprehensive tests ([#168](https://github.com/arman-jalili/rigorix-oss/pull/168))
- Implement ClaudeTemplateGenerator with Anthropic Messages API ([#169](https://github.com/arman-jalili/rigorix-oss/pull/169))
- Implement Phase 3 Symbol Validation service ([#170](https://github.com/arman-jalili/rigorix-oss/pull/170))
- Verify planning-pipeline proofing scripts are complete ([#171](https://github.com/arman-jalili/rigorix-oss/pull/171))
- Verify architecture readiness for planning-pipeline ([#172](https://github.com/arman-jalili/rigorix-oss/pull/172))
- Freeze CoreOrchestratorError and ExecutionError contracts ([#191](https://github.com/arman-jalili/rigorix-oss/pull/191))
- Add error-handling proofing scripts and CI stage ([#192](https://github.com/arman-jalili/rigorix-oss/pull/192))
- Architecture readiness for error-handling module ([#193](https://github.com/arman-jalili/rigorix-oss/pull/193))
- Implement ParallelExecutor — concurrent DAG execution with retry ([#200](https://github.com/arman-jalili/rigorix-oss/pull/200))
- Implement Retry Logic — inline retry loop and factory wiring ([#201](https://github.com/arman-jalili/rigorix-oss/pull/201))
- Add execution-engine proofing scripts and CI stage ([#202](https://github.com/arman-jalili/rigorix-oss/pull/202))
- Architecture readiness for execution-engine — runbook, DR plan, docs ([#203](https://github.com/arman-jalili/rigorix-oss/pull/203))
- Extract template_generation into standalone Clean Architecture module ([#205](https://github.com/arman-jalili/rigorix-oss/pull/205))
- EPIC-002 — Architecture & Code Quality (issues #207-#210) ([#221](https://github.com/arman-jalili/rigorix-oss/pull/221))
- EPIC-001 — Observability Foundation (issues #211-#214) ([#222](https://github.com/arman-jalili/rigorix-oss/pull/222))
- EPIC-003 — Testing Hardening (issues #215-#217) ([#223](https://github.com/arman-jalili/rigorix-oss/pull/223))
- Freeze CLI boundary contracts (Issue #236) ([#240](https://github.com/arman-jalili/rigorix-oss/pull/240))
- CLI foundation scaffold — config, tracing, signals (Issue #237) ([#241](https://github.com/arman-jalili/rigorix-oss/pull/241))
- CLI proofing scripts — contracts, coverage, CI integration (Issue #238) ([#242](https://github.com/arman-jalili/rigorix-oss/pull/242))
- Architecture readiness — runbook, DR plan, docs (Issue #239) ([#243](https://github.com/arman-jalili/rigorix-oss/pull/243))
- Issue 1.2 — Configuration Loading ([#249](https://github.com/arman-jalili/rigorix-oss/pull/249))
- Issue #247 — Proofing scripts for configuration module ([#250](https://github.com/arman-jalili/rigorix-oss/pull/250))
- Issue #248 — Architecture Readiness for configuration module ([#251](https://github.com/arman-jalili/rigorix-oss/pull/251))
- Issue #255 — Observability proofing scripts ([#257](https://github.com/arman-jalili/rigorix-oss/pull/257))
- Issue #256 — Observability architecture readiness ([#258](https://github.com/arman-jalili/rigorix-oss/pull/258))
- Contract freeze for templates module (Issue #266) ([#270](https://github.com/arman-jalili/rigorix-oss/pull/270))
- Proofing scripts + CI integration for templates module (Issue #268) ([#271](https://github.com/arman-jalili/rigorix-oss/pull/271))
- Architecture readiness for templates module (Issue #269) ([#272](https://github.com/arman-jalili/rigorix-oss/pull/272))
- Contract freeze for cancellation module ([#278](https://github.com/arman-jalili/rigorix-oss/pull/278))
- Proofing scripts + CI integration for cancellation module (Issue #276) ([#279](https://github.com/arman-jalili/rigorix-oss/pull/279))
- Architecture readiness for cancellation module (Issue #277) ([#280](https://github.com/arman-jalili/rigorix-oss/pull/280))
- Contract freeze for configuration module ([#286](https://github.com/arman-jalili/rigorix-oss/pull/286))
- Architecture readiness for configuration module (Issue #285) ([#287](https://github.com/arman-jalili/rigorix-oss/pull/287))
- Contract freeze for observability module ([#293](https://github.com/arman-jalili/rigorix-oss/pull/293))
- Architecture readiness for observability module (Issue #292) ([#294](https://github.com/arman-jalili/rigorix-oss/pull/294))
- Contract freeze for cli-boundary module ([#300](https://github.com/arman-jalili/rigorix-oss/pull/300))
- Architecture readiness for cli-boundary module (Issue #299) ([#301](https://github.com/arman-jalili/rigorix-oss/pull/301))
- Contract freeze for template-generation module ([#307](https://github.com/arman-jalili/rigorix-oss/pull/307))
- Proofing + architecture readiness for template-generation module ([#308](https://github.com/arman-jalili/rigorix-oss/pull/308))
- Contract freeze for planning-pipeline module ([#314](https://github.com/arman-jalili/rigorix-oss/pull/314))
- Proofing + architecture readiness for planning-pipeline module ([#315](https://github.com/arman-jalili/rigorix-oss/pull/315))
- Contract freeze for execution-engine module ([#321](https://github.com/arman-jalili/rigorix-oss/pull/321))
- Proofing + architecture readiness for execution-engine ([#322](https://github.com/arman-jalili/rigorix-oss/pull/322))
- Contract freeze for state-persistence module ([#328](https://github.com/arman-jalili/rigorix-oss/pull/328))
- Proofing + architecture readiness for state-persistence ([#329](https://github.com/arman-jalili/rigorix-oss/pull/329))
- Contract freeze for event-system module ([#335](https://github.com/arman-jalili/rigorix-oss/pull/335))
- Proofing + architecture readiness for event-system ([#336](https://github.com/arman-jalili/rigorix-oss/pull/336))
- Contract freeze for cli-boundary module ([#362](https://github.com/arman-jalili/rigorix-oss/pull/362))
- Implement CliParser ([#363](https://github.com/arman-jalili/rigorix-oss/pull/363))
- Implement cli-boundary components (dispatcher, config, signal, output, orchestrator) ([#364](https://github.com/arman-jalili/rigorix-oss/pull/364))
- Proofing and architecture readiness for cli-boundary ([#365](https://github.com/arman-jalili/rigorix-oss/pull/365))
- Contract freeze for tui module ([#378](https://github.com/arman-jalili/rigorix-oss/pull/378))
- Implement tui components (render loop, views, input) ([#379](https://github.com/arman-jalili/rigorix-oss/pull/379))
- Real tui implementation (widgets, keymap, full views) ([#380](https://github.com/arman-jalili/rigorix-oss/pull/380))
- Full view implementations — no more empty views ([#381](https://github.com/arman-jalili/rigorix-oss/pull/381))
- Architecture readiness for tui module ([#383](https://github.com/arman-jalili/rigorix-oss/pull/383))
- Full engine wiring — all 7 sub-services connected ([#384](https://github.com/arman-jalili/rigorix-oss/pull/384))
- Llm models config — models.json support like pi agent ([#385](https://github.com/arman-jalili/rigorix-oss/pull/385))
- Wire CodeGraphService into orchestrator + add module_deps to RepoContext ([#403](https://github.com/arman-jalili/rigorix-oss/pull/403))
- Adopt compact format, targeted context, skip-when-known patterns ([#404](https://github.com/arman-jalili/rigorix-oss/pull/404))
- Wire final two connections — orchestrator builds CodeGraph, pipeline injects module_deps ([#405](https://github.com/arman-jalili/rigorix-oss/pull/405))
- Async execution engine, progress events, TUI EventBridge ([#407](https://github.com/arman-jalili/rigorix-oss/pull/407))
- Tree-sitter anchored file_patch tool ([#408](https://github.com/arman-jalili/rigorix-oss/pull/408))
- Hooks module — contract freeze, implementation, and proofing ([#418](https://github.com/arman-jalili/rigorix-oss/pull/418))
- Hooks proofing scripts and CI stage integration ([#419](https://github.com/arman-jalili/rigorix-oss/pull/419))
- Hooks architecture readiness — runbook, DR plan, docs ([#420](https://github.com/arman-jalili/rigorix-oss/pull/420))
- Hooks proofing scripts and CI stage integration ([#421](https://github.com/arman-jalili/rigorix-oss/pull/421))
- Hooks architecture readiness — runbook, DR plan, docs ([#422](https://github.com/arman-jalili/rigorix-oss/pull/422))
- Implement EditFileTool — exact-string file editing ([#433](https://github.com/arman-jalili/rigorix-oss/pull/433))
- Enhance ReadFileTool with offset/limit, binary detection, size limits ([#434](https://github.com/arman-jalili/rigorix-oss/pull/434))
- Implement SyntaxGate — post-edit tree-sitter syntax verification ([#435](https://github.com/arman-jalili/rigorix-oss/pull/435))
- Add code-generation proofing scripts and CI stage ([#436](https://github.com/arman-jalili/rigorix-oss/pull/436))
- Architecture readiness for code-generation module ([#437](https://github.com/arman-jalili/rigorix-oss/pull/437))
- Contract freeze for recovery-recipes module ([#447](https://github.com/arman-jalili/rigorix-oss/pull/447))
- Implement recovery-recipes components (#440-#446) ([#448](https://github.com/arman-jalili/rigorix-oss/pull/448))
- Contract freeze for quality-gates module (#449, #450) ([#456](https://github.com/arman-jalili/rigorix-oss/pull/456))
- Implement quality-gates components (#451-#455) ([#457](https://github.com/arman-jalili/rigorix-oss/pull/457))
- Freeze policy-engine public interfaces and contracts ([#478](https://github.com/arman-jalili/rigorix-oss/pull/478))
- Implement policy-engine core services (#471-#475) ([#479](https://github.com/arman-jalili/rigorix-oss/pull/479))
- Add policy-engine proofing scripts and architecture readiness docs (#476, #477) ([#480](https://github.com/arman-jalili/rigorix-oss/pull/480))
- Contract Freeze — llm-step interfaces and contracts ([#488](https://github.com/arman-jalili/rigorix-oss/pull/488))
- Implement LlmGenerateNode — LLM generation node for DAG execution ([#489](https://github.com/arman-jalili/rigorix-oss/pull/489))
- Implement LlmStepContext — source context and failure analysis for LLM generation ([#490](https://github.com/arman-jalili/rigorix-oss/pull/490))
- Implement LlmStepService — full integration of LLM generation pipeline ([#491](https://github.com/arman-jalili/rigorix-oss/pull/491))
- Add proofing and CI enforcement scripts for llm-step module ([#492](https://github.com/arman-jalili/rigorix-oss/pull/492))
- Architecture readiness for llm-step — runbook, DR plan, observability ([#493](https://github.com/arman-jalili/rigorix-oss/pull/493))
- Contract freeze for failure-parser epic ([#502](https://github.com/arman-jalili/rigorix-oss/pull/502))
- Implement TemplateFailure domain model and service ([#503](https://github.com/arman-jalili/rigorix-oss/pull/503))
- Implement FailureParserService with fix suggestion generation ([#504](https://github.com/arman-jalili/rigorix-oss/pull/504))
- Implement TypeScript Parser for tsc output ([#505](https://github.com/arman-jalili/rigorix-oss/pull/505))
- Implement FixSuggestionServiceImpl with symbol matching ([#506](https://github.com/arman-jalili/rigorix-oss/pull/506))
- Add CI proofing scripts for failure-parser ([#507](https://github.com/arman-jalili/rigorix-oss/pull/507))
- Architecture readiness for failure-parser epic ([#508](https://github.com/arman-jalili/rigorix-oss/pull/508))
- Freeze contracts for plan-validation module ([#517](https://github.com/arman-jalili/rigorix-oss/pull/517))
- Implement ValidationLoop Config, State, Service, and ContextAugmenter (#511 #512 #513 #514) ([#518](https://github.com/arman-jalili/rigorix-oss/pull/518))
- Proofing scripts, runbook, and DR plan for plan-validation (#515 #516) ([#519](https://github.com/arman-jalili/rigorix-oss/pull/519))
- Contract freeze for action-input epic ([#529](https://github.com/arman-jalili/rigorix-oss/pull/529))
- Implement ActionInputs parsing ([#530](https://github.com/arman-jalili/rigorix-oss/pull/530))
- Implement InputParser with integration tests ([#531](https://github.com/arman-jalili/rigorix-oss/pull/531))
- Implement CommentParser ([#532](https://github.com/arman-jalili/rigorix-oss/pull/532))
- Implement CiDetector ([#533](https://github.com/arman-jalili/rigorix-oss/pull/533))
- Implement ConfigLoader ([#534](https://github.com/arman-jalili/rigorix-oss/pull/534))
- Action-input proofing scripts ([#535](https://github.com/arman-jalili/rigorix-oss/pull/535))
- Architecture readiness for action-input ([#536](https://github.com/arman-jalili/rigorix-oss/pull/536))
- Contract freeze for security-config epic ([#546](https://github.com/arman-jalili/rigorix-oss/pull/546))
- Implement ForkDetector ([#547](https://github.com/arman-jalili/rigorix-oss/pull/547))
- Implement SecretMasker, TokenValidator, UrlAllowlist, HmacSigner (#540-#543) ([#548](https://github.com/arman-jalili/rigorix-oss/pull/548))
- Proofing & architecture readiness for security-config (#544-#545) ([#549](https://github.com/arman-jalili/rigorix-oss/pull/549))
- Architecture readiness for security-config ([#550](https://github.com/arman-jalili/rigorix-oss/pull/550))
- Contract freeze for diff-analyzer module ([#560](https://github.com/arman-jalili/rigorix-oss/pull/560))
- Implement diff-analyzer components (#553 #554 #555 #556 #557) ([#561](https://github.com/arman-jalili/rigorix-oss/pull/561))
- Proofing scripts for diff-analyzer ([#562](https://github.com/arman-jalili/rigorix-oss/pull/562))
- Architecture readiness for diff-analyzer ([#563](https://github.com/arman-jalili/rigorix-oss/pull/563))
- Freeze contracts for all components ([#573](https://github.com/arman-jalili/rigorix-oss/pull/573))
- Implement policy-evaluator components (PolicyDocument, PolicyRule, PolicyLoader, PolicyEvaluator, OrgPolicyMerger) ([#574](https://github.com/arman-jalili/rigorix-oss/pull/574))
- Proofing scripts, runbook, DR plan for policy-evaluator ([#575](https://github.com/arman-jalili/rigorix-oss/pull/575))
- Implement OutputFormatter — top-level output orchestrator ([#584](https://github.com/arman-jalili/rigorix-oss/pull/584))
- Implement AnnotationWriter — GitHub workflow annotations ([#585](https://github.com/arman-jalili/rigorix-oss/pull/585))
- Implement StepSummaryWriter — markdown step summaries ([#586](https://github.com/arman-jalili/rigorix-oss/pull/586))
- Add action-output proofing scripts and CI stage ([#587](https://github.com/arman-jalili/rigorix-oss/pull/587))
- Action-output epic — all 5 components implemented (57 tests) ([#588](https://github.com/arman-jalili/rigorix-oss/pull/588))
- Contract freeze for action-entrypoint module ([#619](https://github.com/arman-jalili/rigorix-oss/pull/619))
- Implement ActionRouter for action-entrypoint ([#620](https://github.com/arman-jalili/rigorix-oss/pull/620))
- Implement ActionContext for action-entrypoint ([#621](https://github.com/arman-jalili/rigorix-oss/pull/621))
- Implement ActionMode for action-entrypoint ([#622](https://github.com/arman-jalili/rigorix-oss/pull/622))
- Add proofing scripts for action-entrypoint module ([#623](https://github.com/arman-jalili/rigorix-oss/pull/623))
- Mcp-server contract freeze + implementation + proofing + readiness ([#630](https://github.com/arman-jalili/rigorix-oss/pull/630))
- Freeze execution-tools contracts — interfaces, DTOs, events, schemas ([#639](https://github.com/arman-jalili/rigorix-oss/pull/639))
- Implement execution-tools — EngineFacade, handlers, tests ([#640](https://github.com/arman-jalili/rigorix-oss/pull/640))
- Execution-tools proofing and architecture readiness ([#641](https://github.com/arman-jalili/rigorix-oss/pull/641))
- Implement all audit-tools components (contracts + implementations) ([#651](https://github.com/arman-jalili/rigorix-oss/pull/651))
- Implement template-tools epic — contract freeze, handlers, repository, CI proofing ([#662](https://github.com/arman-jalili/rigorix-oss/pull/662))
- Enterprise-proxy epic - contract freeze, implementation, proofing, and architecture readiness ([#671](https://github.com/arman-jalili/rigorix-oss/pull/671))
- Enterprise-proxy conditional wiring in main.rs + E2E tests ([#672](https://github.com/arman-jalili/rigorix-oss/pull/672))

### Changed

- Contract Freeze: Cancellation Module ([#27](https://github.com/arman-jalili/rigorix-oss/pull/27))
- Implementation: CancellationManager ([#28](https://github.com/arman-jalili/rigorix-oss/pull/28))
- Implementation: ShutdownSignal ([#29](https://github.com/arman-jalili/rigorix-oss/pull/29))
- Proofing & CI Enforcement: Cancellation ([#30](https://github.com/arman-jalili/rigorix-oss/pull/30))
- Architecture Readiness: Cancellation ([#31](https://github.com/arman-jalili/rigorix-oss/pull/31))
- [#46] Contract Freeze: event-system — interfaces, DTOs, events, API contracts ([#51](https://github.com/arman-jalili/rigorix-oss/pull/51))
- [#47] Implement EventBus — pub-sub with in-memory persistence ([#52](https://github.com/arman-jalili/rigorix-oss/pull/52))
- [#48] Implement ExecutionEvent — all 11 variants with helpers, constructors, serde tests ([#53](https://github.com/arman-jalili/rigorix-oss/pull/53))
- [#49] Proofing & CI Enforcement: event-system — contract checks, coverage, CI stage ([#54](https://github.com/arman-jalili/rigorix-oss/pull/54))
- [#50] Architecture Readiness: event-system — runbook, DR plan, CHANGELOG, CI ([#55](https://github.com/arman-jalili/rigorix-oss/pull/55))
- [Issue #78] Contract Freeze: state-persistence interfaces and schemas ([#83](https://github.com/arman-jalili/rigorix-oss/pull/83))
- [Issue #79] Implement ExecutionState: serializable execution snapshots ([#84](https://github.com/arman-jalili/rigorix-oss/pull/84))
- [Issue #80] Implement StateManager: graph persistence, record storage, locking ([#85](https://github.com/arman-jalili/rigorix-oss/pull/85))
- [Issue #81] Proofing: validation scripts and CI integration for state-persistence ([#86](https://github.com/arman-jalili/rigorix-oss/pull/86))
- [Issue #82] Architecture Readiness: runbook, DR plan, docs sync, CI enforcement ([#87](https://github.com/arman-jalili/rigorix-oss/pull/87))
- [issue-contract-freeze] Contract Freeze: template-system — TemplateParser & TemplateEngine interfaces ([#107](https://github.com/arman-jalili/rigorix-oss/pull/107))
- [issue-templateparser] Implement TemplateParser and TemplateEngine ([#108](https://github.com/arman-jalili/rigorix-oss/pull/108))
- [issue-proofing] Add CI proofing scripts for template-system ([#109](https://github.com/arman-jalili/rigorix-oss/pull/109))
- [issue-proofing] Add CI proofing scripts for template-system ([#110](https://github.com/arman-jalili/rigorix-oss/pull/110))
- [issue-architecture-readiness] Add runbook, DR plan, update architecture docs ([#111](https://github.com/arman-jalili/rigorix-oss/pull/111))
- [#138] Contract Freeze: repo-engine — SymbolGraph, SymbolDefinition, SymbolWorkspaceIntent ([#144](https://github.com/arman-jalili/rigorix-oss/pull/144))
- [#139] SymbolGraph: Thread-safe in-memory symbol graph with O(1) lookup ([#145](https://github.com/arman-jalili/rigorix-oss/pull/145))
- [#140] SymbolDefinition: pub struct with kind, location, signature, docs, source files ([#146](https://github.com/arman-jalili/rigorix-oss/pull/146))
- [#141] SymbolWorkspaceIntent: TaskNode workspace intent for Phase 3 validation ([#147](https://github.com/arman-jalili/rigorix-oss/pull/147))
- [#142] Proofing: CI validation scripts + hardening pipeline integration ([#148](https://github.com/arman-jalili/rigorix-oss/pull/148))
- [#143] Architecture Readiness: runbook, DR plan, changelog, observability ([#149](https://github.com/arman-jalili/rigorix-oss/pull/149))
- [Issue #151] Contract Freeze: planning-pipeline ([#156](https://github.com/arman-jalili/rigorix-oss/pull/156))
- [Issue #152] Implement PlanningPipeline component ([#157](https://github.com/arman-jalili/rigorix-oss/pull/157))
- [Issue #153] Implement Claude and OpenAI classifiers ([#158](https://github.com/arman-jalili/rigorix-oss/pull/158))
- [Issue #155] Architecture readiness: planning-pipeline ([#159](https://github.com/arman-jalili/rigorix-oss/pull/159))
- [Issue #173] Contract Freeze: audit — all interfaces, DTOs, events, and API contracts ([#181](https://github.com/arman-jalili/rigorix-oss/pull/181))
- [Issue #175] AuditEnvelope: verified frozen contract implementation ([#182](https://github.com/arman-jalili/rigorix-oss/pull/182))
- [Issue #176] AuditSender: verified frozen contract implementation ([#183](https://github.com/arman-jalili/rigorix-oss/pull/183))
- [Issue #177] AuditQueue: verified frozen contract implementation ([#184](https://github.com/arman-jalili/rigorix-oss/pull/184))
- [Issue #178] CircuitBreaker: verified frozen contract implementation ([#185](https://github.com/arman-jalili/rigorix-oss/pull/185))
- Batch: code quality fixes (L-01, L-02, L-03, L-07) ([#226](https://github.com/arman-jalili/rigorix-oss/pull/226))
- Batch: testing expansion (C-03, H-03, L-04) ([#227](https://github.com/arman-jalili/rigorix-oss/pull/227))
- Batch: tooling and CI improvements (M-03, M-04, L-06) ([#228](https://github.com/arman-jalili/rigorix-oss/pull/228))
- Batch: architecture improvements (M-07, M-08) ([#229](https://github.com/arman-jalili/rigorix-oss/pull/229))
- Batch: testing deep part 1 (M-01) ([#230](https://github.com/arman-jalili/rigorix-oss/pull/230))
- Batch: testing deep part 2 (M-02) ([#231](https://github.com/arman-jalili/rigorix-oss/pull/231))
- Batch: failure-injection tests (M-11) ([#232](https://github.com/arman-jalili/rigorix-oss/pull/232))
- Batch: final five gaps — C-03, M-09, M-10, L-05, H-03 ([#233](https://github.com/arman-jalili/rigorix-oss/pull/233))
- Batch: fix remaining 4 gaps (M-09, M-01, H-03, L-05) ([#234](https://github.com/arman-jalili/rigorix-oss/pull/234))
- [Issue #338] Contract freeze: orchestrator — all interfaces, DTOs, events, and API contracts defined ([#344](https://github.com/arman-jalili/rigorix-oss/pull/344))
- [Issue #339] OrchestratorService: full lifecycle implementation ([#345](https://github.com/arman-jalili/rigorix-oss/pull/345))
- [Issue #340] OrchestratorBuilder: dependency injection wiring ([#346](https://github.com/arman-jalili/rigorix-oss/pull/346))
- [Issue #341] ExecutionRecord: constructors, helpers, and tests ([#347](https://github.com/arman-jalili/rigorix-oss/pull/347))
- [Issue #342] Proofing: orchestrator validation scripts + CI integration ([#348](https://github.com/arman-jalili/rigorix-oss/pull/348))
- [Issue #343] Architecture readiness: orchestrator — runbook, DR plan, docs sync ([#349](https://github.com/arman-jalili/rigorix-oss/pull/349))
- [Issue #387] Contract Freeze: Define interfaces and contracts for code-graph ([#397](https://github.com/arman-jalili/rigorix-oss/pull/397))
- [Issue #388] CodeGraph: Implement core directed multigraph ([#398](https://github.com/arman-jalili/rigorix-oss/pull/398))
- [Issue #392] PersistedCodeGraph: On-disk filesystem persistence ([#399](https://github.com/arman-jalili/rigorix-oss/pull/399))
- [Issue #391] CodeGraphBuilder: Workspace scanning and import parsing ([#400](https://github.com/arman-jalili/rigorix-oss/pull/400))
- [Issue #395] Proofing: Validation scripts + CI integration ([#401](https://github.com/arman-jalili/rigorix-oss/pull/401))
- [Issue #396] Architecture Readiness: Runbook, DR plan, docs ([#402](https://github.com/arman-jalili/rigorix-oss/pull/402))
- Contract Freeze: permission-enforcer module ([#467](https://github.com/arman-jalili/rigorix-oss/pull/467))
- Implement PermissionEnforcer — concrete service and factory ([#468](https://github.com/arman-jalili/rigorix-oss/pull/468))
- [Issue #590] Contract Freeze: ci-integration - define StatusCheckManager & PrCommentManager interfaces ([#583](https://github.com/arman-jalili/rigorix-oss/pull/583))
- [Issue #591] Implement StatusCheckManager - GitHub commit status checks ([#595](https://github.com/arman-jalili/rigorix-oss/pull/595))
- [Issue #592] Implement PrCommentManager - structured PR review comments ([#596](https://github.com/arman-jalili/rigorix-oss/pull/596))
- [Issue #593] Proofing & CI Enforcement for ci-integration ([#597](https://github.com/arman-jalili/rigorix-oss/pull/597))
- [Issue #594] Architecture Readiness: ci-integration epic closeout ([#598](https://github.com/arman-jalili/rigorix-oss/pull/598))
- Issue-contract-freeze: Contract Freeze for audit-posting module ([#608](https://github.com/arman-jalili/rigorix-oss/pull/608))
- Issue-auditbackend: Implement AuditBackend trait (open-core boundary) ([#609](https://github.com/arman-jalili/rigorix-oss/pull/609))
- Issue-signedauditrecord: Implement HMAC-SHA256 signing for audit records ([#610](https://github.com/arman-jalili/rigorix-oss/pull/610))
- Issue-auditposter: Implement AuditPoster service and AuditRecordQueue ([#611](https://github.com/arman-jalili/rigorix-oss/pull/611))

### Fixed

- Correct template-generation architecture doc paths to match actual code ([#204](https://github.com/arman-jalili/rigorix-oss/pull/204))
- Complete is_retriable() coverage for all domain errors (H-06) ([#224](https://github.com/arman-jalili/rigorix-oss/pull/224))
- Move classify.rs to application layer (M-05) ([#225](https://github.com/arman-jalili/rigorix-oss/pull/225))
- Load template parameters before extraction, fix graph generation ([#406](https://github.com/arman-jalili/rigorix-oss/pull/406))
- Wire composition root — route all 10 OSS tools in main.rs ([#663](https://github.com/arman-jalili/rigorix-oss/pull/663))
- Complete acceptance criterion #12 — E2E execute → audit test, wire audit storage ([#664](https://github.com/arman-jalili/rigorix-oss/pull/664))

### Internal

- Comprehensive .gitignore + project scaffold and contract freeze ([#7](https://github.com/arman-jalili/rigorix-oss/pull/7))
- Fully decouple template_generation from planning module ([#206](https://github.com/arman-jalili/rigorix-oss/pull/206))
- Restructure CLI to per-module DDD architecture ([#259](https://github.com/arman-jalili/rigorix-oss/pull/259))
- Split views and widgets into separate files ([#382](https://github.com/arman-jalili/rigorix-oss/pull/382))

<details><summary>Issues closed in this release (418)</summary>

- #1 — Epic: "configuration"
- #2 — Contract Freeze: Define interfaces and contracts
- #3 — Config: Top-level configuration with multi-source loading
- #4 — Secret: API key wrapper that redacts in all output
- #5 — Proofing: Validation scripts + CI integration
- #6 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #12 — Epic: "error-handling"
- #13 — Contract Freeze: Define interfaces and contracts
- #14 — AuditEnvelope: Typed envelope containing execution audit data
- #15 — Proofing: Validation scripts + CI integration
- #16 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #21 — Epic: "cancellation"
- #22 — Contract Freeze: Define interfaces and contracts
- #23 — CancellationManager: Central manager for execution cancellation with dual shutdown levels
- #24 — ShutdownSignal: pub enum ShutdownSignal {
- #25 — Proofing: Validation scripts + CI integration
- #26 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #32 — Epic: "failure-classification"
- #33 — Contract Freeze: Define interfaces and contracts
- #34 — FailureType: Classify execution failures into typed categories
- #35 — RetryStrategy: Define what to do on failure
- #36 — classify_failure(): pub fn classify_failure(error_message: &str) -> FailureType;
- #37 — Proofing: Validation scripts + CI integration
- #38 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #45 — Epic: "event-system"
- #46 — Contract Freeze: Define interfaces and contracts
- #47 — EventBus: Central pub-sub event bus with synchronous in-memory persistence
- #48 — ExecutionEvent — All 11 Variants: pub enum ExecutionEvent {
- #49 — Proofing: Validation scripts + CI integration
- #50 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #56 — Epic: "enforcement"
- #57 — Contract Freeze: Define interfaces and contracts
- #58 — EnforcementConfig: Hard cap configuration with validated safety limits
- #59 — ExecutionEnforcer: Atomic runtime enforcer that gates every action against limits
- #60 — Proofing: Validation scripts + CI integration
- #61 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #67 — Epic: "budget-tracking"
- #68 — Contract Freeze: Define interfaces and contracts
- #69 — LlmBudget: Track and enforce LLM usage with RAII reservation
- #70 — LlmBudgetReservation: RAII guard that holds budget capacity
- #71 — Proofing: Validation scripts + CI integration
- #72 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #77 — Epic: "state-persistence"
- #78 — Contract Freeze: Define interfaces and contracts
- #79 — ExecutionState: Serializable snapshot of an entire execution
- #80 — StateManager: Atomic persistence with cross-process locking
- #81 — Proofing: Validation scripts + CI integration
- #82 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #88 — Epic: "risk-gating"
- #89 — Contract Freeze: Define interfaces and contracts
- #90 — RiskClassifier: Determines risk level of a tool based on its name and parameters
- #91 — RiskLevel: **Definition:** `rigorix/src/core.rs`
- #92 — RiskConfig: **Definition:** `rigorix/src/config.rs`
- #93 — Proofing: Validation scripts + CI integration
- #94 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #101 — Epic: "template-system"
- #102 — Contract Freeze: Define interfaces and contracts
- #103 — TemplateParser: Parse TOML template files into validated Template structs
- #104 — TemplateEngine: Runtime registry that holds registered templates and instantiates them into exec
- #105 — Proofing: Validation scripts + CI integration
- #106 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #112 — Epic: "dag-engine"
- #113 — Contract Freeze: Define interfaces and contracts
- #114 — TaskGraph: Core DAG data structure supporting two-phase construction
- #115 — ExecutionPolicy: Per-node execution and retry configuration
- #116 — Proofing: Validation scripts + CI integration
- #117 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #123 — Epic: "tool-system"
- #124 — Contract Freeze: Define interfaces and contracts
- #125 — Tool Trait: Core abstraction for all tool implementations
- #126 — ToolRegistry: Registry of all available tools by name with lookup
- #127 — Proofing: Validation scripts + CI integration
- #128 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #137 — Epic: "repo-engine"
- #138 — Contract Freeze: Define interfaces and contracts
- #139 — SymbolGraph: Thread-safe in-memory graph of code symbols with O(1) lookup
- #140 — SymbolDefinition: pub struct SymbolDefinition {
- #141 — SymbolWorkspaceIntent: Each TaskNode carries a `SymbolWorkspaceIntent` that describes how it interacts
- #142 — Proofing: Validation scripts + CI integration
- #143 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #150 — Epic: "planning-pipeline"
- #151 — Contract Freeze: Define interfaces and contracts
- #152 — PlanningPipeline: Orchestrate the 6-phase planning flow
- #153 — Classifier Trait: Abstract LLM-based intent classification
- #154 — Proofing: Validation scripts + CI integration
- #155 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #160 — Epic: "template-generation"
- #161 — Contract Freeze: Define interfaces and contracts
- #162 — TemplateGenerator Trait: Abstract interface for LLM-based template generation
- #163 — ClaudeTemplateGenerator: Production generator using Anthropic Messages API with structured prompt enginee
- #164 — Phase 3: Symbol Validation: Validates generated template against indexed symbol graph before registration:
- #165 — Proofing: Validation scripts + CI integration
- #166 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #173 — Epic: "error-handling"
- #174 — Contract Freeze: Define interfaces and contracts
- #175 — AuditEnvelope: Typed envelope containing execution audit data
- #176 — AuditSender: Deliver envelopes via HTTP with retry logic
- #177 — AuditQueue: Queue for failed deliveries
- #178 — CircuitBreaker: Circuit breaker for HTTP resilience
- #179 — Proofing: Validation scripts + CI integration
- #180 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #186 — Epic: "error-handling"
- #187 — Contract Freeze: Define interfaces and contracts
- #188 — CoreOrchestratorError: Root error type with `#[from]` for all sub-errors
- #189 — Proofing: Validation scripts + CI integration
- #190 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #194 — Epic: "execution-engine"
- #195 — Contract Freeze: Define interfaces and contracts
- #196 — ParallelExecutor: Schedule and run all DAG nodes concurrently respecting dependencies
- #197 — Retry Logic: The executor implements an **inline retry loop** per node (not using `execute_wi
- #198 — Proofing: Validation scripts + CI integration
- #199 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #207 — [EPIC-002] Move classifiers out of domain layer (H-04)
- #208 — [EPIC-002] Merge execution stub into execution_engine (H-05)
- #209 — [EPIC-002] Fix 24 compiler warnings (H-01)
- #210 — [EPIC-002] Per-module is_retriable() delegation (H-06)
- #211 — [EPIC-001] Add tracing crate + instrument all services (C-01)
- #212 — [EPIC-001] Centralized HealthService (C-02)
- #213 — [EPIC-001] Prometheus /metrics endpoints (C-02)
- #214 — [EPIC-001] Health endpoints for remaining 13 modules (C-02)
- #215 — [EPIC-003] Concurrent-safety tests (C-03)
- #216 — [EPIC-003] Cross-module integration test suite (H-02)
- #217 — [EPIC-003] Live LLM API integration tests (H-03)
- #218 — Tracking: EPIC-002 — Architecture & Code Quality
- #219 — Tracking: EPIC-001 — Observability Foundation
- #220 — Tracking: EPIC-003 — Testing Hardening
- #235 — Epic: "cli-boundary"
- #236 — Contract Freeze: Define interfaces and contracts
- #237 — Phase 1: CLI Foundation Scaffold — config, tracing, signals
- #238 — Proofing: Validation scripts + CI integration
- #239 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #244 — Epic: "configuration"
- #245 — Contract Freeze: Define interfaces and contracts
- #246 — [Component Name]: [What this component does]
- #247 — Proofing: Validation scripts + CI integration
- #248 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #252 — Epic: "observability"
- #253 — Contract Freeze: Define interfaces and contracts
- #254 — [Component Name]: [What this component does]
- #255 — Proofing: Validation scripts + CI integration
- #256 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #260 — Epic: "templates"
- #261 — Contract Freeze: Define interfaces and contracts
- #262 — [Component Name]: [What this component does]
- #263 — Proofing: Validation scripts + CI integration
- #264 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #265 — Epic: "templates"
- #266 — Contract Freeze: Define interfaces and contracts
- #267 — [Component Name]: [What this component does]
- #268 — Proofing: Validation scripts + CI integration
- #269 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #273 — Epic: "cancellation"
- #274 — Contract Freeze: Define interfaces and contracts
- #275 — [Component Name]: [What this component does]
- #276 — Proofing: Validation scripts + CI integration
- #277 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #281 — Epic: "configuration"
- #282 — Contract Freeze: Define interfaces and contracts
- #283 — [Component Name]: [What this component does]
- #284 — Proofing: Validation scripts + CI integration
- #285 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #288 — Epic: "observability"
- #289 — Contract Freeze: Define interfaces and contracts
- #290 — [Component Name]: [What this component does]
- #291 — Proofing: Validation scripts + CI integration
- #292 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #295 — Epic: "cli-boundary"
- #296 — Contract Freeze: Define interfaces and contracts
- #297 — [Component Name]: [What this component does]
- #298 — Proofing: Validation scripts + CI integration
- #299 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #302 — Epic: "template-generation"
- #303 — Contract Freeze: Define interfaces and contracts
- #304 — [Component Name]: [What this component does]
- #305 — Proofing: Validation scripts + CI integration
- #306 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #309 — Epic: "planning-pipeline"
- #310 — Contract Freeze: Define interfaces and contracts
- #311 — [Component Name]: [What this component does]
- #312 — Proofing: Validation scripts + CI integration
- #313 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #316 — Epic: "execution-engine"
- #317 — Contract Freeze: Define interfaces and contracts
- #318 — [Component Name]: [What this component does]
- #319 — Proofing: Validation scripts + CI integration
- #320 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #323 — Epic: "state-persistence"
- #324 — Contract Freeze: Define interfaces and contracts
- #325 — [Component Name]: [What this component does]
- #326 — Proofing: Validation scripts + CI integration
- #327 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #330 — Epic: "event-system"
- #331 — Contract Freeze: Define interfaces and contracts
- #332 — [Component Name]: [What this component does]
- #333 — Proofing: Validation scripts + CI integration
- #334 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #337 — Epic: "orchestrator"
- #338 — Contract Freeze: Define interfaces and contracts
- #339 — OrchestratorService: Single entry point for executing a Rigorix run from intent to result.
- #340 — OrchestratorBuilder: Constructs an Orchestrator from a Config, wiring all internal dependencies.
- #341 — ExecutionRecord: Complete output of a run, containing everything needed for audit, TUI, and persi
- #342 — Proofing: Validation scripts + CI integration
- #343 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #350 — Epic: "cli-boundary"
- #351 — Contract Freeze: Define interfaces and contracts
- #352 — CliParser: Clap argument parser defining 14 CLI commands, global flags (--format, -v), and
- #353 — Dispatcher: Match parsed `CliCommand` to the appropriate handler — orchestrator (run/plan/ca
- #354 — OrchestratorBuilder: Build and wire `OrchestratorService` with config + repo_root. Passes shared `Can
- #355 — ConfigLoader: Merge `rigorix.toml` + environment variables (`RIGORIX_*`) + CLI flags with prio
- #356 — OutputFormatter: `LogFormatter` trait with four implementations — Pretty (human-readable with Uni
- #357 — SignalHandler: Ctrl+C detection with two-level cancellation (single = graceful finish in-flight
- #358 — TracingInit: Initialize `tracing-subscriber` with `RIGORIX_LOG` env filter. Installed at star
- #359 — CliError: Error type mapping engine errors to CLI exit codes (0 success, 1 general error,
- #360 — Proofing: Validation scripts + CI integration
- #361 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #366 — Epic: "tui"
- #367 — Contract Freeze: Define interfaces and contracts
- #368 — CommandBar: Persistent text input at screen bottom for intents and `/commands`. Supports aut
- #369 — PlanReview: Plan preview view showing template, confidence, DAG nodes, parameters, and actio
- #370 — EventBridge: Async subscriber converting engine `ExecutionEvent`s into `ViewModelMutation`s v
- #371 — ViewModel: Root state model with double-buffering — `TuiViewModel` (execution phase, DAG tr
- #372 — Renderer: ratatui widget rendering: DAG Tree, Progress Bar, Status Bar, Event Log, Modal,
- #373 — Views: Full-screen view implementations: Dashboard (DAG tree + details + metrics), Node
- #374 — InputHandler: Keyboard event dispatch with global key bindings (Esc, Tab, q, F1, Ctrl+C), comm
- #375 — OrchestratorSpawner: Spawns engine orchestrator in a `tokio::spawn`'d background task. Builds same `O
- #376 — Proofing: Validation scripts + CI integration
- #377 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #386 — Epic: "code-graph"
- #387 — Contract Freeze: Define interfaces and contracts
- #388 — CodeGraph: Core directed multigraph of module-level dependencies. Nodes are source files; e
- #389 — ModuleNode: pub struct ModuleNode {
- #390 — ModuleEdge: pub struct ModuleEdge {
- #391 — CodeGraphBuilder: Scans the workspace, parses import statements via tree-sitter, constructs the Co
- #392 — PersistedCodeGraph: On-disk serialization format stored at `.rigorix/code-graph.bin`.
- #393 — CodeGraphService: Service interface for graph queries. Used by the Planning Pipeline and template
- #394 — CodeGraphFormatter: Formats the module dependency graph into a compact string for the LLM system pro
- #395 — Proofing: Validation scripts + CI integration
- #396 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #409 — Epic: "hooks"
- #410 — Contract Freeze: Define interfaces and contracts
- #411 — HookEvent: Identifies which lifecycle point a hook runs at
- #412 — Hook Protocol: JSON contract between the engine and hook scripts
- #413 — HookRunResult: Aggregated result from running all hook commands for an event
- #414 — HookRunner: Executes all registered hook commands for a given event and aggregates results
- #415 — HookConfig: Declarative hook command registration per event, loaded from config
- #416 — Proofing: Validation scripts + CI integration
- #417 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #423 — Epic: "code-generatio"
- #424 — Contract Freeze: Define interfaces and contracts
- #425 — EditFileTool: The primary code insertion mechanism. Replaces an exact text string in a file wi
- #426 — EditFileInput: The structured input the LLM provides to target an edit
- #427 — EditFileResult: Structured feedback returned to the LLM after every edit — enables self-verifica
- #428 — StructuredPatchHunk: Individual diff hunk for structured diff output
- #429 — ReadFileTool: Read files with offset/limit paging and binary detection
- #430 — SyntaxGate: Post-edit tree-sitter syntax verification — uses Rigorix's existing `code_graph`
- #431 — Proofing: Validation scripts + CI integration
- #432 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #438 — Epic: "recovery-recipes"
- #439 — Contract Freeze: Define interfaces and contracts
- #440 — FailureScenario: Typed enumeration of all known recoverable failure scenarios
- #441 — RecoveryStep: Individual executable recovery actions
- #442 — RecoveryRecipe: Binds a scenario to its recovery steps and escalation policy
- #443 — RecoveryContext: Tracks per-scenario attempt counts and recovery events within an execution sessi
- #444 — RecoveryResult: pub enum RecoveryResult {
- #445 — Proofing: Validation scripts + CI integration
- #446 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #449 — Epic: "quality-gate"
- #450 — Contract Freeze: Define interfaces and contracts
- #451 — QualityLevel: Four-tier escalation of test scope
- #452 — GreenContract: Declares required quality level and evaluates observed level
- #453 — QualityGateOutcome: pub enum QualityGateOutcome {
- #454 — Proofing: Validation scripts + CI integration
- #455 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #458 — Epic: "permission-enforcer"
- #459 — Contract Freeze: Define interfaces and contracts
- #460 — PermissionMode: Three-tier hierarchy controlling tool execution scope
- #461 — PermissionPolicy: Authorization decisions based on active mode and tool requirements
- #462 — PermissionEnforcer: Three specific checks: general tool gating, file write boundaries, bash command
- #463 — BashClassifier: Classifies bash commands into intent categories for mode-aware gating
- #464 — EnforcementResult: Structured outcome of permission enforcement
- #465 — Proofing: Validation scripts + CI integration
- #466 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #469 — Epic: "policy-engine"
- #470 — Contract Freeze: Define interfaces and contracts
- #471 — PolicyRule: A single policy rule with priority
- #472 — PolicyCondition: Composable conditions evaluated against LaneContext
- #473 — PolicyAction: What the engine does when a rule matches
- #474 — LaneContext: Typed snapshot of execution state evaluated by conditions
- #475 — PolicyEngine: Evaluates rules against context, returns flat action list
- #476 — Proofing: Validation scripts + CI integration
- #477 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #481 — Epic: "llm-step"
- #482 — Contract Freeze: Define interfaces and contracts
- #483 — LlmGenerateNode: The execution engine sees this as just another node type — but internally it cal
- #484 — LlmStepContext: Provides the LLM with source code context and previous failure analysis
- #485 — LlmStepService: Application service for LLM generation during execution
- #486 — Proofing: Validation scripts + CI integration
- #487 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #494 — Epic: "failure-parser"
- #495 — Contract Freeze: Define interfaces and contracts
- #496 — TemplateFailure: Typed classification of template execution failures
- #497 — FailureParserService: Parse raw output into structured failures with suggestions
- #498 — TypeScript Parser: Parse `tsc --noEmit --pretty false` output into structured failures
- #499 — Suggested Fix Generation: **How suggestions are derived:**
- #500 — Proofing: Validation scripts + CI integration
- #501 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #509 — Epic: "plan-validation"
- #510 — Contract Freeze: Define interfaces and contracts
- #511 — ValidationLoop Config: pub struct ValidationLoopConfig {
- #512 — ValidationState: pub struct ValidationState {
- #513 — ValidationLoopService: pub trait ValidationLoopService: Send + Sync {
- #514 — ContextAugmenter: /// Transforms failure analysis into augmented planning context.
- #515 — Proofing: Validation scripts + CI integration
- #516 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #520 — Epic: "action-input"
- #521 — Contract Freeze: Define interfaces and contracts
- #522 — ActionInputs: Typed container of all GitHub Action inputs
- #523 — InputParser: Parse all GitHub Action inputs from environment variables
- #524 — CommentParser: Parse `/rigorix` slash commands from issue and PR comments
- #525 — CiDetector: Detects the CI environment and adjusts engine configuration
- #526 — ConfigLoader: Loads `action.yml` defaults and merges with environment overrides
- #527 — Proofing: Validation scripts + CI integration
- #528 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #537 — Epic: "security-config"
- #538 — Contract Freeze: Define interfaces and contracts
- #539 — ForkDetector: /// Detects whether a PR originates from a forked repository.
- #540 — SecretMasker: /// Masks sensitive values from GitHub Actions workflow logs.
- #541 — TokenValidator: /// Validates that the GitHub token has the required permissions.
- #542 — UrlAllowlist: /// Validates backend URLs against a configured allowlist.
- #543 — HmacSigner: /// HMAC-SHA256 signing for audit record integrity.
- #544 — Proofing: Validation scripts + CI integration
- #545 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #551 — Epic: "diff-analyzer"
- #552 — Contract Freeze: Define interfaces and contracts
- #553 — PrDiff: /// Structured representation of a Pull Request diff.
- #554 — PathValidator: /// Validates file paths for security and correctness.
- #555 — LimitEnforcer: /// Enforces resource limits on PR diffs.
- #556 — RiskClassifier: /// Classifies changed files by risk level based on path patterns.
- #557 — AiSignalDetector: /// Detects AI-generated code signals in PR diffs.
- #558 — Proofing: Validation scripts + CI integration
- #559 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #564 — Epic: "policy-evaluator"
- #565 — Contract Freeze: Define interfaces and contracts
- #566 — PolicyDocument: /// Complete policy document loaded from `.rigorix/policy.toml`.
- #567 — PolicyRule Types: /// A deny rule: if a changed file matches this pattern, the PR is blocked.
- #568 — PolicyLoader: /// Loads policy from the repository's base branch.
- #569 — PolicyEvaluator: /// Evaluates PR diff against policy rules.
- #570 — OrgPolicyMerger: /// Merges organization-level policy with repository policy.
- #571 — Proofing: Validation scripts + CI integration
- #572 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #576 — Epic: "action-output"
- #577 — Contract Freeze: Define interfaces and contracts
- #578 — OutputFormatter: Top-level formatter that orchestrates all output channels
- #579 — AnnotationWriter: Emits GitHub workflow annotations for template failures
- #580 — StepSummaryWriter: Writes GitHub Actions step summaries (markdown rendered in the Actions UI)
- #581 — Proofing: Validation scripts + CI integration
- #582 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #589 — Epic: "ci-integration"
- #590 — Contract Freeze: Define interfaces and contracts
- #591 — StatusCheckManager: Creates and updates GitHub commit status checks
- #592 — PrCommentManager: Posts structured PR review comments
- #593 — Proofing: Validation scripts + CI integration
- #594 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #599 — Epic: "audit-posting"
- #600 — Contract Freeze: Define interfaces and contracts
- #601 — AuditBackend Trait (Open-Core Boundary): /// Trait for posting audit records to an external backend.
- #602 — SignedAuditRecord: /// An HMAC-signed audit record posted to the backend.
- #603 — FilesystemAuditBackend (OSS Default): /// Ships with the OSS action. Stores audit records as JSON files
- #604 — AuditPoster: /// Orchestrates audit record posting with retry and circuit breaker.
- #605 — AuditRecordQueue: /// Local queue for audit records when the backend is unavailable.
- #606 — Proofing: Validation scripts + CI integration
- #607 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #612 — Epic: "action-entrypoint"
- #613 — Contract Freeze: Define interfaces and contracts
- #614 — ActionRouter: Map GitHub Action event types to engine service calls
- #615 — ActionContext: GitHub Actions environment parsed into a typed context
- #616 — ActionMode: Determines what the engine should do
- #617 — Proofing: Validation scripts + CI integration
- #618 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #624 — Epic: mcp-server
- #625 — Contract Freeze: Define interfaces and contracts
- #626 — McpServer: The core server orchestrating transport, session, tool registry, and routing.
- #627 — ToolRegistry: Central registry of all registered tools with their schemas and handlers.
- #628 — Proofing: Validation scripts + CI integration
- #629 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #631 — Epic: execution-tools
- #632 — Contract Freeze: Define interfaces and contracts
- #633 — EngineFacade (Aggregate Root): Thin async facade over rigorix-engine that all execution/audit/template tools ca
- #634 — ExecuteHandler (Domain Service): Handles `rigorix_execute` tool calls: validates input, delegates to engine, form
- #635 — ValidatePlanHandler (Domain Service): Handles `rigorix_validate_plan` tool calls: checks plan against enforcement poli
- #636 — CheckEnforcementHandler (Domain Service): Handles `rigorix_check_enforcement` tool calls: queries engine for current budge
- #637 — Proofing: Validation scripts + CI integration
- #638 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #642 — Epic: audit-tools
- #643 — Contract Freeze: Define interfaces and contracts
- #644 — AuditQueryService (Aggregate Root): Service that queries audit records from rigorix-engine and formats them for MCP.
- #645 — ReadAuditHandler (Domain Service): Handles `rigorix_read_audit` tool calls: retrieves audit by execution ID.
- #646 — ListAuditsHandler (Domain Service): Handles `rigorix_list_audits` tool calls: lists recent executions with filtering
- #647 — AuditSummaryHandler (Domain Service): Handles `rigorix_audit_summary` tool calls: generates aggregate statistics.
- #648 — AuditFormatter (Domain Service): Formats audit data for MCP consumption: human-readable markdown or structured JS
- #649 — Proofing: Validation scripts + CI integration
- #650 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #652 — Epic: template-tools
- #653 — Contract Freeze: Define interfaces and contracts
- #654 — TemplateRepository (Aggregate Root): Filesystem-backed repository for plan templates stored as TOML files in `.rigori
- #655 — ListTemplatesHandler (Domain Service): Handles `rigorix_list_templates` tool calls: discovers templates from filesystem
- #656 — GetTemplateHandler (Domain Service): Handles `rigorix_get_template` tool calls: reads and returns a specific template
- #657 — CreateTemplateHandler (Domain Service): Handles `rigorix_create_template` tool calls: validates and saves a new template
- #658 — ValidateTemplateHandler (Domain Service): Handles `rigorix_validate_template` tool calls: validates template structure.
- #659 — TemplateConverter (Domain Service): Converts between TOML (filesystem storage) and JSON (MCP transport) template for
- #660 — Proofing: Validation scripts + CI integration
- #661 — Architecture Readiness: Runbook, DR, docs, CI enforcement
- #665 — Epic: enterprise-proxy
- #666 — Contract Freeze: Define interfaces and contracts
- #667 — EnterpriseProxy (Aggregate Root): Proxies `rigorix_enterprise_*` tool calls to the enterprise API.
- #668 — SchemaCache (Domain Service): Caches enterprise tool schemas for capability negotiation during MCP initializat
- #669 — Proofing: Validation scripts + CI integration
- #670 — Architecture Readiness: Runbook, DR, docs, CI enforcement

</details>

