# ADR-029 — An attestation observes a run that has happened, and a refusal names the tree it checked

**Status:** Accepted — decided 2026-12-08, from #1691 and #1692 (epic #1684's S6), implemented in 1.19.0.
- **Date:** 2026-12-09
- **Owner:** operator (the rule); implementation: `orchestrator_impl.rs` (the pause and the seal),
  `orchestrator_impl/resume_seal.rs` (the resume), `permission/application/enforcer.rs` and
  `gate/infrastructure/assembly.rs` (the tree a refusal names).
- **Bounded context:** **the record** — `receipt::Attestation` and the `SealOutcome` a host reads from the
  published door — and **the refusal** — the sentence a permission check returns into that record.
- **Supersedes:** nothing. Extends ADR-024 §5 (the observation) and ADR-023 §2 (a mitigation states what it
  promises and what it does not).
- **Derived from:** two measurements (§1), not from a preference.

---

## 1. Context — two sentences that were true and useless

### 1a. A record of a run that had not run (#1691)

Measured from the published door (`receipt::run_receipt`), one `file_write` step declared
`requires_approval: true`, process CWD == the named workspace:

    steps[0].expectation_met    false
    steps[0].detail             "no result for step 'write'"
    steps[0].observed_effects   []
    budget.observed_iterations  0
    persisted status            pending
    the declared file           absent

That is a sealed, signed, digest-carrying attestation of a run that had not happened, returned by the same
function a host uses to learn what a run did. `seal_attestation` had exactly one caller —
`run_from_template` — and that caller seals on every path, including the approval pause, where
`execute_graph` returns `approval_pending: true` with an empty `node_results`. Nothing then sealed the run
that *did* happen: `approve_execution` re-derived a status and stopped, so the only record of a completed
run was the one that said it never ran.

### 1b. A refusal about the caller's shell (#1692)

Measured the same way, a `file_write` declaring an absolute path outside the named tree:

    expectation_met  false
    detail           "path '/…/elsewhere/probe-abs.txt' is outside workspace root '.'"

The decision is right and the sentence is about a directory nobody named: `'.'` is whatever the caller's
shell happened to be, it changes with the process, and the record reaches hosts that have no shell. The
receipt had named a tree; the refusal did not.

---

## 2. Decision

**D1 — a run paused for approval publishes no attestation.** An attestation is an observation of a run that
has happened. A pause is not one: `run_from_template` writes nothing at the pause, and the door answers
`SealOutcome::NeverSealed` with the cause `run_not_terminal`, naming the state the run stopped in. The
record the pause returns is unchanged and honest (`NothingRan`, #1688); what changes is that no sealed
record accompanies it.

**D2 — the resume seals the run the run actually was.** `approve_execution` seals once, when the resumed
execution is terminal, and the three inputs a seal is about are read from where the resume can find them:
the declaration from the receipt store (`<state dir>/receipts/<execution>`, written before the graph by
ADR-024 §6 rule 2), the record from the resumed node states, and the observation from the tree the run
named. The tree is recorded in the pausable state at the pause (`ExecutionState::repo_root`), because the
resume is asked for an execution id and a step list and has no workspace of its own.

**D3 — the fourth cause is a value, not a quieter failure.** `SealFailure::RunNotTerminal { state }` (code
`run_not_terminal`) is added to the vocabulary rather than reusing `seal_failed` with a stage called
`paused`, because nothing failed and the remedy — resume — is not the remedy for a key, a wiring or a disk.
This is an additive change to a published enum: a host that matches every `SealFailure` exhaustively gets a
compile error, which is the point of having no wildcard. It is reported as the release's one published
contract change.

**D4 — a second seal is not a second row.** The store is keyed by execution id, so the same observation
sealed twice is `already_sealed` and a changed observation for a sealed digest is refused. The resume path
therefore calls `put` and reports the outcome; it does not carry its own idempotency rule, because a rule in
two places is the shape this module keeps removing.

**D5 — what the record cannot observe, it says.** The resume path has no effect recorder, so a step's
effect set is empty — and the step says why, in its own `expectation_detail`
(`EffectObservation::NotRecorded { reason }`). A met claim beside an empty set is #1676's shape; a met claim
beside an empty set *and* a sentence naming the absence is a record a reader can act on. Re-sealing an empty
observation as if it were a measurement would be that defect with a newer timestamp.

**D6 — a refusal names the tree it checked.** The containment check takes the tree the run declared. The
authority for that tree is the enforcer's own (`workspace_root()`, armed by the assembly with the run's
workspace), not a literal at the call site: two call sites passed `"."` and the sentence they produced was
about the process. `set_workspace_root` exists because the factory has no run and therefore no tree — a
factory-made enforcer was armed with `"."` and every check that named a tree named that dot.

**D7 — the write base is not this decision.** Where a *relative* path resolves for the tool is ADR-027's,
which stays parked: this ADR changes what a refusal says and which tree a permission check compares against,
not `write_base()`. The two are visible together in the 1.19.0 door test, where the step's path is absolute
precisely so the record's claim about the tree does not depend on the base decision — and where the record
names the tree and the absent file when the base did resolve elsewhere.

---

## 3. What this ADR does not do

- It does not give the resume path an effect recorder. D5 is the honest sentence in place of one; the
  recorder is a separate slice with its own cost (a snapshot per step on a resumed frontier).
- It does not report the seal's outcome on `ApproveExecutionOutput`. That DTO is published and constructed
  by five crates; a new field is a contract change this slice does not need, and the record is readable from
  the store by the same door a verifier uses.
- It does not repair state files written before `repo_root` existed. A resume over one seals nothing and
  says so (`seal_failed { stage: "read" }`, naming the missing workspace), which is the same treatment the
  `repository`/`author` fields gave their own absence (#1609).
- It does not touch `.rigorix/**` protection, the sandbox declaration, or the audit envelope.

---

## 4. Consequences

- A host that settles on a paused run gets `run_not_terminal` and resumes it; a host that settles on a
  completed one gets the record of that run. Both are read from the same door.
- A resumed run's record carries an empty effect set per step with a sentence per step. A consumer that
  compares it with a fresh run's must read the sentence; a consumer that only counts paths sees zero. That
  is the limitation D5 states rather than hides.
- Every permission refusal that names a workspace now names the run's, so two runs from two directories no
  longer produce the same sentence about a tree neither used.
- `SealFailure` gained a variant: downstream exhaustive matches break at compile time, by design.

---

## 5. Citations

- #1691 (measurement 1a, AC1/AC2), #1692 (measurement 1b, AC1).
- ADR-024 (the observation, and the rule that the declaration is kept rather than only its digest),
  ADR-023 (a mitigation states what it does not do), ADR-027 (the write base, parked).
- Tests: `engine/tests/a_paused_receipt_is_not_sealed.rs` (the door, at the pause),
  `orchestrator_impl/tests/pause_seal.rs` (the pause, the resume, the row, the replay),
  `engine/tests/the_refusal_names_the_tree_it_checked.rs` (D6, with the CWD deliberately elsewhere).