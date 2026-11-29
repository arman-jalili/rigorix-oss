# Receipt and Attestation

<!--
Canonical Reference: .pi/architecture/modules/receipt.md
Implements: ADR-024 §4 (the field set), §5 (workspace identity), §6 (the seal's location), §8 (budget), §10 (one module)
Last Updated: 2026-11-13
Module version: 1.0.0
-->

## Overview

A host that submits an execution declares what it expects to happen; the engine records what it
observed. The two are different types in different directions of trust, and that asymmetry is the
contract: a receipt that lies is **refused**, an attestation that lies **cannot be produced**.

## Components

| Component | File Path | Purpose | Canonical Section |
|-----------|-----------|---------|-------------------|
| `Receipt` | `src/receipt/domain/receipt.rs` | the declaration: steps, declared effects, expectations, workspace, sandbox, roles, budget | #receipt |
| `Attestation` | `src/receipt/domain/attestation.rs` | the observation, signed; private constructor | #attestation |
| `ReceiptRefusal` | `src/receipt/domain/refusal.rs` | the closed refusal vocabulary, and `ReceiptVerdict = Verified \| Refused(..)` | #refusals |
| canonical form | `src/receipt/domain/digest.rs` | one function, one digest — what every seal and signature is taken over | #canonical |
| `verify` / `AttestationBuilder` | `src/receipt/application/service.rs` | verify before dispatch; attest after the last step; the state-directory rule | #verify |
| `FileAttestationStore` | `src/receipt/infrastructure/attestation_store.rs` | where a sealed attestation is written, and the refusals that keep it out of the workspace | #store |
| `FileReceiptStore` | `src/receipt/infrastructure/receipt_store.rs` | where the **declaration** is sealed at R0 (ADR-024 §6 rule 2), and what a later reader gets back | #store |
| `SealOutcome` / `SealFailure` | `src/receipt/domain/seal.rs` | what the seal produced, or which of three conditions stopped it — a value with a cause, not an absent field | #seal |

## Receipt

| field | rule |
|---|---|
| `schema_version` | one integer, first in the canonical bytes, unknown ⇒ `SchemaVersion` naming the supported set |
| `workspace` | `{ kind, value }`; `CommitTree` is the only kind 1.15.0 accepts, and an unknown kind is refused |
| `sandbox` | `{ regime: container \| vm, image_digest }` — `none` is **not representable**, so an unisolated run cannot be asked for by omission |
| `steps[].declared_effects` | paths and their content digests, pairwise: a pair that is not a pair is refused, because a comparison that truncated is how an undeclared write passes |
| `steps[].parameters` | scanned at construction; a credential is `SecretInParameters` and the refusal quotes the **path**, never the value |
| `budget` | declared only. `enforced: false` lives on the attestation's echo — nothing here refuses a dispatch |
| `quality_required` | `{ level, source: Caller }`: a receipt is a declaration, so its level is never anything else |

## Attestation

Every field is read from something this execution did. There is no `Default`, no public constructor
and no `Deserialize` for the type — the only path from bytes to a value is
`verify_attestation(bytes, key)`, which checks the HMAC over the canonical body first. A wire mirror
inside the module provides the parsing, so `grep 'impl.*Deserialize.*for Attestation'` finds nothing.

| field | rule |
|---|---|
| `receipt_digest` | echoed from the verified receipt, not restated |
| `steps[]` | observed effects and whether each expectation was met, with the reason when not |
| `quality` | `source: Engine { step_id }` **only** when a step in this execution established a level above the caller's claim; otherwise `source: Caller`, and no field reads as passed |
| `observed_effects` | every path the run changed, with a sha256 of the bytes at seal time — taken around the whole execution, so it is sound whatever the schedule (#1570) |
| `undeclared_writes` | paths the run changed that no step declared, named at the run level (#1570) |
| `steps[].observed_effects` | the paths attributable to that step: exact when its window intersects no other step's, the union with `expectation_detail` naming the overlap otherwise (#1570) |
| `budget` | `{ declared, observed, enforced: false }` |
| `signature` | HMAC-SHA256 over the canonical body, the audit envelope's mechanism; absent when no key is configured (signing is never silently simulated) |

## Where verify is called (#1527 P2)

`run_from_template` verifies the caller's receipt as step **R0**, before the identity gate, the
sequence-policy pipeline, any state write and `build_graph_from_steps`
(`orchestrator/application/orchestrator_impl.rs`). The workspace identity is computed by
`workspace_identity(repo_root)` — `git rev-parse HEAD^{tree}` in the repository the caller named —
and a receipt that names its own tree is compared against *that*, never against its own string.

A refusal becomes `OrchestratorError::ReceiptRefused { kinds, detail }`: `kinds` is every refusal's
stable kind, comma-separated, and `detail` keeps every refusal's own sentence. An identity that
cannot be computed is `WorkspaceIdentityUnavailable`, a refusal of the **run** rather than of the
document, because the receipt may be well-formed and still unverifiable here.

The verified digest then reaches three places and no fourth: `RunOutput::receipt_digest`, the MCP
`ExecutionResult::receipt_digest` (a field, never a new tool name — the five names are frozen), and
the audit envelope's `receipt_digest` reference. It is a **reference** in all three: the sealed bytes
stay in the state directory, so an envelope is not a second copy of a declaration.

What this does not do: the receipt's steps are not yet the plan. R0 proves the declaration was
admissible; deriving the runbook from it is a later change, and until then the caller's `steps` are
what runs — so "the receipt was verified" means "the declaration was admissible", not "the run was
the declaration".

## Where the record lives {#store}

Two records, two files, one rule:

| file | written | contents |
|---|---|---|
| `<state dir>/receipts/<execution_id>.json` | at **R0**, after `verify` and before any gate, state write or graph | the receipt's canonical bytes — the declaration as admitted |
| `<state dir>/attestations/<execution_id>.json` | after the last step, before the envelope | the signed observation |

Both are written as a temporary file plus a rename, and both read before they write: the same canonical
body is already sealed (nothing is written), a different one is `SealedDigestChanged`, and a state
directory that resolves inside the workspace is refused before anything is created.

The receipt seal has one extra check the attestation seal does not need: R0 reads the file back and
compares it against the value it verified. A store that cannot return its own seal would let the
envelope name a digest for bytes that do not exist, which is the state rule 2 exists to end.

`<state dir>/attestations/<execution_id>.json`, one file per execution, written by
`FileAttestationStore` as a temporary file plus a rename. `<state dir>` is `default_state_dir`'s
answer — `RIGORIX_STATE_DIR` when the operator set one, otherwise `<repo>/../.execution-state/<slug>`,
a sibling of the repository.

This replaced a module doc that said the attestation would be persisted "beside the audit envelope, in
the same repository". That was wrong on the ADR's own terms: `<repo>/.rigorix/audit` is inside the
tree the agent's write tools are contained to, so a seal stored there is a seal the agent can lower
before it is evaluated (ADR-024 §6). The envelope store is also ADR-016's `local_unanchored` regime by
design; a signed observation of what a run did has a different job and a different home.

Three refusals, all before a byte is written:

| refusal | when | why it is a refusal rather than a warning |
|---|---|---|
| `StateDirInsideWorkspace` | the resolved state directory is inside the resolved repository | the rule is about where the store *is*: `sub/../.rigorix/state` is refused even though the string does not start with the repository |
| `Unsigned` | no signing key was wired, so the attestation carries no signature | the module's only reader (`verify_attestation`) requires a signature; a file that looks like evidence and cannot be verified is worse than no file, and signing is never simulated |
| `SealedDigestChanged` | a record for this execution exists with a **different** digest | a seal is authoritative: the first record is what every later read resolves, and a second one is refused rather than replacing it. The same canonical body re-signed is the same record and is accepted as already sealed, with nothing written |
| `WriteFailed { stage }` | `create`, `read`, `write` or `rename` failed | "persistence failed" without the stage is not something an operator can act on |

The re-seal comparison is made by the module's own reader: `put` reads the record on disk and runs
`verify_attestation` over it, so the digest it compares is the one the record actually has rather than
a name or a timestamp. `AttestationStoreError::Refused` carries a `ReceiptRefusal`, so the rules the
store enforces are stated once, in the vocabulary a caller already branches on.

The envelope carries the attestation's **digest** and never a copy: one sealed record, one home, no
second trail. A legitimate re-run gets a new `execution_id`; it does not get to overwrite the
evidence of the run before it (ADR-024 §6 rule 3).

## Seal

A run that declared a receipt reports [`SealOutcome`], not an optional digest (#1675): `NotDeclared`
for a run that promised nothing, `Sealed { digest }` for one that was recorded, and
`NeverSealed { cause }` for one that was not — because "there is no digest" is a fact with three
possible causes and a caller that cannot tell them apart can only guess.

| `SealFailure` code | what happened | why it is its own code |
|---|---|---|
| `signing_key_absent` | no key in the process (`RIGORIX_HMAC_KEY` unset or empty) | the remedy is an environment variable, and the refusal names it |
| `sealing_not_wired` | the engine was assembled with `seal: false` | the remedy is the opposite: a key would change nothing, and the decision that moved is the operator's |
| `seal_failed` | a key was present and the store refused, at a named `stage` | the remedy is the store, and the stage says which half |

The three are decided **before** the store is constructed, so a switched-off seal cannot leave a
directory behind and an absent key never reaches `put` to be refused as `Unsigned`. The run's own door
([`run_receipt`]) refuses a process that cannot seal **before dispatch**
(`RunReceiptError::CannotSeal`), and a run that was dispatched and then failed to seal says so with its
execution id (`RunReceiptError::NotSealed`) — until #1675 both arrived as "the run produced no
attestation digest" after the work was already done.

## Verify

1. schema version ∈ supported;
2. sealed digest (when present) = digest of the canonical form;
3. workspace identity = the identity the **engine** computed (never the receipt's own string);
4. sandbox present;
5. every `depends_on` names a step; no cycle; declared effects pairwise;
6. the credential scan — at construction, so nothing downstream copies a secret;
7. the receipt names **this** execution (`refuse_foreign_execution`): a receipt for another run is a
   declaration for a run that is not this one, and an attestation built from it would record this
   run's observations under that run's id. It is a separate function rather than a third argument to
   `verify` because the caller supplies the id — a value derived from the receipt would make every
   call vacuous.

A refusal list is never empty when returned, and a `VerifiedReceipt` is the only way to reach the
`AttestationBuilder`. So "the receipt was refused" and "nothing was dispatched" are one statement.

## The state directory

`default_state_dir` returns `RIGORIX_STATE_DIR` when set, and otherwise a **sibling** of the
repository (`<repo>/../.execution-state/<repo-name>`) — outside the workspace, because the agent's
write tools are contained to `workspace_root` and a seal the agent can rewrite is not a seal.
`refuse_state_dir_inside_workspace` compares resolved paths, so a `sub/../.rigorix/state` spelling is
the same location as `.rigorix/state` and is refused the same way. This is tamper-**evidence**: a
different user with the same path can still read the store, and the ADR says so rather than implying
a permission model that does not exist.

## Tests

`engine/tests/unit/receipt/receipt_verification_test.rs` (19 cases) and
`engine/tests/unit/attestation/attestation_verification_test.rs` (9 cases) assert: each refusal by
variant, the canonical form ignoring member order and not content, the undeclared-write and
digest-mismatch comparisons, the state-directory rule both ways, the budget echo, the two quality
sources, signing and tamper, and the type surface (no `Deserialize`, no `Default`, no `new`).
