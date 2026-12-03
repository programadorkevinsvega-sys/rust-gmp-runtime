#!/usr/bin/env python3
"""Enforce the Processor/Machine -> Scheduler dependency boundary.

This is a conservative lexical check, not Rust AST/type resolution.
"""
from pathlib import Path
import re
import sys

EXCLUDED = {"tests.rs", "abi_test_support.rs"}


def mask_non_code(source: str) -> str:
    """Blank comments and string literals while preserving line positions."""
    chars = list(source)
    index = 0
    length = len(source)

    def blank(begin: int, finish: int) -> None:
        for position in range(begin, finish):
            if chars[position] != "\n":
                chars[position] = " "

    while index < length:
        if source.startswith("//", index):
            finish = source.find("\n", index)
            finish = length if finish < 0 else finish
            blank(index, finish)
            index = finish
            continue
        if source.startswith("/*", index):
            begin = index
            index += 2
            depth = 1
            while index < length and depth:
                if source.startswith("/*", index):
                    depth += 1
                    index += 2
                elif source.startswith("*/", index):
                    depth -= 1
                    index += 2
                else:
                    index += 1
            blank(begin, index)
            continue

        # Character and byte-character literals must not hide later code.
        quote_index = index + 1 if source.startswith("b'", index) else index
        if quote_index < length and source[quote_index] == "'":
            cursor = quote_index + 1
            if cursor < length and source[cursor] == "\\":
                cursor += 1
                if cursor < length and source[cursor] == "u" and cursor + 1 < length and source[cursor + 1] == "{":
                    close = source.find("}", cursor + 2)
                    cursor = length if close < 0 else close + 1
                elif cursor < length and source[cursor] == "x":
                    cursor += 3
                else:
                    cursor += 1
            elif cursor < length and source[cursor] not in "'\\r\\n":
                cursor += 1
            if cursor < length and source[cursor] == "'":
                finish = cursor + 1
                blank(index, finish)
                index = finish
                continue

        raw_start = index
        quote_start = index + 2 if source.startswith("br", index) else (
            index + 1 if source.startswith("r", index) else -1
        )
        if quote_start >= 0:
            cursor = quote_start
            while cursor < length and source[cursor] == "#":
                cursor += 1
            if cursor < length and source[cursor] == '"':
                hashes = cursor - quote_start
                terminator = '"' + "#" * hashes
                finish = source.find(terminator, cursor + 1)
                finish = length if finish < 0 else finish + len(terminator)
                blank(raw_start, finish)
                index = finish
                continue

        quote_index = index + 1 if source.startswith(("b\"", "c\""), index) else index
        if quote_index < length and source[quote_index] == '"':
            begin = index
            cursor = quote_index + 1
            while cursor < length:
                if source[cursor] == "\\":
                    cursor += 2
                elif source[cursor] == '"':
                    cursor += 1
                    break
                else:
                    cursor += 1
            blank(begin, min(cursor, length))
            index = min(cursor, length)
            continue
        index += 1
    return "".join(chars)


