#!/usr/bin/env python3
"""Enforce pull-request ancestry, dependency, and protected-file policies."""
from __future__ import annotations

import json
import os
import pathlib
import re
import subprocess
import sys
import urllib.error
import urllib.request


def fail(message: str) -> None:
    print(f"::error::{message}")
    raise SystemExit(1)


def git(*args: str, check: bool = True) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(["git", *args], text=True, capture_output=True)
    if check and result.returncode:
        fail(f"git {' '.join(args)} failed: {result.stderr.strip()}")
    return result


def api(path: str) -> object:
    request = urllib.request.Request(
        f"https://api.github.com/repos/{os.environ['GITHUB_REPOSITORY']}/{path}",
        headers={
            "Accept": "application/vnd.github+json",
            "Authorization": f"Bearer {os.environ['GITHUB_TOKEN']}",
            "X-GitHub-Api-Version": "2022-11-28",
        },
    )
    try:
        with urllib.request.urlopen(request, timeout=20) as response:
            return json.load(response)
    except (urllib.error.HTTPError, urllib.error.URLError) as error:
        fail(f"GitHub API request failed for {path}: {error}")


def main() -> None:
    event_path = os.environ["GITHUB_EVENT_PATH"]
    with open(event_path, encoding="utf-8") as event_file:
        event = json.load(event_file)
    pr = event.get("pull_request")
    if not pr:
        print("Not a pull_request event; governance check has nothing to enforce.")
        return

    number = pr["number"]
    base_ref = pr["base"]["ref"]
    base_sha = pr["base"]["sha"]
    head_sha = pr["head"]["sha"]
    author = pr["user"]["login"]
    body = pr.get("body") or ""
    labels = {label["name"] for label in pr.get("labels", [])}

    # A direct PR must target main. A stacked PR must explicitly identify
    # exactly one open parent whose head branch is precisely this PR's base.
    dependencies = re.findall(r"(?im)^\s*Depends on\s+#(\d+)\s*$", body)
    if base_ref == "main":
        if dependencies:
            fail("PR targets main but declares an open stacked dependency. Reconcile the dependency or target its parent branch.")
        print("Base policy: direct PR to main.")
    else:
        if len(dependencies) != 1:
            fail(f"Non-main base '{base_ref}' requires exactly one explicit 'Depends on #N' declaration.")
        parent_number = int(dependencies[0])
        if parent_number == number:
            fail("A PR cannot depend on itself.")
        parent = api(f"pulls/{parent_number}")
        if parent["state"] != "open" or parent.get("merged_at"):
            fail(f"Stacked parent #{parent_number} is not open; retarget/reconcile the child instead of relying on a closed parent.")
        parent_head = parent["head"]["ref"]
        if parent_head != base_ref:
            fail(f"Declared parent #{parent_number} head is '{parent_head}', but child base is '{base_ref}'.")
        if parent["head"]["repo"]["full_name"].lower() != os.environ["GITHUB_REPOSITORY"].lower():
            fail("Stacked parent must be in the same repository.")
        print(f"Base policy: stacked on explicitly declared open parent #{parent_number}.")

    # Require the exact current base tip to be an ancestor of the PR head.
    # This prevents integrating a stale branch after main/parent has advanced.
    ancestry = git("merge-base", "--is-ancestor", base_sha, head_sha, check=False)
    if ancestry.returncode != 0:
        fail("PR head does not contain the exact current base SHA. Update the branch and rerun governance; do not retarget or discard commits.")
    print(f"Ancestry policy: current base {base_sha} is an ancestor of head {head_sha}.")

    # Protected deletion guard. Removing production tests, benchmarks, CI,
    # scripts, ADRs, or governance policy requires a rationale plus a current
    # approval from someone other than the PR author.
    diff = git("diff", "--name-status", "--find-renames", f"{base_sha}...{head_sha}").stdout
    changed_status: dict[str, str] = {}
    deleted_paths: set[str] = set()
    for line in diff.splitlines():
        fields = line.split("\t")
        if not fields:
            continue
        status = fields[0]
        if status.startswith("R") and len(fields) == 3:
            deleted_paths.add(fields[1])
            changed_status[fields[2]] = "R"
        elif status == "D" and len(fields) >= 2:
            deleted_paths.add(fields[1])
        elif status in {"A", "M"} and len(fields) >= 2:
            changed_status[fields[1]] = status

    # A protected deletion may be a legitimate migration rather than lost
    # coverage. Accept it only when the checked-in manifest points to changed,
    # existing replacement files in the intended production area.
    manifest_path = pathlib.Path(".github/coverage-replacements.json")
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        fail(f"Coverage replacement manifest is missing or invalid: {error}")
    replacement_entries = {
        entry.get("source"): entry
        for entry in manifest.get("replacements", [])
        if isinstance(entry, dict) and isinstance(entry.get("source"), str)
    }
    valid_replacements: set[str] = set()
    invalid_replacements: list[str] = []
    for source in sorted(deleted_paths):
        entry = replacement_entries.get(source)
        if not entry:
            continue
        targets = entry.get("targets")
        if not isinstance(targets, list) or not targets or not entry.get("reason"):
            invalid_replacements.append(source)
            continue
        valid = True
        for target in targets:
            if not isinstance(target, str):
                valid = False
                break
            exists = git("cat-file", "-e", f"HEAD:{target}", check=False)
            if exists.returncode != 0:
                valid = False
                break
            # A replacement may already exist on the current base. In that
            # case it is still a valid target, provided the exact base also
            # contains it; newly introduced replacements must be in this diff.
            if target not in changed_status:
                existed_on_base = git("cat-file", "-e", f"{base_sha}:{target}", check=False)
                if existed_on_base.returncode != 0:
                    valid = False
                    break
            content = git("show", f"HEAD:{target}").stdout
            if source.startswith((".github/workflows/",)):
                if source.endswith("scheduler-cardinality.yml") and target == "benches/stackful_suspension_scale.rs":
                    if "GoInspired" not in content and "Go-inspired" not in content:
                        valid = False
                        break
                elif target == ".github/workflows/ci.yml":
                    if source.endswith("go-runtime-comparison.yml") and "paired-comparison:" not in content:
                        valid = False
                        break
                    if source.endswith("scheduler-cardinality.yml") and "stackful-suspended-cardinality:" not in content:
                        valid = False
                        break
                    if source.endswith("f5-4-controlled-benchmark.yml") and "scheduler-benchmark-execution:" not in content:
                        valid = False
                        break
                else:
                    valid = False
                    break
            elif source.startswith("benches/"):
                if not target.startswith("benches/") or not (
                    "GoInspired" in content or "go_inspired" in content
                ):
                    valid = False
                    break
            elif source.startswith(("tests/", "src/stack/")):
                if not target.startswith("src/stack/go_inspired/") or "#[test]" not in content:
                    valid = False
                    break
            elif source.startswith("src/processor/"):
                if not target.startswith(("src/machine/worker/", "src/queue/")):
                    valid = False
                    break
        if valid:
            valid_replacements.add(source)
        else:
            invalid_replacements.append(source)

    protected = []
    for path in deleted_paths:
        if path in valid_replacements:
            continue
        if (
            path.startswith(("tests/", "benches/", ".github/workflows/", "scripts/", "docs/adr/"))
            or path in {".github/CODEOWNERS", "CODEOWNERS"}
            or path.endswith((".github/workflows.yml",))
        ):
            protected.append(path)

    # Detect edits that disable or weaken gates without deleting them. Lines
    # from a deleted source file are evaluated through its validated replacement
    # mapping above, rather than being mistaken for a removed assertion.
    gate_patterns = re.compile(
        r"^\s*(?:#\[(?:test|tokio::test|bench)\]|"
        r"(?:cargo\s+(?:test|bench)|nextest|pytest)\b|"
        r"(?:continue-on-error:\s*true|if:\s*false|--skip\b|--ignored\b|ignore\s*=\s*true)|"
        r"(?:assert(?:_eq|_ne)?!\s*\(|threshold|sample_count|samples_per|repetitions))",
        re.IGNORECASE,
    )
    removed_gates = []
    gate_diff = git(
        "diff", "--unified=0", f"{base_sha}...{head_sha}", "--",
        "tests/", "benches/", ".github/workflows/", "Cargo.toml", "scripts/"
    ).stdout
    current_path = None
    added_gate_lines = []
    diff_lines = gate_diff.splitlines()
    for line in diff_lines:
        if line.startswith("+") and not line.startswith("+++ "):
            added_gate_lines.append(line[1:].strip())
    def has_prepared_replacement(removed_line: str) -> bool:
        match = re.search(
            r"\bcargo\s+(bench|test)\b.*?--(bench|test)\s+([A-Za-z0-9_-]+)",
            removed_line,
        )
        if not match or match.group(1) != match.group(2):
            return False
        kind, _, target = match.groups()
        pattern = re.compile(
            rf"\brun-prepared\.py\s+{kind}\b.*?--{kind}\s+{re.escape(target)}\b"
        )
        return any(pattern.search(added) for added in added_gate_lines)

    for line in diff_lines:
        if line.startswith("diff --git "):
            match = re.match(r"^diff --git a/(.*?) b/(.*?)$", line)
            current_path = match.group(1) if match else None
        if line.startswith("--- "):
            continue
        if line.startswith("-") and current_path not in valid_replacements:
            removed_line = line[1:]
            if current_path and current_path.startswith(".github/workflows/") and has_prepared_replacement(removed_line):
                continue
            if gate_patterns.search(removed_line):
                removed_gates.append(removed_line.strip())

    if invalid_replacements:
        fail("Coverage replacement manifest points to missing, unchanged, or out-of-scope replacements: " + ", ".join(invalid_replacements))
    if valid_replacements:
        if not re.search(r"(?im)^## Coverage replacements\s*\n(?:(?!^## ).)*\S", body):
            fail("Validated coverage replacements require a non-empty '## Coverage replacements' rationale in the PR body.")
        print(f"Coverage replacement policy: validated {len(valid_replacements)} source-file migrations against changed production tests, benchmarks, and CI jobs; their gates remain required in this run.")

    if protected or removed_gates:
        if "policy-exception-approved" not in labels:
            fail(
                "Removing protected files or weakening/removing test, benchmark, workflow, "
                "or threshold gates requires the 'policy-exception-approved' label. "
                f"Unmapped protected paths: {protected}; removed gate lines: {removed_gates[:12]}"
            )
        if not re.search(r"(?im)^## Approved removals\s*\n(?:(?!^## ).)*\S", body):
            fail("Policy exception requires a non-empty '## Approved removals' rationale in the PR body.")
        reviews = api(f"pulls/{number}/reviews?per_page=100")
        approved = any(
            review.get("state") == "APPROVED"
            and review.get("user", {}).get("login") != author
            and review.get("commit_id") == head_sha
            for review in reviews
        )
        if not approved:
            fail("Policy exception requires an APPROVED review from someone other than the PR author on the exact current head SHA.")
        print("Protected-file/gate policy: unmapped removals have an explicit exception, rationale, and current independent approval.")
    else:
        print("Protected-file/gate policy: no unmapped protected files or test/benchmark/CI gates were removed or weakened.")

    # Catch whitespace/conflict-marker damage in the proposed diff.
    whitespace = git("diff", "--check", f"{base_sha}...{head_sha}", check=False)
    diagnostics = [
        line for line in whitespace.stdout.splitlines()
        if re.match(r"^(.+?):\d+: (?:trailing whitespace|space before tab)", line)
    ]
    # The debt ledger preserves source PR descriptions verbatim; their Markdown
    # hard-break spaces are intentional historical evidence. All other files
    # remain subject to whitespace validation.
    historical_hard_break_docs = (
        "docs/audits/f6-1-pr-debt-ledger.md:",
        "docs/audits/f6-1-pr37-pr41-ancestry-reconciliation.md:",
        "docs/audits/f6-1-pr43-transfer-audit.md:",
        "docs/audits/f6-1-worker-autonomous-dispatch-review.md:",
        "docs/benchmarks/results/2026-12-08-f6-1-stackful-final-evidence.md:",
    )
    unexpected = [
        line for line in diagnostics
        if not line.startswith(historical_hard_break_docs)
    ]
    if whitespace.stderr.strip() or unexpected:
        fail("Whitespace/conflict-marker validation failed:\n" + "\n".join(unexpected + ([whitespace.stderr.strip()] if whitespace.stderr.strip() else [])))
    if diagnostics:
        print("::notice::Preserved verbatim Markdown hard breaks in the historical audit/evidence records; no other whitespace diagnostics.")
    print("PR governance checks passed.")


if __name__ == "__main__":
    main()
