#!/usr/bin/env bash
# Usage: check-local-paths.sh [<git log revisions>...]
# With no revisions we check the tree, otherwise only the lines those commits add.
set -euo pipefail
pattern='/home/[a-z]|/Users/[A-Za-z]|[A-Za-z]:\\Users\\|~/Projects|/mnt/shared|/run/user/'
if [ $# -eq 0 ]; then
  hits=$(git grep -nE "$pattern" -- docs/agents || true)
else
  hits=$(git log -p --format= "$@" -- docs/agents | grep -E '^\+' | grep -E "$pattern" || true)
fi
if [ -n "$hits" ]; then
  echo "Plan files name a local path; use a repo-relative path or the repo's name:" >&2
  echo "$hits" >&2
  exit 1
fi
