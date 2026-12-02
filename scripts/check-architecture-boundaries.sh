#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

context_sources=(
  src/context/error.rs
  src/context/machine.rs
  src/context/switch.rs
  src/context/arch/mod.rs
  src/context/arch/x86_64.rs
)

if grep -nE 'crate::(routine|stack)|use[[:space:]]+crate::(routine|stack)' "${context_sources[@]}"; then
  printf 'PROHIBIDO: context no puede depender de routine ni stack\n' >&2
  exit 1
fi
