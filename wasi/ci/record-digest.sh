#!/usr/bin/env bash
# record-digest.sh — the number a tag cannot know until it exists, written before it exists
#
#   bash wasi/ci/record-digest.sh 1.17.0              build, then record the digest in the CHANGELOG
#   bash wasi/ci/record-digest.sh 1.17.0 --dry-run    build, print the line, write nothing
#   bash wasi/ci/record-digest.sh --verify 1.17.0     build, compare with what is recorded
#   bash wasi/ci/record-digest.sh --self-test         prove each refusal bites
#
# # Why this exists
#
# `v1.17.0`'s release run (`48046842362`) published six crates, the npm module and the release
# page — every publish job `success` — and failed its last verification job on one line:
#
#     ✗ no document records a digest for v1.17.0 — the release has an address and the docs do not say what it is
#
# The job checks out `$GITHUB_REF_NAME`, so it reads the document *inside the tagged tree*, and the
# digest it looks for is produced by the same run, after that tree exists. The row is unreachable on
# a first run by construction (#1702). The two escapes were: move the tag (which breaks the one thing
# the tag certifies — that the artifact verified is the artifact under it), or produce the number
# before the tag and write it down. This is the second.
#
# The artifact is byte-reproducible from a tree — `build.sh` pins the target, the panic strategy,
# the profile and the path remapping — so a digest measured on `main` before the tag is the digest
# the release run builds from the tag, and `--verify` re-derives it to say so.
#
# Refusals are named, not silent:
#
#   * the tag already exists            — a tag that is already cut cannot be given a number after
#                                         the fact; that was v1.17.0's red row, and writing the line
#                                         afterwards means the tagged tree does not carry it;
#   * the CHANGELOG has no section      — run RELEASING.md step 2 first; a digest recorded in a
#                                         section nobody reads denotes an artifact nobody reads;
#   * a different digest is recorded    — never overwritten. Two numbers for one tag is #1509.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
CHANGELOG="$ROOT/CHANGELOG.md"
MODE="record"
VERSION=""
ARTIFACT=""
DRY_RUN=false
# The artifact is reproducible **per host**, and the release builds on `ubuntu-latest`. Measured while
# this script was written: the tagged tree `ef532562` builds `7eac2eaf…` (1,908,177 B) on ubuntu-latest
# and `eaf3e41e…` (1,908,406 B) on this macOS host — same tree, same toolchain version, 229 bytes apart.
# A number recorded here would denote an artifact nobody downloads, which is #1509 exactly. So the
# platform is an argument with a default, and a recording made anywhere else is refused.
RELEASE_PLATFORM="ubuntu-latest"
PLATFORM="$(uname -s)"

usage() { sed -n '2,8p' "$0" | sed 's/^# \{0,1\}//' >&2; }

while [ $# -gt 0 ]; do
  case "$1" in
    --verify) MODE="verify"; shift ;;
    --self-test) MODE="self-test"; shift ;;
    --dry-run) DRY_RUN=true; shift ;;
    --platform) [ $# -ge 2 ] || { echo "record-digest: --platform needs a label" >&2; exit 2; }; PLATFORM="$2"; shift 2 ;;
    --artifact) [ $# -ge 2 ] || { echo "record-digest: --artifact needs a path" >&2; exit 2; }; ARTIFACT="$2"; shift 2 ;;
    --changelog) [ $# -ge 2 ] || { echo "record-digest: --changelog needs a path" >&2; exit 2; }; CHANGELOG="$2"; shift 2 ;;
    --root) [ $# -ge 2 ] || { echo "record-digest: --root needs a directory" >&2; exit 2; }; ROOT="$2"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    -*) echo "record-digest: unknown argument '$1'" >&2; usage; exit 2 ;;
    *) VERSION="${1#v}"; shift ;;
  esac
done

[ -n "$VERSION" ] || [ "$MODE" = "self-test" ] || { usage; exit 2; }

# ── the platform the number is for ───────────────────────────────────────────
require_release_platform() {
  if [ "$PLATFORM" = "$RELEASE_PLATFORM" ]; then
    return 0
  fi
  echo "record-digest: this host builds a different artifact from the one the release publishes." >&2
  echo "               the release builds on $RELEASE_PLATFORM; this host is '$PLATFORM'." >&2
  echo "               measured: tree ef532562 → 7eac2eaf… (1,908,177 B) on ubuntu-latest," >&2
  echo "                          tree ef532562 → eaf3e41e… (1,908,406 B) on $(uname -s)." >&2
  echo "               A digest measured here denotes an artifact nobody downloads (#1509, #1702)." >&2
  echo "               Run it where the release runs: --platform $RELEASE_PLATFORM." >&2
  exit 1
}

