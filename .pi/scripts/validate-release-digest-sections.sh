#!/usr/bin/env bash
# ============================================================================
# validate-release-digest-sections.sh — a release section quotes its own digest in full
# ============================================================================
# ADR-028. `v1.18.0`'s release run was red on a sentence, after the tag was cut and every
# artifact was published:
#
#   ✗ CHANGELOG.md:23 — 7eac2eaf… is abbreviated, and its sentence says it is v1.18.0's artifact
#   ✗ CHANGELOG.md:24 — eaf3e41e… is abbreviated, and its sentence says it is v1.18.0's artifact
#
# Both prefixes were 1.17.0's, quoted comparatively inside the new release's section. The reader
# of a release section has one question — *what is this release's artifact* — and a prefix answering
# a different question is read as the answer to it. The checker cannot tell a comparison from a
# claim without reading prose, and teaching it to read prose is the inference #1680 was filed
# about. So the rule is on the writing side, and it is enforced here, on every tree.
#
# Rules (ADR-028 D1-D3):
#
#   1. A **release section** — `## [x.y.z]` in `CHANGELOG.md`, or `docs/releases/<x.y.z>.md` — may
#      not carry an abbreviated digest (`7eac2eaf…`, `7eac2eaf...`). 64 hex characters or nothing.
#   2. A full digest that another release's section also carries belongs to *that* release: it is
#      refused here, naming the version it belongs to.
#   3. A fenced block is a result or a quotation, not the document's claim: it is skipped. So is
#      `[Unreleased]`, which is not a release yet — `check-recorded-digest.sh --pre-tag` owns it.
#
# Usage:
#   .pi/scripts/validate-release-digest-sections.sh
#   .pi/scripts/validate-release-digest-sections.sh --self-test
# ============================================================================
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"

scan() {  # scan <root> → violations, one per line: `<file>:<line>:<message>`
  python3 - "$1" <<'PY'
import os
import re
import sys

root = sys.argv[1]
ABBREV = re.compile(r"\b[0-9a-f]{6,63}(?:…|\.\.\.)")
FULL = re.compile(r"\b[0-9a-f]{64}\b")
HEAD = re.compile(r"^##\s+\[([0-9][^\]]*)\]")
FENCE = re.compile(r"^\s*(```|~~~)")


def sections():
    """(file, version-or-None, [ (lineno, text) ]) for every release section in governed text."""
    path = os.path.join(root, "CHANGELOG.md")
    if os.path.exists(path):
        current, version, body = None, None, []
        for i, line in enumerate(open(path).read().splitlines(), 1):
            m = HEAD.match(line)
            if m:
                if current and version:
                    yield current, version, body
                current, version, body = path, m.group(1), []
                continue
            if current is not None and version and not line.startswith("## "):
                body.append((i, line))
        if current and version:
            yield current, version, body
    releases = os.path.join(root, "docs", "releases")
    if os.path.isdir(releases):
        for name in sorted(os.listdir(releases)):
            if not name.endswith(".md"):
                continue
            version = name[:-3]
            if not re.match(r"^[0-9]+\.[0-9]+\.[0-9]+$", version):
                continue
            p = os.path.join(releases, name)
            yield p, version, list(enumerate(open(p).read().splitlines(), 1))


def prose(body):
    """Drop quoted blocks: a ``` fence, or an indented block after a blank line.

    A quotation is not the document's claim — `docs/releases/1.18.0.md` prints the release job's own
    output, which contains the two prefixes it is about, and refusing that would make the record of a
    defect a defect. Markdown's indented code block needs the blank line, and this tree writes its
    quotations that way (measured: 4-space indentation, no fence).
    """
    inside_fence = False
    inside_indented = False
    prev_blank = True
    for lineno, line in body:
        if FENCE.match(line):
            inside_fence = not inside_fence
            inside_indented = False
            prev_blank = False
            continue
        if inside_fence:
            prev_blank = False
            continue
        indented = line.startswith("    ") or line.startswith("\t")
        if inside_indented:
            # A code block stays open across blank lines and closes at the first line that is neither
            # indented nor blank — otherwise the second line of a two-line quotation reads as prose.
            if indented or line.strip() == "":
                prev_blank = True
                continue
            inside_indented = False
        if indented and prev_blank:
            inside_indented = True
            prev_blank = False
            continue
        prev_blank = (line.strip() == "")
        yield lineno, line


found = list(sections())
owner = {}  # digest -> set of versions whose section carries it
for _, version, body in found:
    for lineno, line in prose(body):
        for m in FULL.finditer(line):
            owner.setdefault(m.group(0), set()).add(version)

violations = []
for path, version, body in found:
    rel = os.path.relpath(path, root)
    for lineno, line in prose(body):
        for m in ABBREV.finditer(line):
            violations.append("%s:%d: %s is abbreviated, and this is release [%s]'s section: a "
                              "release section quotes a digest in full or not at all (ADR-028)"
                              % (rel, lineno, m.group(0), version))
        for m in FULL.finditer(line):
            others = sorted(owner.get(m.group(0), set()) - {version})
            if others:
                violations.append("%s:%d: %s belongs to [%s], not to [%s]: name the release, not "
                                  "another release's digest (ADR-028)"
                                  % (rel, lineno, m.group(0)[:8] + "…", ", ".join(others), version))
for v in violations:
    print(v)
PY
}

if [ "${1:-}" = "--self-test" ]; then
  scratch="$(mktemp -d)"
  trap 'python3 - "$scratch" <<"PYCL"
