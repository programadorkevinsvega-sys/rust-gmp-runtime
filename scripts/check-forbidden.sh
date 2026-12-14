#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

fail=0

# On pull requests, enforce all source policies only on files changed by this PR.
# Unmodified legacy files must not block unrelated work.
if [[ -n "${GITHUB_BASE_REF:-}" ]]; then
  git fetch --no-tags origin "${GITHUB_BASE_REF}"
  mapfile -d '' files_to_scan < <(git diff --name-only -z "origin/${GITHUB_BASE_REF}...HEAD" -- '*.rs')
  mapfile -d '' files_to_check < <(git diff --name-only -z "origin/${GITHUB_BASE_REF}...HEAD" -- '*.rs' '*.sh')
else
  mapfile -d '' files_to_scan < <(find src tests benches examples fuzz -type f -name '*.rs' -print0 2>/dev/null)
  mapfile -d '' files_to_check < <(find . -type f \( -name '*.rs' -o -name '*.sh' \) -not -path './.git/*' -not -path './target/*' -print0)
fi

if (( ${#files_to_scan[@]} == 0 )); then
  printf 'No Rust files in the change set; Rust pattern scan skipped.\n'
fi

scan() {
  local pattern=$1
  local reason=$2
  if (( ${#files_to_scan[@]} > 0 )) && grep -nHE "$pattern" "${files_to_scan[@]}" 2>/dev/null; then
    printf 'PROHIBIDO: %s\n' "$reason" >&2
    fail=1
  fi
}

scan '(//|/\*).*\b(TODO|FIXME|XXX|HACK)\b' 'marcadores de trabajo pendiente'
scan '\b(todo|unimplemented)!\s*[\(\[{]' 'todo!/unimplemented!'
scan 'let\s+_\s*(:[^=]+)?=' 'descarte con let _'
scan '\.ok\(\)\s*;' 'Result descartado con .ok();'
scan 'Err\(_\)' 'Err(_) ignora el error'
scan 'map_err\\(\\s*\\|_' 'map_err descarta el error original'

# Machine/worker acceptance tests exercise the production Go-inspired backend.
# Keep legacy Fixed StackManager constructors out of these test paths.
production_test_paths=(
  src/machine/tests.rs
  src/machine/tests
  src/machine/worker/execution/tests.rs
  src/machine/worker/execution/tests
)
if grep -nRHE 'StackManager::new|Routine::new\\(' "${production_test_paths[@]}" 2>/dev/null; then
  printf 'PROHIBIDO: machine/worker tests must use the Go-inspired production StackBackend\\n' >&2
  fail=1
fi

if (( ${#files_to_scan[@]} > 0 )) && grep -nHE '#!?\[allow\(' "${files_to_scan[@]}" 2>/dev/null \
  | grep -v 'allow(unsafe_code)'; then
  printf 'PROHIBIDO: #[allow] (usar #[expect] con motivo y ADR)\n' >&2
  fail=1
fi

if (( ${#files_to_check[@]} > 0 )); then
  while IFS= read -r -d '' file; do
    # git diff --name-only also lists deleted paths; only inspect files that
    # still exist in the candidate checkout.
    [[ -f "$file" ]] || continue
    lines="$(wc -l < "$file")"
    if (( lines > 200 )); then
      printf 'PROHIBIDO: %s tiene %s líneas; el máximo es 200\n' "$file" "$lines" >&2
      fail=1
    fi
  done < <(printf '%s\0' "${files_to_check[@]}")
fi

exit "$fail"
