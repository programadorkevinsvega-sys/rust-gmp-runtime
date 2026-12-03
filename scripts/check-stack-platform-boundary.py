#!/usr/bin/env python3
"""Enforce the Stack -> Platform OS-mechanism boundary."""
from pathlib import Path
import re
import sys


def mask(source: str, strings: bool = True) -> str:
    chars = list(source)
    index = 0
    while index < len(source):
        if source.startswith("//", index):
            end = source.find("\n", index)
            end = len(source) if end < 0 else end
            for pos in range(index, end):
                chars[pos] = " "
            index = end
            continue
        if source.startswith("/*", index):
            start = index
            index += 2
            depth = 1
            while index < len(source) and depth:
                if source.startswith("/*", index):
                    depth += 1
                    index += 2
                elif source.startswith("*/", index):
                    depth -= 1
                    index += 2
                else:
                    index += 1
            for pos in range(start, index):
                if chars[pos] != "\n":
                    chars[pos] = " "
            continue
        if strings and source[index] == '"':
            start = index
            index += 1
            while index < len(source):
                if source[index] == "\\":
                    index += 2
                elif source[index] == '"':
                    index += 1
                    break
                else:
                    index += 1
            for pos in range(start, min(index, len(source))):
                if chars[pos] != "\n":
                    chars[pos] = " "
            continue
        index += 1
    return "".join(chars)


def violations(stack_source: str, platform_source: str):
    stack_code = mask(stack_source)
    stack_without_comments = mask(stack_source, strings=False)
    platform_code = mask(platform_source)
    found = []
    forbidden = [
        (r'\bextern\s+"C"', "C ABI declaration remains in Stack"),
        (r'\b(?:sysconf|mmap|mprotect|munmap|madvise)\s*\(', "OS memory syscall remains in Stack"),
        (r'\bstd\s*::\s*fs\s*::', "filesystem access remains in Stack"),
        (r'\b(?:crate|super)\s*::\s*(?:platform\s*::\s*)?(?:memory\s*::\s*)?linux\b',
         "Stack imports a concrete Platform backend"),
    ]
    for pattern, reason in forbidden:
        for match in re.finditer(pattern, stack_code):
            found.append((reason, stack_code.count("\n", 0, match.start()) + 1))
    for match in re.finditer(r'["\']\s*/proc/', stack_without_comments):
        found.append(("procfs path literal remains in Stack", stack_without_comments.count("\n", 0, match.start()) + 1))
    if re.search(r'\b(?:crate|super)(?:\s*::\s*[A-Za-z_]\w*)*\s*::\s*stack\b', platform_code):
        found.append(("Platform depends on Stack", 1))
    if re.search(r'\buse\s+[^;]*\bstack\b', platform_code, re.S):
        found.append(("Platform imports Stack", 1))
    return found


def self_test():
    cases = [
        ('unsafe extern "C" { fn mmap(); }', "", True),
        ('fn reserve() { mmap(ptr, len); }', "", True),
        ('const PATH: &str = "/proc/self/maps";', "", True),
        ("", "use crate::stack::StackManager;", True),
        ("use crate::platform::memory;", "pub(crate) fn page_size() {}", False),
        ("// mmap(ptr, len)\nfn stack_policy() {}", "", False),
    ]
    for stack, platform, expected in cases:
        actual = bool(violations(stack, platform))
        if actual != expected:
            raise SystemExit(f"self-test failed: expected {expected}, got {actual}: {stack} {platform}")
    print("stack-platform boundary fixtures: PASS")


def main():
    if "--self-test" in sys.argv:
        self_test()
    stack_files = sorted(
        path for path in Path("src/stack").rglob("*.rs")
        if path.name != "tests.rs" and not path.name.endswith("_tests.rs")
        and "tests" not in path.parts
    )
    platform_files = sorted(Path("src/platform").rglob("*.rs"))
    if not stack_files or not platform_files:
        raise SystemExit("ERROR: Stack or Platform source tree is missing")
    failed = False
    for path in stack_files:
        issues = violations(path.read_text(encoding="utf-8"), "")
        for reason, line in issues:
            print(f"{path}:{line}: {reason}", file=sys.stderr)
            failed = True
    platform_source = "\n".join(path.read_text(encoding="utf-8") for path in platform_files)
    for reason, line in violations("", platform_source):
        print(f"src/platform:{line}: {reason}", file=sys.stderr)
        failed = True
    if failed:
        raise SystemExit("PROHIBITED: Stack must use Platform for OS mechanisms; Platform must not depend on Stack")
    print(f"stack-platform boundary: PASS ({len(stack_files)} Stack files, {len(platform_files)} Platform files)")


if __name__ == "__main__":
    main()
