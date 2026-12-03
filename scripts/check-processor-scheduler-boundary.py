#!/usr/bin/env python3
"""Enforce the Processor/Machine -> Scheduler dependency boundary."""
from pathlib import Path
import re
import sys

FORBIDDEN = re.compile(
    r"\b(?:crate|super)(?:\s*::\s*[A-Za-z_]\w*)*\s*::\s*scheduler\b"
)
EXCLUDED = {"tests.rs", "abi_test_support.rs"}


def main() -> None:
    roots = (Path("src/processor"), Path("src/machine"))
    files = sorted(
        path
        for root in roots
        for path in root.rglob("*.rs")
        if path.name not in EXCLUDED
        and not path.name.endswith("_tests.rs")
        and "tests" not in path.parts
    )
    if not files:
        raise SystemExit("ERROR: no Processor/Machine production sources found")
    violations = []
    for path in files:
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if FORBIDDEN.search(line):
                violations.append(f"{path}:{number}: {line.strip()}")
    if violations:
        print("\n".join(violations), file=sys.stderr)
        raise SystemExit("PROHIBITED: Processor and Machine must not depend on Scheduler")
    print(f"Processor/Scheduler boundary: PASS ({len(files)} production source files)")


if __name__ == "__main__":
    main()
