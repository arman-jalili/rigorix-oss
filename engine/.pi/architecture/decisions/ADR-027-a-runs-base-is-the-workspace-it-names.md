# ADR-027 — A run's base is the workspace it names, and still one the governed party cannot choose

**Status:** **Parked** — 2026-12-08, by the operator, after being Proposed on 2026-11-30 from the measurement in
#1676. **No rule here takes effect, and #1676 is not scheduled.** The document is kept rather than withdrawn because
its measurement is the reference for what a receipt-driven run does today: the step resolves its path against the
process CWD, so a write can land outside the tree the receipt names, and the attestation can still read
`expectation_met: true`.

**What un-parks it:** the engine's record must first be honest about the tree it did write in (§1's measurement is the
test; the epic's slices make the attestation refuse to claim a met expectation whose declared effect was not observed in
the named tree). Until then this ADR is a decision with no consumer, and #1676 stays blocked — the base question and the
reporting question are different questions, and only the second one is being answered now.

- **Date:** 2026-11-30
- **Owner:** operator (the rule); implementation: `rigorix-engine` — `receipt` (the published door) and
  `execution_engine` (the tool dispatcher).
- **Bounded context:** **Execution** — `receipt::api` takes the tree as an argument, `execution_engine`'s
  dispatcher resolves every caller-supplied path, `tools`' `fs_at` walk enforces containment.
- **Supersedes:** nothing. Extends ADR-023 (sink boundary — a mitigation states what it promises and what
  it does not), ADR-024 (execution receipt and attestation — the receipt names the tree it is about) and
  ADR-025 (one governed assembly — the assembly is built before the first step runs, so the base can be
  fixed there).
- **Derived from:** one measurement in the tree (§1), not from a preference.

---

## 1. Context — the door takes the tree as an argument, and the dispatcher does not read it

`run_receipt(workspace, receipt, config)` (`src/receipt/api.rs:287-291`) is the engine's published door
that takes the repository **as an argument**. Its own doc comment says the run is submitted *against*
`workspace`, and it already uses it for identity (`repo_root`, `:292`) and for the `state_dir` rule.

Every caller-supplied path in a step, however, is resolved by `write_base()`:

```
src/execution_engine/application/service_impl/tools.rs:1175
fn write_base() -> Result<std::path::PathBuf, crate::tools::domain::ToolError> {
    std::env::current_dir() …
}
```

