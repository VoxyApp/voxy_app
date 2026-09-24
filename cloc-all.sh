#!/usr/bin/env bash
set -euo pipefail

# ─────────────────────────────────────────────────────────────
# cloc-all.sh — run `cloc` on every crate under crates/libs and
# crates/services, printing full per-directory statistics.
# ─────────────────────────────────────────────────────────────

ROOT="${1:-.}"

if ! command -v cloc >/dev/null 2>&1; then
    echo "cloc not found in PATH" >&2
    exit 1
fi

run_cloc() {
    local dir="$1"
    local label="$2"

    [[ -d "$dir" ]] || return

    echo
    echo "════════════════════════════════════════════════════════════════════════════"
    echo "▶  $label"
    echo "   ($dir)"
    echo "════════════════════════════════════════════════════════════════════════════"

    cloc "$dir" \
        --fullpath \
        --not-match-d='(target|\.git)' \
        2>/dev/null
}

for section in libs services; do
    base="$ROOT/crates/$section"
    [[ -d "$base" ]] || continue

    for dir in "$base"/*/; do
        [[ -d "$dir" ]] || continue
        name="$(basename "$dir")"
        run_cloc "$dir" "crates/$section/$name"
    done
done
