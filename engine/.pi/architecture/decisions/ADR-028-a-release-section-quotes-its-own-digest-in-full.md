# ADR-028 — A release section quotes its own digest, in full

**Status:** Accepted — decided 2026-12-08, from #1714 and the release run that was red for a sentence.
- **Date:** 2026-12-08
- **Owner:** operator (the rule); implementation: `.pi/scripts/validate-release-digest-sections.sh` (the
  lint), `wasi/ci/check-recorded-digest.sh` (`--pre-tag`), `.github/workflows/release.yml` (the job that
  reads a published tag).
- **Bounded context:** **the release record** — `CHANGELOG.md`'s version sections, `docs/releases/<version>.md`,
  and the two jobs that read them.
- **Supersedes:** nothing. Extends ADR-023 (a mitigation states what it promises and what it does not) and
  #1509's rule that a digest in the docs is the page's digest, quoted.
- **Derived from:** one measurement (§1), not from a preference.

---

## 1. Context — the sentence the release run could not read

`v1.18.0` was tagged, six crates and the npm module were published, and the run was red on one job:

    🔖 Verify the release carries the artifact, and that the docs quote it
      ✅ v1.18.0 carries rigorix_gate_wasi.wasm and its digest
      ✗ CHANGELOG.md:23 — 7eac2eaf… is abbreviated, and its sentence says it is v1.18.0's artifact
      ✗ CHANGELOG.md:24 — eaf3e41e… is abbreviated, and its sentence says it is v1.18.0's artifact

Both prefixes are **1.17.0's**, quoted to make a point about platform reproducibility inside the
`[1.18.0]` section. The rule that refused them is right about what it can see: a release section owns one
artifact, an 8-hex prefix cannot be compared to a page, and the sentence does not say which release it is
talking about. The rule was correct and the writing was wrong.

The obvious repair — teach the checker to read the sentence and tell a comparison from a claim — is the
inference #1680 was filed about: a guard that parses prose to decide what a number is *for*. It would have
to be right about "the artifact is reproducible per host, not across hosts (measured: 7eac2eaf… on Ubuntu,
eaf3e41e… on macOS)", and about every sentence anyone writes after it.

The tag could not move. The fix landed after it (`bcae622d`), and the release run stays red permanently —
which is the cost this ADR exists to stop paying twice.

## 2. Decision

**D1 — a release section quotes a digest only in full, and only its own.** A release section is
`## [x.y.z]` in `CHANGELOG.md`, or `docs/releases/<x.y.z>.md`. Inside it, a `[0-9a-f]{6,63}` followed by
`…` or `...` is a violation, whether or not the sentence says what it is for. 64 hex characters or nothing.

**D2 — another release's digest is named by version, never by prefix.** "1.17.0's artifact was 229 bytes
apart on macOS" is a complete sentence; `eaf3e41e…` in it is a number a reader cannot check. A **full**
digest that another release's section also carries belongs to that release and is refused here naming the
version it belongs to — the one comparison this rule can make without a page.

**D3 — enforced on the writing side, on every tree.** `.pi/scripts/validate-release-digest-sections.sh` is a
gating guard: it runs in the `guards` set locally and in the audit job, so a prefix is refused when the
sentence is written, not when the tag is published. `check-recorded-digest.sh` keeps its strength unchanged:
it still compares every full digest in a section against the page, and still refuses a *subject* prefix on
a tag. `--pre-tag` asks the same question of the pending version's section before the tag exists (#1714).

**D4 — a quotation is not a claim.** A ` ``` ` fence, and an indented code block after a blank line, are
skipped. `docs/releases/1.18.0.md` prints the failing job's own output, prefixes included; a record of a
defect that may not quote the defect is a record nobody can check.

**D5 — the docs half of the release verification reads the release's record, not the tagged tree.** The
artifact half downloads the tag's assets and compares them with the page. The docs half reads `CHANGELOG.md`
and `docs/releases/` from the default branch, because the record is repaired after the tag by design
(`bcae622d`) and a tag that cannot move must not be able to hold the record hostage. The job says which
source it read.

## 3. Consequences

- **A sentence loses a convenient prefix.** The 1.17.0 entry in `CHANGELOG.md` now points at
  `docs/releases/1.17.0.md` instead of quoting two prefixes; `docs/releases/1.17.0.md` says 1,908,406 B
  instead of `eaf3e41e…`. Both say more, by saying less.
- **A published tag's verification can be green after the fact**, and only through D5: the tag certifies
  which tree built the artifact, and the record certifies what the artifact was.
- **Four historical abbreviations had to be repaired to make the rule true on this tree** (§4) — a rule
  that exempts the documents that broke it is not a rule.
- **The cost of a wrong prefix drops from a red release run to a red guard**, on the branch, before the tag.

## 4. What was measured to decide this

    $ bash .pi/scripts/validate-release-digest-sections.sh      # before the reword
    CHANGELOG.md:180: c581eefa… … docs/releases/1.17.0.md:9 (×3) … docs/releases/1.17.0.md:30 …
    docs/releases/1.18.0.md:31,32,42,43 …
    ✗ 9 release section(s) break ADR-028

Of those nine, four were real (`c581eefa…` for the runner image digest, which is now quoted in full from
`actions/action.yml`; a quoted verdict object with two commit prefixes; `eaf3e41e…` for the Darwin build),
and five were quotations (§D4) — which is how the skipping rule got its shape rather than its guess.

## 5. What this does not decide

- It does not say a release section **must** carry a digest. `--pre-tag` leaves "no digest yet" alone; the
  release platform's `--verify` is what requires the number to exist before the tag.
- It does not touch `docs/runbook.md`, which is not a release section: a runbook line naming a tag is
  checked by `check-recorded-digest.sh` against the page.
- It does not make a **prefix** in a test fixture, a constant or a golden a violation. Those are not release
  sections, and the existing skip in `check-recorded-digest.sh` (#1614) stays.