and its doc comment (`:1165-1174`) says why, deliberately: *"Resolving such a string is only a control
when the resolution has a base the caller did not choose, so the base is the engine's working directory
— the repository root for every host that runs a plan"* — with the symlink component refused by name so
`ln -s .rigorix tmp` is useless against a `file_write` step (SINK-9, #1493).

That was true for the MCP host, the CLI and the action: each is started in the repository it acts on.
`run_receipt` is the first door that takes the tree as an **argument**, and nothing reconciles it with
the base. Measured (#1676): a receipt whose workspace is a temp git repository, one step
`file_write { path: "marker.txt" }`, through `run_receipt(fixture.workspace(), …)` —

```
attestation: expectation_met: true, observed_effects: []
marker.txt under the workspace: absent
engine/marker.txt: present            (the test process's CWD, i.e. the crate directory)
```

A run reported success for a write in a tree the receipt did not name. The two parameters of one call
disagree about which tree is being written, and the disagreement is invisible in the record.

**The tension this ADR must resolve, not paper over.** The `current_dir()` base is a *control*: the
template author — the party being governed — cannot choose it. A base taken from the receipt's own
content would hand the governed party its own sandbox root. So the rule cannot be "resolve under whatever
the document says". It can be "resolve under the tree the **host** named, captured before the document is
read": the host is not the governed party, and the base is then fixed for the whole run, not looked up at
write time.

## 2. Decision

**D1 — The base is the workspace the assembly already holds, and three spellings of the process CWD go away.**
`GovernedAssemblyConfig.workspace` is a mandatory `PathBuf` (`assembly.rs:146-148`) that already decides where
`<workspace>/.rigorix/` is read (`assembly.rs:31`, `:305`) and what a receipt's workspace identity is computed
over. **Four hosts already supply it** — `receipt/api.rs:361`, `mcp/src/host/mod.rs:1769`,
`cli/src/cli_boundary/orchestrator.rs:554`, `actions/src/main.rs:626` — so no host has a decision to make: the
value is mandatory at every one of them, and `run_receipt` is simply the one that takes it from a caller.

A run's base for caller-supplied paths is **that same value**. Read against the dispatcher, three places
take the process instead:

- **writes** — `exec_file_write`/`exec_file_append`/`exec_file_patch`/`exec_edit_file` reach
  `write_base()` (`service_impl/tools.rs:1175-1181`), which returns `std::env::current_dir()`, then walk
  through `fs_at::resolve_under` (`:1217`).
- **reads** — `exec_file_read` (`:481-505`) calls `tokio::fs::read_to_string(&path)` (`:489`) directly: no base and
  no walk. A relative `file_read` therefore reads from the process CWD, and the SINK-8 guard says reads are
  "the read sink's business" (`:1386-1401`), not that criterion's.
- **commands** — `exec_run_command_declared` spawns `sh` (`:423`) with **no** `current_dir`, and a step that
  declares `cwd` is refused `cwd_unsupported` (`:391`, #1658). The child inherits the engine's CWD by
  construction, which is the same defect by a different mechanism than a `"."` string.

A fourth, smaller place: the PreToolUse/PostToolUse hook inputs are handed `workspace_root: "."`
(`service_impl/tools.rs:153`, `:240`; `service_impl.rs:336`, `:517`), so a hook is told the workspace is the
CWD.

The change adds no parameter, no field and no fallback. It *removes* the process as a second source of truth
in favour of the one value the assembly, the operator-file reader and the receipt identity already agree on.
`tests/one_assembly.rs` guards that the **seam** is not constructed outside the assembly; it does not guard
how many hosts construct the assembly, and that count is four.

**D2 — The base stays a control.** It is never read from the receipt, the plan, the template or a step's
parameters, and it is never re-derived at write time. A step that names a relative path resolves under it
and under nothing else; a component that is a symlink is still refused by name (SINK-9 unchanged). The
party that supplies it is the host that composes the assembly — the same party that already supplies it for
`.rigorix/` reads, so this decision does not widen who chooses the base.

**D3 — Where the two agree, nothing observable changes.** The MCP host, the CLI and the action start in
the repository they act on, so `workspace == current_dir()` and their behaviour is identical. Where they
differ, the write lands under the named workspace and the record says so: `observed_effects` names the
path the write actually landed on, in the tree the receipt names.

**D4 — An unusable base refuses before dispatch, and says what it is.** A workspace that does not exist,
is not a directory, or cannot be canonicalized refuses **before** the assembly is built: nothing is
written, no step runs, and the refusal names the path and its condition. It uses the receipt's existing
refusal vocabulary (`workspace_identity_unavailable`, `unsupported_workspace_kind`) rather than a new
code — if none fits, say so in the PR rather than minting a token quietly.

**D5 — This is not a widening.** Per-path containment is unchanged in judgement: `../` escapes and symlink
components are refused exactly as today, and an **absolute** path outside the base stays what it is today —
the permission enforcer's decision, not the walk's (`tools.rs:1207-1215` says so explicitly). The base is
only the starting point of a walk that still refuses to leave it; no path that is refused today becomes
allowed, and no path allowed today becomes refused **for the same string**.

**D6 — A caller-supplied path is compared on its resolved form.** The same discipline `state_dir` already
follows (`StateDirInsideWorkspace`, compared after resolution): a rule about "inside the tree" is a rule
about the resolved path, never about the string the caller typed.

**D7 — The base has two forms: as given, and as resolved.** The record names the base **as the host gave
it**; the walk and every containment comparison use the **resolved** form. On macOS the two differ for any
workspace under `/var` or `/tmp` (`/var/folders/…` → `/private/var/folders/…`), so collapsing them would
rewrite paths in the attestation that the caller never typed, and the effects would stop matching the tree
identity the same receipt carries. Identity is unaffected either way: `workspace_identity` is a git tree
object id (`receipt/application/service.rs:229-250`), not a path.

**D8 — A guard refuses a second base, by name, so "forgetting one part" is a red test rather than a silent split.** The tree already has the idiom: `tests/one_assembly.rs` is a source scan with a data allow-list (`engine/.pi/architecture/assembly-allowlist.tsv`), `validate-secret-logs.sh` refuses a forbidden spelling inside a `tracing::` call, and the panic audit counts sites. This decision gets the same instrument: a scan that fails when `std::env::current_dir()` appears as a base, or a tool is constructed with `workspace_root: "."`, anywhere outside the one place that captures the run's base. Every exception is a row with a sentence, and a row that no longer matches fails — the shape `one_assembly.rs` already proves.

Why this is load-bearing rather than a nicety: today `file_write` has **two** resolvers — the dispatcher's `write_base()` (CWD) calling `fs_at::resolve_under`, and `FileWriteTool`'s `workspace_root` calling `fs_at::resolve_for_write` (`file_write_tool.rs:90`). One primitive family, two functions, two base values, one step family. A fix applied to one of them passes every test written for the other, which is the failure mode this ADR exists to make impossible.

**D9 — What this ADR does not decide: how an effect is recorded.** The attestation's effect list is currently
inferred from the step's **output prose**: `extract_file_paths` regex-scans `task_results[].output` against a
hardcoded extension list (`helpers.rs:323-345`), and `exec_file_write` reports success as the sentence
`"Wrote {n} bytes to {path}"` (`tools.rs:536`). `.txt` is not in that list, which is exactly why the #1676
measurement shows `observed_effects: []` beside `expectation_met: true`.

That is not a base question and this ADR does not repair it: **after this decision a `.txt` write would still
be attested as nothing written** (filed as #1680, which needs its own decision — an effect is recorded by the
tool that wrote it, never inferred from what it printed). Saying so here matters, because a transcript produced
under this ADR alone would look like evidence and would not be one.

Why this shape: the write and the expectation were both resolved under the same wrong root and agreed with
each other. A check that compares an effect to a base cannot catch a run whose observation is
self-consistent and externally wrong; a check on the *target the tool opened* can.

## 3. Alternatives rejected

| Alternative | What it buys | Why rejected |
|---|---|---|
| keep `current_dir()`, refuse when it differs from `workspace` | no change to the dispatcher; the defect becomes a named refusal | it removes the capability instead of fixing it: the door's own tests pass a temporary workspace while the process runs in the crate directory, so every one of them would refuse, and a test cannot `chdir` safely under parallelism. It also leaves the engine with two roots for one run — `.rigorix/` read from W, writes refused because the process is in C |
| resolve under the receipt's declared root | "the document decides" | the governed party would choose its own base — the exact hole SINK-9 closed |
| require the caller to `chdir` first | no new plumbing | process-global state for a per-run fact: two concurrent runs cannot have two bases, and the host's own writes move with it |
| drop `workspace` from the signature | one parameter fewer | breaks the published door, and the identity check (`workspace_identity`) already needs it |

## 4a. Trade-offs, stated

| what it costs | measured? | why it is acceptable |
|---|---|---|
| a host whose `GovernedAssemblyConfig.workspace` differs from its process CWD now writes under the workspace instead of the CWD | `run_receipt` is the only door that takes the tree as an argument and has **no production caller** (grep over `engine`, `mcp`, `cli`, `actions`, `server`: only doc comments); MCP/CLI/action pass the repository they act on | this is the field's documented meaning, already true for `.rigorix/` reads and for identity. The change makes the fourth use agree with the other three instead of contradicting them |
| paths in the record become *as given* while containment uses *resolved* (D7) | macOS temp dir: `/var/folders/…` → `/private/var/folders/…` | identity and content digests are unaffected; only the human-readable base keeps the form the host used |
| an extra post-run check (D8) costs one comparison per effect | not a cost worth pricing: effects are already materialised in the attestation | it is the only thing that turns "a future threading mistake" into a refusal rather than a false record |
| `run_command`'s cwd moves with the base (`workspace_root: "."` today, four sites) | `grep 'workspace_root: "\."'` → `service_impl.rs:336, :517`, `service_impl/tools.rs:153, :240` | **named consequence, not a side effect:** a command's relative writes and its `cwd` parameter move to the declared workspace, which is the fix applied consistently. A host that relied on a command running in its own CWD will feel it, and its own suite should say so |
| the effect list is still prose-derived after this ADR | `extract_file_paths` (`helpers.rs:323-345`) | **non-claim, filed:** #1680. A `.txt` write is attested as nothing written either way; this ADR changes where writes land, not whether they are recorded. Do not read a transcript produced after it as evidence of effects |
| `run_command` can write outside the tree through absolute paths or its own effects | `resolve_dir_for_child` denies an escaping `cwd` (`run_command_tool.rs:200-203`, three denial tests) | **non-claim:** D1–D8 make the record true about *path-resolved tool writes and command cwds*. A command's absolute writes remain outside the record — a separate gap, filed rather than hidden here |

## 4. Consequences

- `write_base()` stops reading the process and starts reading the run: the dispatcher receives the base
  from the assembly instead of calling `current_dir()` (`tools.rs:1207` is the only caller today).
- The three existing hosts are behaviourally unchanged (D3) — which is what makes this safe to land
  before any host is taught to pass a path it was not started in.
- The record gains a sentence it lacked: a write's effect names the tree it landed in, so a mismatch
  between `workspace` and the effect is visible rather than inferred.
- `run_receipt`'s doc comment and `write_base`'s doc comment must be rewritten together: the second one's
  justification ("the engine's working directory") stops being true, and leaving it would be a comment
  that explains a control it no longer has.

## 5. What this does not decide

- **Who may call `run_receipt`.** Authorization is unchanged; this ADR says which tree, not who.
- **Whether the workspace may itself be a symlink.** The walk refuses symlinked *components* below the
  base; the root's own resolution is existing behaviour and is untouched here.
- **The `state_dir` rule.** ADR-024's refusal stands and is compared on the resolved form (D6).
- **Permission and sandbox policy.** A path that is allowed today and lies under the new base stays
  allowed; one that is refused today stays refused.
- **Absolute paths in a step.** Unchanged — whatever the current rule is, D1 does not extend it.
- **Cost and budget accounting.** Unaffected: the base is a path, not a spend.

## 6. Verification

Criterion | instrument | what must fail if it is undone
--- | --- | ---
a `run_receipt` for workspace W with `file_write path: "marker.txt"` writes under W, and the effect names it | the test #1676 specifies | restore `current_dir()` as the base (mutation in `write_base`) → the marker appears outside W and the test names both trees
a step naming `../x` or a symlinked component is still refused | the existing SINK-9 tests | pass the base without the `O_NOFOLLOW` walk → the escape test fails
an absent workspace refuses before dispatch, nothing written | a new test on the door | move the canonicalization after the assembly → the refusal test finds a state file and fails
the three hosts are unchanged | their own suites | make the base the CWD again → the new test for W ≠ CWD fails, the old ones stay green (the mutation that matters)
no second base exists anywhere | the D8 source scan, modelled on `tests/one_assembly.rs` | add `std::env::current_dir()` as a base in one tool, pass `workspace_root: "."` to a hook input, or spawn a command without the run's base → the scan fails naming the file and line

## 7. References

- `src/receipt/api.rs:287-292` — the door and its first parameter.
- `src/execution_engine/application/service_impl/tools.rs:1165-1181` — the base and its justification.
- `src/tools/infrastructure/fs_at.rs:410, :525` — the walk that refuses symlinked components (#1493, SINK-9).
- `src/receipt/domain/refusal.rs:189-206` — the refusal codes this decision reuses.
- #1676 — the measurement and the acceptance criteria that cite this document; #1675 — where it was found.
