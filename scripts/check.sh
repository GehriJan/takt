#!/usr/bin/env bash
set -euo pipefail

# Canonical repository guardrail check.
# Run locally before committing (or enable via: git config core.hooksPath .githooks)
# and in GitHub Actions CI (.github/workflows/ci.yml).
#
# Flags:
#   --offline    Pass --offline to cargo clippy and cargo test.
#   --no-pty     Skip scripts/smoke-pty.py even if present.

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

CARGO_FLAGS=()
RUN_PTY=1

for arg in "$@"; do
    case "$arg" in
        --offline)
            CARGO_FLAGS+=(--offline)
            ;;
        --no-pty)
            RUN_PTY=0
            ;;
        *)
            echo "Unknown option: $arg" >&2
            echo "Usage: $0 [--offline] [--no-pty]" >&2
            exit 2
            ;;
    esac
done

echo "==> Checking formatting (cargo fmt --check)"
cargo fmt --check

echo "==> Checking src/domain/ purity boundary"
DOMAIN_FORBIDDEN='(^|[^[:alnum:]_])(cpal|ratatui|crossterm|std::fs|std::io|crate::audio|crate::tui|crate::config)([^[:alnum:]_]|$)'
DOMAIN_VIOLATIONS=""
while IFS= read -r file; do
    # Strip // line comments before checking code lines.
    matches="$(sed 's|//.*||' "$file" | grep -En "$DOMAIN_FORBIDDEN" || true)"
    if [[ -n "$matches" ]]; then
        DOMAIN_VIOLATIONS+="$file:"$'\n'"$matches"$'\n'
    fi
done < <(find src/domain -name '*.rs' | sort)

if [[ -n "$DOMAIN_VIOLATIONS" ]]; then
    echo "ERROR: src/domain/ must not import audio, TUI, config, or filesystem I/O:" >&2
    printf '%s' "$DOMAIN_VIOLATIONS" >&2
    exit 1
fi

echo "==> Checking GLOSSARY.md avoided synonyms in src/"
GLOSSARY_AVOIDED='(^|[^[:alnum:]_])(measure|measures|time_sig|time sig|pulse_unit|pulse unit|speed|speeds|velocity|velocities|voice_bank|voice bank|playlist|playlists|studio_mode|studio mode|edit_mode|edit mode|stage_mode|stage mode|focus_mode|focus mode)([^[:alnum:]_]|$)'
GLOSSARY_VIOLATIONS=""
while IFS= read -r file; do
    matches="$(sed 's|//.*||' "$file" | grep -Ein "$GLOSSARY_AVOIDED" || true)"
    if [[ -n "$matches" ]]; then
        GLOSSARY_VIOLATIONS+="$file:"$'\n'"$matches"$'\n'
    fi
done < <(find src -name '*.rs' | sort)

if [[ -n "$GLOSSARY_VIOLATIONS" ]]; then
    echo "ERROR: Avoided GLOSSARY.md synonym found in code (use canonical domain terms):" >&2
    printf '%s' "$GLOSSARY_VIOLATIONS" >&2
    exit 1
fi

echo "==> Checking clippy suppressions"
DISALLOWED_ALLOWS="$(grep -rn 'allow(clippy::too_many_arguments)' src/ || true)"
if [[ -n "$DISALLOWED_ALLOWS" ]]; then
    echo "ERROR: Do not suppress clippy::too_many_arguments; bundle related fields into a struct:" >&2
    printf '%s\n' "$DISALLOWED_ALLOWS" >&2
    exit 1
fi

echo "==> Running clippy (cargo clippy --all-targets -- -D warnings)"
cargo clippy ${CARGO_FLAGS[@]+"${CARGO_FLAGS[@]}"} --all-targets -- -D warnings

echo "==> Running unit tests (cargo test)"
cargo test ${CARGO_FLAGS[@]+"${CARGO_FLAGS[@]}"}

if [[ "$RUN_PTY" -eq 1 && -f scripts/smoke-pty.py ]]; then
    echo "==> Running PTY smoke tests (scripts/smoke-pty.py)"
    python3 -B scripts/smoke-pty.py ${CARGO_FLAGS[@]+"${CARGO_FLAGS[@]}"}
fi

echo "==> All checks passed."