def violations(source: str):
    code = mask_non_code(source)
    aliases = set()
    found = []
    for alias_match in re.finditer(
        r"\\b(?:pub\\s*(?:\\([^)]*\\))?\\s*)?extern\\s+crate\\s+self\\s+as\\s+([A-Za-z_]\\w*)\\s*;",
        code,
    ):
        aliases.add(alias_match.group(1))
    statements = list(re.finditer(
        r"\b(?:pub\s*(?:\([^)]*\))?\s*)?use\s+(.*?);", code, flags=re.S
    ))

    def rooted(path: str) -> bool:
        first = re.match(r"\s*([A-Za-z_]\w*)", path)
        return bool(first and first.group(1) in {"crate", "super"} | aliases)

    changed = True
    while changed:
        changed = False
        for match in statements:
            statement = match.group(1)
            simple = re.fullmatch(
                r"\s*((?:crate|super(?:\s*::\s*super)*|[A-Za-z_]\w*)"
                r"(?:\s*::\s*[A-Za-z_]\w*)*)\s+as\s+([A-Za-z_]\w*)\s*",
                statement,
            )
            if simple and rooted(simple.group(1)) and simple.group(2) not in aliases:
                aliases.add(simple.group(2))
                changed = True
            grouped = re.fullmatch(
                r"\s*((?:crate|super(?:\s*::\s*super)*|[A-Za-z_]\w*)"
                r"(?:\s*::\s*[A-Za-z_]\w*)*)\s*::\s*\{(.*)\}\s*",
                statement, flags=re.S,
            )
            if grouped and rooted(grouped.group(1)):
                for _, alias in re.findall(
                    r"\b([A-Za-z_]\w*(?:\s*::\s*[A-Za-z_]\w*)*)"
                    r"\s+as\s+([A-Za-z_]\w*)\b", grouped.group(2)
                ):
                    if alias not in aliases:
                        aliases.add(alias)
                        changed = True

    for match in statements:
        statement = match.group(1)
        if rooted(statement) and re.search(r"\bscheduler\b", statement):
            found.append((code.count("\n", 0, match.start()) + 1, statement.strip().replace("\n", " ")))

    roots = [r"crate", r"super(?:\s*::\s*super)*", r"\$crate"]
    roots.extend(re.escape(alias) for alias in aliases)
    path_pattern = re.compile(
        r"(?<![A-Za-z0-9_])(?:" + "|".join(roots) +
        r")\s*::\s*(?:(?:[A-Za-z_]\w*)\s*::\s*)*scheduler\b"
    )
    for match in path_pattern.finditer(code):
        line_number = code.count("\n", 0, match.start()) + 1
        found.append((line_number, match.group(0).replace("\n", " ")))
    return found


def self_test():
    forbidden = [
        "use crate::scheduler::Scheduler;",
        "use crate::{scheduler::Scheduler};",
        "use crate::{scheduler};",
        "use super::scheduler::Scheduler;",
        "use crate::scheduler as sched;",
        "use crate as root; use root::scheduler::Scheduler;",
        "extern crate self as root; fn f() { root::scheduler::Scheduler; }",
        "use crate::{scheduler as sched}; fn f() { sched::Scheduler; }",
        "fn f() { crate::scheduler::Scheduler::new(); }",
        "fn f() { crate\n            ::scheduler::Scheduler::new(); }",
        "fn f() { let quote = '\\\"'; crate::scheduler::Scheduler::new(); }",
        "fn f() { let quote = b'\\\"'; crate::scheduler::Scheduler::new(); }",
    ]
    allowed = [
        "// use crate::scheduler::Scheduler;\nuse crate::machine::Machine;",
        'const DOC: &str = "crate::scheduler::Scheduler";',
        'const RAW: &str = r#"use crate::scheduler::Scheduler;"#;',
        "fn f() { let quote = '\\\"'; let _ = 1; }",
        "fn f() { let quote = b'\\\"'; let _ = 1; }",
        "/* outer /* use crate::scheduler::X; */ comment */ use crate::machine::Machine;",
        "use crate::machine::Machine;",
    ]
    for sample in forbidden:
        if not violations(sample):
            raise SystemExit("self-test failed to reject: " + sample)
    for sample in allowed:
        if violations(sample):
            raise SystemExit("self-test falsely rejected: " + sample)
    print("Processor/Scheduler boundary scanner fixtures: PASS")


def main() -> None:
    if "--self-test" in sys.argv:
        self_test()
    roots = (Path("src/processor"), Path("src/machine"))
    files = sorted(
        path for root in roots for path in root.rglob("*.rs")
        if path.name not in EXCLUDED
        and not path.name.endswith("_tests.rs")
        and "tests" not in path.parts
    )
    if not files:
        raise SystemExit("ERROR: no Processor/Machine production sources found")
    failed = False
    for path in files:
        for number, excerpt in violations(path.read_text(encoding="utf-8")):
            print(f"{path}:{number}: forbidden Processor/Machine dependency: {excerpt}", file=sys.stderr)
            failed = True
    if failed:
        raise SystemExit("PROHIBITED: Processor and Machine must not depend on Scheduler")
    print(f"Processor/Scheduler boundary: PASS ({len(files)} production source files)")


if __name__ == "__main__":
    main()
