#!/usr/bin/env python3
"""Enforce the Machine/Processor dependency boundary outside runtime composition."""
from pathlib import Path
import re
import sys


def mask_non_code(source: str) -> str:
    chars = list(source)
    i = 0
    n = len(source)

    def blank(a: int, b: int) -> None:
        for p in range(a, b):
            if chars[p] != "\\n":
                chars[p] = " "

    while i < n:
        if source.startswith("//", i):
            end = source.find("\\n", i)
            end = n if end < 0 else end
            blank(i, end)
            i = end
            continue
        if source.startswith("/*", i):
            start = i
            i += 2
            depth = 1
            while i < n and depth:
                if source.startswith("/*", i):
                    depth += 1
                    i += 2
                elif source.startswith("*/", i):
                    depth -= 1
                    i += 2
                else:
                    i += 1
            blank(start, i)
            continue
        prefix = 2 if source.startswith("br", i) else (1 if source.startswith("r", i) else -1)
        if prefix >= 0:
            cursor = i + prefix
            while cursor < n and source[cursor] == "#":
                cursor += 1
            if cursor < n and source[cursor] == '"':
                hashes = cursor - i - prefix
                terminator = '"' + "#" * hashes
                end = source.find(terminator, cursor + 1)
                end = n if end < 0 else end + len(terminator)
                blank(i, end)
                i = end
                continue
        quote = i + 1 if source.startswith(('b"', 'c"'), i) else i
        if quote < n and source[quote] == '"':
            start = i
            cursor = quote + 1
            while cursor < n:
                if source[cursor] == "\\\\":
                    cursor += 2
                elif source[cursor] == '"':
                    cursor += 1
                    break
                else:
                    cursor += 1
            blank(start, min(cursor, n))
            i = min(cursor, n)
            continue
        char = i + 1 if source.startswith("b'", i) else i
        if char < n and source[char] == "'":
            cursor = char + 1
            if cursor < n and source[cursor] == "\\\\":
                cursor += 2
            elif cursor < n and source[cursor] not in "'\\r\\n":
                cursor += 1
            if cursor < n and source[cursor] == "'":
                blank(i, cursor + 1)
                i = cursor + 1
                continue
        i += 1
    return "".join(chars)


def violations(source: str, forbidden: str):
    code = mask_non_code(source)
    aliases = set()
    found = []
    for m in re.finditer(
        r"\\b(?:pub\\s*(?:\\([^)]*\\))?\\s*)?extern\\s+crate\\s+self\\s+as\\s+([A-Za-z_]\\w*)\\s*;",
        code,
    ):
        aliases.add(m.group(1))
    uses = list(re.finditer(
        r"\\b(?:pub\\s*(?:\\([^)]*\\))?\\s*)?use\\s+(.*?);",
        code,
        flags=re.S,
    ))

    def rooted(path: str) -> bool:
        m = re.match(r"\\s*([A-Za-z_]\\w*)", path)
        return bool(m and m.group(1) in {"crate", "super"} | aliases)

    changed = True
    while changed:
        changed = False
        for m in uses:
            statement = m.group(1)
            simple = re.fullmatch(
                r"\\s*((?:crate|super(?:\\s*::\\s*super)*|[A-Za-z_]\\w*)"
                r"(?:\\s*::\\s*[A-Za-z_]\\w*)*)\\s+as\\s+([A-Za-z_]\\w*)\\s*",
                statement,
            )
            if simple and rooted(simple.group(1)) and simple.group(2) not in aliases:
                aliases.add(simple.group(2))
                changed = True
            grouped = re.fullmatch(
                r"\\s*((?:crate|super(?:\\s*::\\s*super)*|[A-Za-z_]\\w*)"
                r"(?:\\s*::\\s*[A-Za-z_]\\w*)*)\\s*::\\s*\\{(.*)\\}\\s*",
                statement,
                flags=re.S,
            )
            if grouped and rooted(grouped.group(1)) and re.search(
                r"\\b" + re.escape(forbidden) + r"\\b", grouped.group(2)
            ):
                found.append((code.count("\\n", 0, m.start()) + 1, statement.strip()))

    for m in uses:
        if rooted(m.group(1)) and re.search(r"\\b" + re.escape(forbidden) + r"\\b", m.group(1)):
            found.append((code.count("\\n", 0, m.start()) + 1,
                          m.group(1).strip().replace("\\n", " ")))

    roots = [r"crate", r"super(?:\\s*::\\s*super)*", r"\\$crate"]
    roots.extend(re.escape(alias) for alias in aliases)
    pattern = re.compile(
        r"(?<![A-Za-z0-9_])(?:" + "|".join(roots) + r")\\s*::\\s*"
        r"(?:(?:[A-Za-z_]\\w*)\\s*::\\s*)*" + re.escape(forbidden) + r"\\b"
    )
    for m in pattern.finditer(code):
        found.append((code.count("\\n", 0, m.start()) + 1, m.group(0)))
    return found


def self_test():
    bad = [
        ("use crate::processor::ProcessorPool;", "processor"),
        ("use crate::{processor::ProcessorPool};", "processor"),
        ("use super::super::processor::Processor;", "processor"),
        ("use crate::processor as proc;", "processor"),
        ("use crate as root; use root::processor::Processor;", "processor"),
        ("fn f() { crate::processor::Processor::new(); }", "processor"),
        ("use crate::machine::MachineManager;", "machine"),
        ("use crate::{machine::MachineManager};", "machine"),
        ("use super::super::machine::Machine;", "machine"),
        ("use crate::machine as mach;", "machine"),
        ("use crate as root; use root::machine::Machine;", "machine"),
        ("fn f() { crate::machine::MachineManager::new(); }", "machine"),
    ]
    good = [
        ("// use crate::processor::Processor;\\nuse crate::machine::Machine;", "processor"),
        ('const DOC: &str = "crate::processor::Processor";', "processor"),
        ('const RAW: &str = r#"use crate::machine::Machine;"#;', "machine"),
        ("use crate::machine::Machine;", "processor"),
        ("use crate::processor::Processor;", "machine"),
    ]
    for sample, forbidden in bad:
        if not violations(sample, forbidden):
            raise SystemExit("self-test failed to reject: " + sample)
    for sample, forbidden in good:
        if violations(sample, forbidden):
            raise SystemExit("self-test falsely rejected: " + sample)
    print("Machine/Processor boundary scanner fixtures: PASS")


def main():
    if "--self-test" in sys.argv:
        self_test()
    roots = {"machine": Path("src/machine"), "processor": Path("src/processor")}
    total = 0
    failed = False
    for domain, root in roots.items():
        forbidden = "processor" if domain == "machine" else "machine"
        files = sorted(
            p for p in root.rglob("*.rs")
            if p.name != "tests.rs" and not p.name.endswith("_tests.rs") and "tests" not in p.parts
        )
        if not files:
            raise SystemExit(f"ERROR: no {domain} production sources found")
        total += len(files)
        for path in files:
            for line, excerpt in violations(path.read_text(encoding="utf-8"), forbidden):
                print(f"{path}:{line}: forbidden {domain} -> {forbidden}: {excerpt}", file=sys.stderr)
                failed = True
    if failed:
        raise SystemExit("PROHIBITED: Machine and Processor domains must remain independent")
    print(f"Machine/Processor boundary: PASS ({total} production source files)")


if __name__ == "__main__":
    main()
