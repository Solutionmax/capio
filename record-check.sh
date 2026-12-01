#!/usr/bin/env bash
# One real recording of a small corner of the screen with build/Capio.app: Capio's own windows must stay out of the
# picture, the webcam bubble in. Needs Screen Recording for Capio; three squares show for about two seconds.
set -euo pipefail
cd "$(dirname "$0")"
OUT="${1:-build/record-check}"
rm -rf "$OUT"; mkdir -p "$OUT"
OUT_ABS="$(cd "$OUT" && pwd)"
open -n build/Capio.app --args --record-check "$OUT_ABS"
for _ in $(seq 30); do [ -f "$OUT/DONE.txt" ] || [ -f "$OUT/FAILED.txt" ] && break; sleep 1; done
cat "$OUT/record-check.txt" 2>/dev/null || true
[ -f "$OUT/DONE.txt" ] || { echo "record check failed: $(cat "$OUT/FAILED.txt" 2>/dev/null || echo timeout)"; exit 1; }