tag_exists() { git -C "$ROOT" rev-parse -q --verify "refs/tags/v$1" >/dev/null 2>&1; }
sha256_of() { python3 -c 'import hashlib,sys;print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$1"; }
bytes_of() { wc -c < "$1" | tr -d ' '; }

build_it() {
  # The one command that produces the artifact, so "it built here" and "it built for the release"
  # are the same statement.
  if [ -n "$ARTIFACT" ]; then
    [ -f "$ARTIFACT" ] || { echo "record-digest: no artifact at $ARTIFACT" >&2; exit 2; }
    return 0
  fi
  bash "$HERE/build.sh" >/dev/null
  ARTIFACT="$ROOT/target/wasm32-wasip1/release/rigorix_gate_wasi.wasm"
  [ -f "$ARTIFACT" ] || { echo "record-digest: build.sh produced no artifact at $ARTIFACT" >&2; exit 1; }
}

# The full 64-hex digests recorded in `<version>`'s CHANGELOG section, one per line. A prefix is not
# a digest (#1509) and is not read as one here either.
recorded_digests() {  # $1 file, $2 version → prints every full digest in that version's section
  python3 - "$1" "$2" <<'PY'
import re, sys
path, version = sys.argv[1], sys.argv[2]
try:
    text = open(path).read()
except OSError:
    sys.exit(0)
lines = text.splitlines()
head = re.compile(r'^##\s+\[?v?' + re.escape(version) + r'\]?(\s|$)')
start = None
for i, line in enumerate(lines):
    if head.match(line):
        start = i
        break
if start is None:
    sys.exit(0)
end = len(lines)
for j in range(start + 1, len(lines)):
    if lines[j].startswith('## '):
        end = j
        break
seen = []
for line in lines[start:end]:
    for m in re.finditer(r'\b[0-9a-f]{64}\b', line):
        if m.group(0) not in seen:
            seen.append(m.group(0))
print("\n".join(seen))
PY
}

record_line() {  # $1 digest, $2 bytes → the bullet, one template, so the wording cannot drift
  local digest="$1" size="$2" tree
  tree="$(git -C "$ROOT" rev-parse --short=8 HEAD 2>/dev/null || echo unknown)"
  printf -- '- **`v%s`'"'"'s WASI artifact** is `%s` (%s bytes), built by `wasi/ci/build.sh` for `wasm32-wasip1`\n  from the tree at `%s`, recorded **before the tag existed** so the release run can verify it (#1702).\n  `wasi/ci/check-recorded-digest.sh v%s` compares this number with the release page'"'"'s.\n' \
    "$VERSION" "$digest" "$size" "$tree" "$VERSION"
}

# ── record ───────────────────────────────────────────────────────────────────
do_record() {
  require_release_platform
  if tag_exists "$VERSION"; then
    echo "record-digest: tag v$VERSION already exists — a digest recorded now denotes an artifact the tag's" >&2
    echo "               tree does not carry, which is the red row this script exists to prevent (#1702)." >&2
    echo "               Cut the next release's number before the tag, or use --verify on a tag already cut." >&2
    exit 1
  fi
  if ! grep -qE "^## \[?v?${VERSION//./\\.}\]?" "$CHANGELOG"; then
    echo "record-digest: $CHANGELOG has no '## [$VERSION]' section — run RELEASING.md step 2 first, so the" >&2
    echo "               digest lands in the section that names this release." >&2
    exit 1
  fi
  build_it
  local digest size existing
  digest="$(sha256_of "$ARTIFACT")"
  size="$(bytes_of "$ARTIFACT")"
  existing="$(recorded_digests "$CHANGELOG" "$VERSION")"
  if [ -n "$existing" ] && [ "$existing" != "$digest" ]; then
    echo "record-digest: $CHANGELOG already records a different digest for $VERSION:" >&2
    echo "                 recorded: $existing" >&2
    echo "                 built:    $digest" >&2
    echo "               Two numbers for one tag is the defect #1509 fixed. Neither is overwritten here." >&2
    exit 1
  fi
  if [ -n "$existing" ]; then
    echo "✓ $VERSION already records $digest, and this build reproduces it ($size bytes)"
    exit 0
  fi
  if [ "$DRY_RUN" = true ]; then
    echo "── would record into $CHANGELOG, under '## [$VERSION]':"
    record_line "$digest" "$size"
    echo "── dry run: nothing written"
    exit 0
  fi
  # The bullet goes at the top of the section's body: a reader of the release entry meets the
  # artifact before the prose, and `check-recorded-digest.sh` reads the whole section anyway.
  python3 - "$CHANGELOG" "$VERSION" "$(record_line "$digest" "$size")" <<'PY'
import re, sys
path, version, bullet = sys.argv[1], sys.argv[2], sys.argv[3]
lines = open(path).read().splitlines(keepends=True)
head = re.compile(r'^##\s+\[?v?' + re.escape(version) + r'\]?(\s|$)')
for i, line in enumerate(lines):
    if head.match(line):
        insert = i + 1
        if insert < len(lines) and lines[insert].strip() == '':
            insert += 1
        # A blank line after the block as well as before it: without it the release's own prose is
        # glued to the bullet's last line and reads as one sentence (measured on the first recording
        # for 1.18.0: "…compares this number with the release page's.The gate's verdict became an
        # artefact an auditor can check"). The block is a paragraph, so it ends like one.
        lines.insert(insert, '\n' + bullet.rstrip('\n') + '\n\n')
        break
else:
    sys.exit(1)
open(path, 'w').write(''.join(lines))
PY
  echo "✓ recorded $digest ($size bytes) for $VERSION in $CHANGELOG"
}

# ── verify: does the recorded number equal a fresh build of this tree? ───────
do_verify() {
  require_release_platform
  build_it
  local digest existing found=0 mismatch=0 d
  digest="$(sha256_of "$ARTIFACT")"
  existing="$(recorded_digests "$CHANGELOG" "$VERSION")"
  if [ -z "$existing" ]; then
    echo "verify: $CHANGELOG records no digest for $VERSION — nothing to compare a build against." >&2
    echo "        Recorded: none. Built: $digest. A tag whose number was never written down (#1702)." >&2
    exit 1
  fi
  while IFS= read -r d; do
    [ -n "$d" ] || continue
    found=$((found + 1))
    if [ "$d" != "$digest" ]; then
      mismatch=$((mismatch + 1))
      echo "✗ $CHANGELOG records $d for $VERSION and this tree builds $digest" >&2
      echo "  ({ $(bytes_of "$ARTIFACT") } bytes from $ARTIFACT)" >&2
    fi
  done <<EOF
$existing
EOF
  if [ "$mismatch" -gt 0 ]; then
    exit 1
  fi
  echo "✅ $VERSION records $digest at $found place(s), and this tree rebuilds it ($(bytes_of "$ARTIFACT") bytes)"
}

# ── self-test: each refusal, planted and proved ─────────────────────────────
do_self_test() {
  local ok=0 ko=0
  ST_TMP="$(mktemp -d)"
  tmp="$ST_TMP"
  # The scratch dir is deleted when the script exits: `local` would be gone by then, so the trap reads
  # a variable that outlives the function.
  # The cleanup is not the verdict. `find -type f -delete` leaves the scratch repository's empty
  # directories behind, `rmdir` then fails on a non-empty directory, and a failing last command in an
  # EXIT trap becomes the script's exit status — so a self-test that passed 11/11 exited 1 (measured,
  # run 48075116033; the same script exited 1 here, hidden by `| tail`). The tree is removed with one
  # call that cannot fail, and the trap says so.
  trap 'python3 -c "import shutil,sys;shutil.rmtree(sys.argv[1],ignore_errors=True)" "$ST_TMP" || true' EXIT
  # A fixture artifact: the digest is the subject here, and a real build would test cargo.
  printf 'wasm fixture\n' > "$tmp/artifact.wasm"
  local good bad
  good="$(sha256_of "$tmp/artifact.wasm")"
  bad="00000000000000000000000000000000000000000000000000000000000000ff"

  case_() {  # case_ <label> <expect ok|refuse> <changelog body> <version> [extra args...]
    local label="$1" expect="$2" body="$3" version="$4"; shift 4
    printf '%s\n' "$body" > "$tmp/CHANGELOG.md"
    local out status=0
    out="$(bash "$0" --verify "$version" --platform "$RELEASE_PLATFORM" --artifact "$tmp/artifact.wasm" --changelog "$tmp/CHANGELOG.md" "$@" 2>&1)" || status=$?
    if [ "$expect" = ok ] && [ "$status" -eq 0 ]; then
      printf '  ✅ %s\n' "$label"; ok=$((ok + 1))
    elif [ "$expect" = refuse ] && [ "$status" -ne 0 ]; then
      printf '  ✅ %s (refused: %s)\n' "$label" "$(printf '%s' "$out" | grep -E '^✗|^verify:' | head -1)"
      ok=$((ok + 1))
    else
      printf '  ❌ %s (expected %s, exit %d)\n' "$label" "$expect" "$status"; ko=$((ko + 1))
      printf '%s\n' "$out" | sed 's/^/      /'
    fi
  }

  case_ "a recorded digest that equals the build passes" ok \
    "$(printf '# Changelog\n\n## [9.9.9] - 2026-01-01\n\n- the artifact is `%s`.\n' "$good")" "9.9.9"
  case_ "a recorded digest that does not equal the build is refused" refuse \
    "$(printf '# Changelog\n\n## [9.9.9] - 2026-01-01\n\n- the artifact is `%s`.\n' "$bad")" "9.9.9"
  case_ "a version with no recorded digest is refused, not passed" refuse \
    "$(printf '# Changelog\n\n## [9.9.9] - 2026-01-01\n\n- no number here.\n')" "9.9.9"
  case_ "a prefix is not read as a digest (#1509)" refuse \
    "$(printf '# Changelog\n\n## [9.9.9] - 2026-01-01\n\n- the artifact is `%s…`.\n' "${good:0:8}")" "9.9.9"

  # A record refuses when the tag is already cut. The tag state is built here rather than borrowed from
  # this checkout: `actions/checkout` on a pull request fetches one commit and no tags, so a fixture that
  # asked `git rev-parse refs/tags/v1.17.0` passed on a laptop and failed in CI (measured, run 48073085972).
  mkdir -p "$tmp/repo"
  # The identity is the fixture's, on every command that needs one: a CI runner has none configured, and
  # an annotated tag needs a *tagger* as well as an author (measured: run 48073679717, job 147503413337,
  # `fatal: empty ident name`). A fixture that inherits the host's git config is a fixture about the host.
  gitq() { git -C "$tmp/repo" -c user.email=fixture@example.com -c user.name=fixture "$@"; }
  gitq init -q . || { printf '  ❌ the tag fixture could not be built\n'; exit 1; }
  gitq commit -q --allow-empty -m "the release section" || { printf '  ❌ the fixture commit failed\n'; exit 1; }
  gitq tag -a v9.9.9 -m "a tag that already exists" || { printf '  ❌ the fixture tag failed\n'; exit 1; }
  printf '# Changelog\n\n## [9.9.9] - 2026-01-01\n\n- the release notes.\n' > "$tmp/repo/CHANGELOG.md"
  local rec_out status=0
  rec_out="$(bash "$0" 9.9.9 --platform "$RELEASE_PLATFORM" --artifact "$tmp/artifact.wasm" --changelog "$tmp/repo/CHANGELOG.md" --root "$tmp/repo" 2>&1)" || status=$?
  if [ "$status" -ne 0 ] && printf '%s' "$rec_out" | grep -q 'already exists'; then
    printf '  ✅ recording against a tag that already exists is refused (%s)\n' "$(printf '%s' "$rec_out" | head -1)"
    ok=$((ok + 1))
  else
    printf '  ❌ recording against an existing tag was not refused (status %d)\n' "$status"; ko=$((ko + 1))
  fi

  # A version with no section is refused: the digest would land where nothing reads it.
  status=0
  rec_out="$(bash "$0" 9.9.8 --platform "$RELEASE_PLATFORM" --artifact "$tmp/artifact.wasm" --changelog "$tmp/repo/CHANGELOG.md" --root "$tmp/repo" 2>&1)" || status=$?
  if [ "$status" -ne 0 ] && printf '%s' "$rec_out" | grep -q 'no .* section'; then
    printf '  ✅ a version with no CHANGELOG section is refused\n'; ok=$((ok + 1))
  else
    printf '  ❌ a version with no CHANGELOG section was accepted\n'; ko=$((ko + 1))
  fi

  # A different digest already recorded is never overwritten (#1509).
  printf '# Changelog\n\n## [9.9.7] - 2026-01-01\n\n- the artifact is `%s`.\n' "$bad" > "$tmp/CHANGELOG.md"
  status=0
  rec_out="$(bash "$0" 9.9.7 --platform "$RELEASE_PLATFORM" --artifact "$tmp/artifact.wasm" --changelog "$tmp/CHANGELOG.md" 2>&1)" || status=$?
  if [ "$status" -ne 0 ] && printf '%s' "$rec_out" | grep -q 'already records a different digest'; then
    printf '  ✅ a different digest already recorded is refused, not overwritten\n'; ok=$((ok + 1))
  else
    printf '  ❌ a different recorded digest was overwritten\n'; ko=$((ko + 1))
  fi

  # Recording writes the line; a second run is idempotent; a dry run writes nothing.
  printf '# Changelog\n\n## [9.9.6] - 2026-01-01\n\n- the release notes.\n' > "$tmp/CHANGELOG.md"
  bash "$0" 9.9.6 --platform "$RELEASE_PLATFORM" --artifact "$tmp/artifact.wasm" --changelog "$tmp/CHANGELOG.md" >/dev/null 2>&1 || true
  if grep -q "$good" "$tmp/CHANGELOG.md"; then
    printf '  ✅ recording writes the built digest into the version section\n'; ok=$((ok + 1))
  else
    printf '  ❌ recording wrote nothing\n'; ko=$((ko + 1))
  fi
  # …and it is a paragraph: the release's own prose must not be glued to the bullet's last line. The
  # fixture below keeps one sentence after the heading, and the claim is that after recording it still
  # begins a line of its own, separated by a blank one (measured on the first 1.18.0 recording, where
  # "…compares this number with the release page's." ran straight into "The gate's verdict became…").
  if python3 - "$tmp/CHANGELOG.md" <<'PYGLUE'
import sys
lines = open(sys.argv[1]).read().splitlines()
head = next(i for i, l in enumerate(lines) if l.startswith('## [9.9.6]'))
start = next(i for i in range(head, len(lines)) if lines[i].startswith('- **`v9.9.6`'))
end = start
while end + 1 < len(lines) and lines[end + 1].startswith('  '):
    end += 1
sys.exit(0 if end + 1 < len(lines) and lines[end + 1] == '' and lines[end + 2] == '- the release notes.' else 1)
PYGLUE
  then
    printf '  ✅ the recorded block is a paragraph: the release prose is not glued to it\n'; ok=$((ok + 1))
  else
    printf '  ❌ the recorded block runs into the release prose (no blank line after it)\n'; ko=$((ko + 1))
  fi
  status=0
  rec_out="$(bash "$0" 9.9.6 --platform "$RELEASE_PLATFORM" --artifact "$tmp/artifact.wasm" --changelog "$tmp/CHANGELOG.md" 2>&1)" || status=$?
  if [ "$status" -eq 0 ] && printf '%s' "$rec_out" | grep -q 'already records'; then
    printf '  ✅ recording twice is idempotent\n'; ok=$((ok + 1))
  else
    printf '  ❌ recording twice was not idempotent (exit %d)\n' "$status"; ko=$((ko + 1))
  fi
  printf '# Changelog\n\n## [9.9.5] - 2026-01-01\n\n- the release notes.\n' > "$tmp/CHANGELOG.md"
  before="$(cat "$tmp/CHANGELOG.md")"
  bash "$0" 9.9.5 --dry-run --platform "$RELEASE_PLATFORM" --artifact "$tmp/artifact.wasm" --changelog "$tmp/CHANGELOG.md" >/dev/null 2>&1 || true
  if [ "$(cat "$tmp/CHANGELOG.md")" = "$before" ]; then
    printf '  ✅ a dry run writes nothing\n'; ok=$((ok + 1))
  else
    printf '  ❌ a dry run wrote to the changelog\n'; ko=$((ko + 1))
  fi

  # The refusal that came from a measurement rather than a worry: a recording made on another host.
  printf '# Changelog\n\n## [9.9.4] - 2026-01-01\n\n- the release notes.\n' > "$tmp/CHANGELOG.md"
  status=0
  rec_out="$(bash "$0" 9.9.4 --platform "Darwin" --artifact "$tmp/artifact.wasm" --changelog "$tmp/CHANGELOG.md" 2>&1)" || status=$?
  if [ "$status" -ne 0 ] && printf '%s' "$rec_out" | grep -q 'different artifact'; then
    printf '  ✅ recording on a host that is not the release platform is refused\n'; ok=$((ok + 1))
  else
    printf '  ❌ a recording on another host was accepted\n'; ko=$((ko + 1))
  fi

  local total=12
  printf 'self-test: %d/%d assertions\n' "$ok" "$total"
  if [ "$ko" -ne 0 ]; then exit 1; fi
  exit 0
}

case "$MODE" in
  self-test) do_self_test ;;
  verify) do_verify ;;
  record) do_record ;;
esac