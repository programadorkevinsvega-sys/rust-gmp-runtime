#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

mapfile -t context_sources < <(find src/context -type f -name '*.rs' ! -name 'tests.rs' ! -name '*_tests.rs' ! -name 'abi_test_support.rs' -print | sort)

if ((${#context_sources[@]} == 0)); then
  printf 'ERROR: no Rust context sources found\n' >&2
  exit 1
fi

# Catch direct paths such as crate::routine::Routine, including whitespace
# around path separators.
if grep -nHE 'crate[[:space:]]*::[[:space:]]*(routine|stack)([^[:alnum:]_]|$)' "${context_sources[@]}"; then
  printf 'PROHIBIDO: context no puede depender de routine ni stack\n' >&2
  exit 1
fi

# Also inspect complete use declarations: rustfmt permits grouped imports like
# "use crate::{ ... routine, ... };" and can split them across several lines.
if awk '
  function report() {
    if (statement ~ /crate/ && statement ~ /(^|[^[:alnum:]_])(routine|stack)([^[:alnum:]_]|$)/) {
      printf "%s:%d: dependencia prohibida en import: %s\n", FILENAME, start_line, statement
      found = 1
    }
    statement = ""
  }
  {
    line = $0
    if (statement == "" && line ~ /^[[:space:]]*(pub[[:space:]]*(\([^)]*\))?[[:space:]]*)?use[[:space:]]/) {
      statement = line
      start_line = FNR
    } else if (statement != "") {
      statement = statement " " line
    }
    if (statement != "" && statement ~ /;/) {
      report()
    }
  }
  END {
    if (statement != "") report()
    exit found
  }
' "${context_sources[@]}"; then
  :
else
  printf 'PROHIBIDO: context no puede importar routine ni stack desde crate\n' >&2
  exit 1
fi

mapfile -t processor_sources < <(find src/processor -type f -name '*.rs' ! -name 'tests.rs' ! -name '*_tests.rs' -print | sort)

if ((${#processor_sources[@]} == 0)); then
  printf 'ERROR: no Rust processor sources found\n' >&2
  exit 1
fi

# Processor owns its queue mechanism and must not depend on Scheduler policy.
if grep -nHE 'crate[[:space:]]*::[[:space:]]*scheduler([^[:alnum:]_]|$)' "${processor_sources[@]}"; then
  printf 'PROHIBIDO: processor no puede depender de scheduler\n' >&2
  exit 1
fi

# Catch grouped imports such as "use crate::{processor, scheduler};".
if awk '
  function report() {
    if (statement ~ /crate/ && statement ~ /(^|[^[:alnum:]_])scheduler([^[:alnum:]_]|$)/) {
      printf "%s:%d: dependencia prohibida en import: %s\n", FILENAME, start_line, statement
      found = 1
    }
    statement = ""
  }
  {
    line = $0
    if (statement == "" && line ~ /^[[:space:]]*(pub[[:space:]]*(\([^)]*\))?[[:space:]]*)?use[[:space:]]/) {
      statement = line
      start_line = FNR
    } else if (statement != "") {
      statement = statement " " line
    }
    if (statement != "" && statement ~ /;/) {
      report()
    }
  }
  END {
    if (statement != "") report()
    exit found
  }
' "${processor_sources[@]}"; then
  :
else
  printf 'PROHIBIDO: processor no puede importar scheduler desde crate\n' >&2
  exit 1
fi


set --
while IFS= read -r source; do
  set -- "$@" "$source"
done < <(find src/processor -type f -name '*.rs' ! -name 'tests.rs' ! -name '*_tests.rs' -print | sort)

# Processor is an independent logical resource; it must not depend on Machine.
if grep -nHE 'crate[[:space:]]*::[[:space:]]*machine([^[:alnum:]_]|$)' "$@"; then
  printf 'PROHIBIDO: processor no puede depender de machine\n' >&2
  exit 1
fi

# Catch grouped imports such as "use crate::{processor, machine};".
if awk '
  function report() {
    if (statement ~ /crate/ && statement ~ /(^|[^[:alnum:]_])machine([^[:alnum:]_]|$)/) {
      printf "%s:%d: dependencia prohibida en import: %s\n", FILENAME, start_line, statement
      found = 1
    }
    statement = ""
  }
  {
    line = $0
    if (statement == "" && line ~ /^[[:space:]]*(pub[[:space:]]*(\([^)]*\))?[[:space:]]*)?use[[:space:]]/) {
      statement = line
      start_line = FNR
    } else if (statement != "") {
      statement = statement " " line
    }
    if (statement != "" && statement ~ /;/) {
      report()
    }
  }
  END {
    if (statement != "") report()
    exit found
  }
' "$@"; then
  :
else
  printf 'PROHIBIDO: processor no puede importar machine desde crate\n' >&2
  exit 1
fi


mapfile -t platform_sources < <(find src/platform -type f -name '*.rs' ! -name 'tests.rs' ! -name '*_tests.rs' -print | sort)

if ! find src/platform -type f -name '*.rs' -print -quit | grep -q .; then
  printf 'ERROR: no Rust platform sources found\n' >&2
  exit 1
fi

# Platform is an OS boundary and must not depend on Stack policy or types.
if grep -nHE 'crate[[:space:]]*::[[:space:]]*stack([^[:alnum:]_]|$)' "${platform_sources[@]}"; then
  printf 'PROHIBIDO: platform no puede depender de stack\n' >&2
  exit 1
fi

# Catch grouped imports such as "use crate::{platform, stack};".
if awk '
  function report() {
    if (statement ~ /crate/ && statement ~ /(^|[^[:alnum:]_])stack([^[:alnum:]_]|$)/) {
      printf "%s:%d: dependencia prohibida en import: %s\n", FILENAME, start_line, statement
      found = 1
    }
    statement = ""
  }
  {
    line = $0
    if (statement == "" && line ~ /^[[:space:]]*(pub[[:space:]]*(\([^)]*\))?[[:space:]]*)?use[[:space:]]/) {
      statement = line
      start_line = FNR
    } else if (statement != "") {
      statement = statement " " line
    }
    if (statement != "" && statement ~ /;/) report()
  }
  END {
    if (statement != "") report()
    exit found
  }
' "${platform_sources[@]}"; then
  :
else
  printf 'PROHIBIDO: platform no puede importar stack desde crate\n' >&2
  exit 1
fi

mapfile -t stack_sources < <(find src/stack -type f -name '*.rs' ! -name 'tests.rs' ! -name '*_tests.rs' -print | sort)

# Stack may use only the Platform facade, never a concrete OS backend.
if grep -nHE 'crate[[:space:]]*::[[:space:]]*platform[[:space:]]*::[[:space:]]*(linux|macos|windows|syscall)([^[:alnum:]_]|$)' "${stack_sources[@]}"; then
  printf 'PROHIBIDO: stack no puede depender de implementaciones internas de platform\n' >&2
  exit 1
fi


# Runtime is the composition boundary. Internal components must not depend on
# Runtime, its builder, global lifecycle state, or public handles.
mapfile -t component_sources < <(
  find src -type f -name '*.rs' \
    ! -path 'src/runtime/*' \
    ! -name 'tests.rs' ! -name '*_tests.rs' -print | sort
)

if (("${#component_sources[@]}" == 0)); then
  printf 'ERROR: no internal component Rust sources found\\n' >&2
  exit 1
fi

if grep -nHE '(crate|super([[:space:]]*::[[:space:]]*super)*)[[:space:]]*::[[:space:]]*runtime([^[:alnum:]_]|$)' "${component_sources[@]}"; then
  printf 'PROHIBIDO: los componentes internos no pueden depender de runtime\\n' >&2
  exit 1
fi

# Also catch grouped imports such as "use crate::{routine, runtime};",
# including declarations split across multiple lines.
if awk '
  function report() {
    if (statement ~ /(crate|super)/ && statement ~ /(^|[^[:alnum:]_])runtime([^[:alnum:]_]|$)/) {
      printf "%s:%d: dependencia prohibida en import: %s\\n", FILENAME, start_line, statement
      found = 1
    }
    statement = ""
  }
  {
    line = $0
    if (statement == "" && line ~ /^[[:space:]]*(pub[[:space:]]*(\\([^)]*\\))?[[:space:]]*)?use[[:space:]]/) {
      statement = line
      start_line = FNR
    } else if (statement != "") {
      statement = statement " " line
    }
    if (statement != "" && statement ~ /;/) report()
  }
  END {
    if (statement != "") report()
    exit found
  }
' "${component_sources[@]}"; then
  :
else
  printf 'PROHIBIDO: los componentes internos no pueden importar runtime desde crate/super\\n' >&2
  exit 1
fi
