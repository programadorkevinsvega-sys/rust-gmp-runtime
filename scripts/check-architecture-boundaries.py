#!/usr/bin/env python3
"""Conservative source-level guard for forbidden Context -> Routine/Stack paths.

This is a lexical boundary check, not a Rust AST or type-resolution analysis.
"""
from pathlib import Path
import re
import sys


def strip_comments(source: str) -> str:
    source = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), source, flags=re.S)
    return re.sub(r"//[^\n]*", "", source)


def violations(source: str):
    code = strip_comments(source)
    aliases = set()
    found = []
    statement_pattern = re.compile(
        r"\b(?:pub\s*(?:\([^)]*\))?\s*)?use\s+(.*?);", flags=re.S
    )
    for statement_match in statement_pattern.finditer(code):
        statement = statement_match.group(1)
        if (
            re.match(r"\s*(?:crate|super(?:\s*::\s*super)*)(?:::|$)", statement)
            and re.search(r"\b(?:routine|stack)\b", statement)
        ):
            line = code.count("\n", 0, statement_match.start()) + 1
            found.append((line, statement.strip().replace("\n", " ")))

        match = re.fullmatch(
            r"\s*((?:crate|super(?:\s*::\s*super)*)(?:\s*::\s*[A-Za-z_]\w*)*)\s+as\s+([A-Za-z_]\w*)\s*",
            statement,
        )
        if match:
            aliases.add(match.group(2))
        grouped = re.fullmatch(
            r"\s*((?:crate|super(?:\s*::\s*super)*)(?:\s*::\s*[A-Za-z_]\w*)*)\s*::\s*\{(.*)\}\s*",
            statement,
            flags=re.S,
        )
        if grouped:
            _, members = grouped.groups()
            for _, alias in re.findall(
                r"\b([A-Za-z_]\w*(?:\s*::\s*[A-Za-z_]\w*)*)\s+as\s+([A-Za-z_]\w*)\b",
                members,
            ):
                aliases.add(alias)

    roots = [r"crate", r"super(?:\s*::\s*super)*"]
    roots.extend(re.escape(alias) for alias in aliases)
    root = r"(?:%s)" % "|".join(roots)
    path_pattern = re.compile(
        root + r"\s*::\s*(?:(?:[A-Za-z_]\w*)\s*::\s*)*(?:routine|stack)\b"
    )
    for number, line in enumerate(code.splitlines(), 1):
        if path_pattern.search(line):
            found.append((number, line.strip()))
    return found

def self_test():
    forbidden = [
        "use crate::routine::Routine;",
        "use crate::{\n    context::MachineContext,\n    routine::Routine,\n};",
        "use crate as root;\nfn f() { let _ = root::routine::Routine; }",
        "use super::super::stack::Stack;",
        "pub use super::{ routine, machine };",
        "use super as parent;\nfn f() { parent::stack::Stack; }",
        "use crate::context as c;\nfn f() { c::routine::Routine; }",
        "use crate::{ context as c };\nfn f() { c::stack::Stack; }",
        "use crate::{ context::{Thing}, routine::{Routine} };",
    ]
    allowed = [
        "use super::machine::MachineContext;",
        "use crate::context::MachineContext;",
        "// crate::routine::Routine\nuse crate::machine::Machine;",
        "use crate as root;\nfn f() { root::context::MachineContext; }",
    ]
    for sample in forbidden:
        if not violations(sample):
            raise SystemExit("self-test failed to reject: " + sample)
    for sample in allowed:
        if violations(sample):
            raise SystemExit("self-test falsely rejected: " + sample)
    print("architecture boundary scanner fixtures: PASS")


def main():
    if "--self-test" in sys.argv:
        self_test()
    files = sorted(
        path for path in Path("src/context").rglob("*.rs")
        if path.name not in {"tests.rs", "abi_test_support.rs"}
        and not path.name.endswith("_tests.rs")
    )
    if not files:
        raise SystemExit("ERROR: no Rust context sources found")
    failed = False
    for path in files:
        for line, excerpt in violations(path.read_text(encoding="utf-8")):
            print(f"{path}:{line}: forbidden Context dependency: {excerpt}", file=sys.stderr)
            failed = True
    if failed:
        raise SystemExit("PROHIBITED: context must not depend on routine or stack")
    print(f"architecture boundary scan: PASS ({len(files)} production source files)")


if __name__ == "__main__":
    main()
