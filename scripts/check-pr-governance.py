#!/usr/bin/env python3
"""Enforce pull-request ancestry, dependency, and protected-file policies."""
from __future__ import annotations

import json
import os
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
    protected = []
    for line in diff.splitlines():
        fields = line.split("\t")
        if not fields or fields[0] not in {"D", "R"}:
            continue
        paths = fields[1:] if fields[0] == "R" else fields[1:2]
        for path in paths:
            if (
                path.startswith(("tests/", "benches/", ".github/workflows/", "scripts/", "docs/adr/"))
                or path in {".github/CODEOWNERS", "CODEOWNERS"}
                or path.endswith((".github/workflows.yml",))
            ):
                protected.append(path)

    # Detect edits that disable or weaken gates without deleting their files.
    gate_patterns = re.compile(
        r"^\\s*(?:#\\[(?:test|tokio::test|bench)\\]|"
        r"(?:cargo\\s+(?:test|bench)|nextest|pytest)\\b|"
        r"(?:continue-on-error:\\s*true|if:\\s*false|--skip\\b|--ignored\\b|ignore\\s*=\\s*true)|"
        r"(?:assert(?:_eq|_ne)?!\\s*\\(|threshold|sample_count|samples_per|repetitions)",
        re.IGNORECASE,
    )
    removed_gates = []
    gate_diff = git(
        "diff", "--unified=0", f"{base_sha}...{head_sha}", "--",
        "tests/", "benches/", ".github/workflows/", "Cargo.toml", "scripts/"
    ).stdout
    for line in gate_diff.splitlines():
        if line.startswith("--- "):
            continue
        if line.startswith("-") and gate_patterns.search(line[1:]):
            removed_gates.append(line[1:].strip())

    if protected or removed_gates:
        if "policy-exception-approved" not in labels:
            fail(
                "Removing protected files or weakening/removing test, benchmark, workflow, "
                "or threshold gates requires the 'policy-exception-approved' label. "
                f"Protected paths: {protected}; removed gate lines: {removed_gates[:12]}"
            )
        if not re.search(r"(?im)^## Approved removals\\s*\\n(?:(?!^## ).)*\\S", body):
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
        print("Protected-file/gate policy: removals have an explicit exception, rationale, and current independent approval.")
    else:
        print("Protected-file/gate policy: no protected files or test/benchmark/CI gates were removed or weakened.")

    # Catch whitespace/conflict-marker damage in the proposed diff.
    whitespace = git("diff", "--check", f"{base_sha}...{head_sha}", check=False)
    diagnostics = [
        line for line in whitespace.stdout.splitlines()
        if re.match(r"^(.+?):\\d+: (?:trailing whitespace|space before tab)", line)
    ]
    # The debt ledger preserves source PR descriptions verbatim; their Markdown
    # hard-break spaces are intentional historical evidence. All other files
    # remain subject to whitespace validation.
    unexpected = [
        line for line in diagnostics
        if not line.startswith("docs/audits/f6-1-pr-debt-ledger.md:")
    ]
    if whitespace.stderr.strip() or unexpected:
        fail("Whitespace/conflict-marker validation failed:\\n" + "\\n".join(unexpected + ([whitespace.stderr.strip()] if whitespace.stderr.strip() else [])))
    if diagnostics:
        print("::notice::Preserved verbatim source-PR Markdown hard breaks in the debt ledger; no other whitespace diagnostics.")
    print("PR governance checks passed.")


if __name__ == "__main__":
    main()
