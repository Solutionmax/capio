#!/usr/bin/env bash
# Builds Capio for Ubuntu inside the 24.04 build image. Usage: ./build.sh [check|test|release|deb] (default: check)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
cache=/data/capio-linux-build
# One target folder per checkout (worktrees build side by side without waiting on each other).
target="$cache/target/$(printf %s "$here" | md5sum | cut -c1-8)"; mkdir -p "$target"
docker image inspect capio-linux-build:24.04 >/dev/null 2>&1 || docker build -q -t capio-linux-build:24.04 -f "$here/packaging/Dockerfile.build" "$here/packaging"
run() { docker run --rm -u "$(id -u):$(id -g)" -e CARGO_TARGET_DIR=/target -v "$cache/cargo:/cargo" -v "$target:/target" -v "$here:/src" capio-linux-build:24.04 bash -c "$1"; }
case "${1:-check}" in
  check) run "cargo check --all-targets 2>&1" ;;
  test) run "cargo test 2>&1" ;;
  release) run "cargo build --release 2>&1 && cp /target/release/capio /src/target-capio" ;;
  deb) run "cargo build --release 2>&1 && packaging/make-deb.sh /target/release/capio" ;;
  *) echo "usage: $0 [check|test|release|deb]"; exit 2 ;;
esac
