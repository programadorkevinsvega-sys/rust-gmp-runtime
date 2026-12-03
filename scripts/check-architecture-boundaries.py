#!/usr/bin/env python3
"""Conservative source-level guard for forbidden Context -> Routine/Stack paths.

This is a lexical boundary check, not a Rust AST or type-resolution analysis.
"""
from pathlib import Path
import re
import sys


def mask_non_code(source: str) -> str:
    """Blank comments and string literals while preserving source positions."""
    chars = list(source)
    index = 0
    length = len(source)

    def blank(begin: int, finish: int) -> None:
        for position in range(begin, finish):
            if chars[position] != "\n":
                chars[position] = " "

    while index < length:
        # Line and nested block comments.
        if source.startswith("//", index):
            finish = source.find("\n", index)
            if finish < 0:
                finish = length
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

        # Raw strings: r"...", r###"..."###, br"...", and br###"..."###.
        raw_start = index
        if source.startswith("br", index):
            quote_start = index + 2
        elif source.startswith("r", index):
            quote_start = index + 1
        else:
            quote_start = -1
        if quote_start >= 0:
            cursor = quote_start
            while cursor < length and source[cursor] == "#":
                cursor += 1
            if cursor < length and source[cursor] == '"':
                hashes = cursor - quote_start
                terminator = '"' + ("#" * hashes)
                finish = source.find(terminator, cursor + 1)
                finish = length if finish < 0 else finish + len(terminator)
                blank(raw_start, finish)
                index = finish
                continue

        # Ordinary, byte, and C string literals with escaped quotes.
        quote_index = index
        if source.startswith(("b\"", "c\""), index):
            quote_index = index + 1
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
        r"\b(?:pub\s*(?:\([^)]*\))?\s*)?extern\s+crate\s+self\s+as\s+([A-Za-z_]\w*)\s*;",
        code,
    ):
        aliases.add(alias_match.group(1))

    # A path attribute or include! can import a file outside src/context.
    path_import = re.compile(
        r"#\s*\[\s*path\s*=\s*[\"']([^\"']+)[\"']\s*\]"
        r"|\binclude!\s*\(\s*[\"']([^\"']+)[\"']"
    )
    matched_path_starts = set()
    for path_match in path_import.finditer(source):
        visible = code[path_match.start():path_match.start() + 16].lstrip()
        if visible.startswith("#[") or visible.startswith("include!"):
            matched_path_starts.add(path_match.start())
            imported_path = path_match.group(1) or path_match.group(2)
            parts = set(imported_path.replace("\\", "/").split("/"))
            if ".." in parts or parts.intersection({"routine", "stack", "routine.rs", "stack.rs"}):
                found.append((source.count("\n", 0, path_match.start()) + 1,
                              f"external module path imports forbidden component: {imported_path}"))

    # Dynamic include! expressions and nonstandard path literals cannot be
    # resolved by this lexical checker; require an explicit manual refactor.
    for include_match in re.finditer(r"\binclude!\s*\(", code):
        if include_match.start() not in matched_path_starts:
            found.append((code.count("\n", 0, include_match.start()) + 1,
                          "dynamic include! is outside the checked module tree"))
    for attribute_match in re.finditer(r"#\s*\[\s*path\s*=", code):
        if attribute_match.start() not in matched_path_starts:
            found.append((code.count("\n", 0, attribute_match.start()) + 1,
                          "unresolved #[path] attribute is outside the checked module tree"))

    statement_pattern = re.compile(
        r"\b(?:pub\s*(?:\([^)]*\))?\s*)?use\s+(.*?);", flags=re.S
    )
    statements = list(statement_pattern.finditer(code))

    def rooted(path: str) -> bool:
        first = re.match(r"\s*([A-Za-z_]\w*)", path)
        return bool(first and first.group(1) in {"crate", "super"} | aliases)

    # Resolve simple and grouped aliases to a fixed point, including alias chains.
    changed = True
    while changed:
        changed = False
        for statement_match in statements:
            statement = statement_match.group(1)
            simple = re.fullmatch(
                r"\s*((?:crate|super(?:\s*::\s*super)*|[A-Za-z_]\w*)(?:\s*::\s*[A-Za-z_]\w*)*)\s+as\s+([A-Za-z_]\w*)\s*",
                statement,
            )
            if simple and rooted(simple.group(1)) and simple.group(2) not in aliases:
                aliases.add(simple.group(2))
                changed = True

            grouped = re.fullmatch(
                r"\s*((?:crate|super(?:\s*::\s*super)*|[A-Za-z_]\w*)(?:\s*::\s*[A-Za-z_]\w*)*)\s*::\s*\{(.*)\}\s*",
                statement,
                flags=re.S,
            )
            if grouped and rooted(grouped.group(1)):
                _, members = grouped.groups()
                for _, alias in re.findall(
                    r"\b([A-Za-z_]\w*(?:\s*::\s*[A-Za-z_]\w*)*)\s+as\s+([A-Za-z_]\w*)\b",
                    members,
                ):
                    if alias not in aliases:
                        aliases.add(alias)
                        changed = True

    for statement_match in statements:
        statement = statement_match.group(1)
        if rooted(statement) and re.search(r"\b(?:routine|stack)\b", statement):
            line = code.count("\n", 0, statement_match.start()) + 1
            found.append((line, statement.strip().replace("\n", " ")))

    roots = [r"crate", r"super(?:\s*::\s*super)*", r"\$crate"]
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
        "use crate as root;\nuse root::context as ctx;\nuse ctx::sub as nested;\nfn f() { nested::routine::Routine; }",
        "use super::super::stack::Stack;",
        "pub use super::{ routine, machine };",
        "use super as parent;\nfn f() { parent::stack::Stack; }",
        "use crate::context as c;\nfn f() { c::routine::Routine; }",
        "use crate::{ context as c };\nfn f() { c::stack::Stack; }",
        "use crate::{ context::{Thing}, routine::{Routine} };",
        "extern crate self as root;\nfn f() { root::routine::Routine; }",
        "macro_rules! m { () => { $crate::stack::Stack }; }",
        "#[path = \"../routine/handle.rs\"] mod handle;",
        'include!("../stack/mod.rs");',
        'include!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/routine/mod.rs"));',
        '#[path = r#"../routine/handle.rs"#] mod handle;',
        'const URL: &str = "http://host"; use crate::routine::Routine;',
    ]
    allowed = [
        "use super::machine::MachineContext;",
        "use crate::context::MachineContext;",
        "// crate::routine::Routine\nuse crate::machine::Machine;",
        "use crate as root;\nfn f() { root::context::MachineContext; }",
        'const DOC: &str = "use crate::routine::Routine;"; use crate::machine::Machine;',
        'const RAW: &str = r#"// use crate::routine::Routine;"#; use crate::machine::Machine;',
        'const BLOCK: &str = "/* use crate::routine::Routine; */"; use crate::machine::Machine;',
        '#[path = "tests.rs"] mod tests;',
        'include!("helper.rs");',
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
