#!/usr/bin/env python3
"""Inspect all real workflow jobs for centralized prepared-binary enforcement."""
import pathlib, re, sys
root = pathlib.Path(__file__).resolve().parents[1]
workflow_dir = root / ".github" / "workflows"
errors = []
workflow_files = sorted(workflow_dir.glob("*.yml")) + sorted(workflow_dir.glob("*.yaml"))
for path in workflow_files:
    source = path.read_text()
    if path.name != "ci.yml" and re.search(r"(?m)^on:\s*\n(?:  (?:push|pull_request|workflow_dispatch):)", source):
        errors.append(f"{path}: independent trigger; specialized workflows must use workflow_call")
    if re.search(r"(?m)^\s*fail-fast:\s*true\s*$", source):
        errors.append(f"{path}: fail-fast true can cancel sibling matrix cells")
    if path.name == "ci.yml":
        if "  push:\n" not in source or "  pull_request:\n" not in source or "  workflow_dispatch:\n" not in source:
            errors.append(f"{path}: coordinator must own push, pull_request and workflow_dispatch triggers")
    jobs_parts = source.split("jobs:\n", 1)
    if len(jobs_parts) != 2:
        errors.append(f"{path}: missing jobs section")
        continue
    jobs = re.split(r"(?m)^  ([A-Za-z0-9_-]+):\s*$", jobs_parts[1])
    for index in range(1, len(jobs), 2):
        name, body = jobs[index], jobs[index + 1]
        if re.search(r"\bcargo\s+(test|bench|build|run|check|clippy|doc|fmt)\b", body):
            if not (path.name == "ci.yml" and name == "prepare-release"):
                errors.append(f"{path}:{name}: Cargo compilation is forbidden outside prepare-release")
        if "scripts/run-prepared.py" in body:
            if "actions/download-artifact@" not in body:
                errors.append(f"{path}:{name}: prepared runner has no artifact download")
            if "CANDIDATE_SHA:" not in body:
                errors.append(f"{path}:{name}: prepared runner has no candidate SHA binding")
        if path.name == "ci.yml" and name not in {"changes", "prepare-release", "documentation-only", "orchestration-audit"}:
            header = body.split("steps:", 1)[0]
            if "prepare-release" not in header:
                errors.append(f"{path}:{name}: consumer does not depend on prepare-release")
            if "uses: ./.github/workflows/" not in body and "actions/download-artifact@" not in body:
                errors.append(f"{path}:{name}: missing prepared artifact download")
if "manifest.json" not in (root / "scripts" / "prepare-release.py").read_text():
    errors.append("prepare-release.py: manifest generation is missing")
if "SHA256SUMS" not in (root / "scripts" / "prepare-release.py").read_text():
    errors.append("prepare-release.py: checksum generation is missing")
if "hashlib.sha256" not in (root / "scripts" / "run-prepared.py").read_text():
    errors.append("run-prepared.py: executable checksum verification is missing")
if errors:
    print("\n".join(errors), file=sys.stderr)
    sys.exit(1)
print("centralized workflow and artifact audit passed")