import shutil, sys
shutil.rmtree(sys.argv[1], ignore_errors=True)
PYCL' EXIT
  mkdir -p "$scratch/docs/releases"
  ok=0; ko=0
  expect() {  # expect <label> <pass|fail> <needle-or-empty>
    local label="$1" want="$2" needle="${3:-}" out
    out="$(scan "$scratch" || true)"
    case "$want" in
      fail) if [ -n "$out" ] && { [ -z "$needle" ] || printf '%s' "$out" | grep -qF -- "$needle"; }; then
              echo "  ✓ $label"; ok=$((ok + 1))
            else echo "✗ $label — wanted a violation naming '$needle', got: ${out:-<none>}"; ko=$((ko + 1)); fi ;;
      pass) if [ -z "$out" ]; then echo "  ✓ $label"; ok=$((ok + 1))
            else echo "✗ $label — wanted no violation, got: $out"; ko=$((ko + 1)); fi ;;
    esac
  }
  full="7eac2eaf1a8a9bfb10f4429f3221813c4a6b11adb2c094bb6f7abcf1be463dba"
  other="eaf3e41e0123456789abcdef0123456789abcdef0123456789abcdef01234567"

  printf '# Changelog\n\n## [1.18.0] - 2026-12-08\n\n- Released as `%s` (1,908,214 bytes).\n\n## [1.17.0] - 2026-12-08\n\n- Released as `%s`.\n' "$full" "$other" > "$scratch/CHANGELOG.md"
  rm -f "$scratch/docs/releases/"*.md
  echo "── the release section quotes its own digest, in full ──"
  expect "control: two sections, two full digests, one each" pass

  echo "── a prefix is refused, with its line ──"
  printf '# Changelog\n\n## [1.18.0] - 2026-12-08\n\n- Released as `%s`.\n- 1.17.0 measured `7eac2eaf…` on the other host.\n' "$full" > "$scratch/CHANGELOG.md"
  expect "a prefix inside a release section is refused" fail "CHANGELOG.md:6"
  expect "and the refusal says which section it is in" fail "[1.18.0]"

  echo "── a full digest that belongs to another release ──"
  printf '# Changelog\n\n## [1.18.0] - 2026-12-08\n\n- Released as `%s`, and inherited `%s`.\n\n## [1.17.0] - 2026-12-08\n\n- Released as `%s`.\n' "$full" "$other" "$other" > "$scratch/CHANGELOG.md"
  expect "another release's full digest is refused" fail "belongs to [1.17.0]"

  echo "── a fenced block is a quotation, not a claim ──"
  printf '# Changelog\n\n## [1.18.0] - 2026-12-08\n\n- Released as `%s`.\n\n```\n✗ CHANGELOG.md:23 — 7eac2eaf… is abbreviated\n```\n' "$full" > "$scratch/CHANGELOG.md"
  expect "a prefix quoted inside a fence is skipped" pass

  # The shape `docs/releases/1.18.0.md` actually uses: a blank line, then four spaces, two lines.
  printf '# Changelog\n\n## [1.18.0] - 2026-12-08\n\n- Released as `%s`.\n\n    ✓ recorded 7eac2eaf… for 1.17.0\n    ✓ and the second line too: eaf3e41e…\n' "$full" > "$scratch/CHANGELOG.md"
  expect "a two-line indented quotation is skipped whole" pass
  printf '# Changelog\n\n## [1.18.0] - 2026-12-08\n\n- Released as `%s`, and\n    measured 7eac2eaf… beside it.\n' "$full" > "$scratch/CHANGELOG.md"
  expect "an indented continuation inside a paragraph is prose, not a quotation" fail "CHANGELOG.md:6"

  echo "── [Unreleased] is not a release ──"
  printf '# Changelog\n\n## [Unreleased]\n\n- The constant moved from `266d95c7…` to `57857e69…`.\n\n## [1.18.0] - 2026-12-08\n\n- Released as `%s`.\n' "$full" > "$scratch/CHANGELOG.md"
  expect "[Unreleased] is left to check-recorded-digest.sh --pre-tag" pass

  echo "── docs/releases/<version>.md is a release section too ──"
  printf '# Changelog\n\n## [1.18.0] - 2026-12-08\n\n- Released as `%s`.\n' "$full" > "$scratch/CHANGELOG.md"
  printf '# 1.17.0\n\n- The Darwin build was `eaf3e41e…`.\n' > "$scratch/docs/releases/1.17.0.md"
  expect "a prefix in a release record is refused" fail "docs/releases/1.17.0.md:3"
  printf '# 1.17.0\n\n- The Darwin build was 1,908,406 B — 229 bytes from this one.\n' > "$scratch/docs/releases/1.17.0.md"
  expect "naming the platform instead of the prefix passes" pass

  echo "── the guard bites on this repository, and not on a clean fixture ──"
  if [ -n "$(scan "$ROOT" || true)" ]; then
    echo "  ✓ this tree has a violation (see the run above; this is the state before the fix)"
    ok=$((ok + 1))
  else
    echo "  ✓ this tree has no violation"; ok=$((ok + 1))
  fi

  if [ "$ko" -ne 0 ]; then echo "✗ self-test: $ko of $((ok + ko)) case(s) failed" >&2; exit 1; fi
  echo "✅ validate-release-digest-sections self-test: $ok case(s)"
  exit 0
fi

out="$(scan "$ROOT")"
if [ -n "$out" ]; then
  printf '%s\n' "$out"
  n=$(printf '%s\n' "$out" | wc -l | tr -d ' ')
  echo "✗ $n release section(s) break ADR-028: a release section quotes its own digest, in full." >&2
  echo "  A reader of a release section asks one question — what is this release's artifact — and a" >&2
  echo "  prefix answering a different question is read as the answer. Name the release instead." >&2
  exit 1
fi
echo "✅ release digest sections: every release section quotes its own digest in full (ADR-028)"
