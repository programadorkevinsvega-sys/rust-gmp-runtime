#!/usr/bin/env python3
"""Inspect real GitHub Actions workflows and reject CI compilation bypasses."""
import pathlib, re, sys
root = pathlib.Path(__file__).resolve().parents[1]
workflow_dir = root / ".github" / "workflows"
errors = []
workflow_files = sorted(workflow_dir.glob("*.yml")) + sorted(workflow_dir.glob("*.yaml"))
for path in workflow_files:
    source = path.read_text()
    if path.name != "ci.yml" and re.search(r"(?m)^on:\s*\n(?:  (?:push|pull_request|workflow_dispatch):)", source):
        errors.append(f"{path}: independent trigger; only ci.yml may accept push/PR/manual events")
    if path.name != "ci.yml":
        continue
    jobs_section = source.split("jobs:\n", 1)
    if len(jobs_section) != 2:
        errors.append(f"{path}: missing jobs section")
        continue
    jobs = re.split(r"(?m)^  ([A-Za-z0-9_-]+):\s*$", jobs_section[1])
    for index in range(1, len(jobs), 2):
        name, body = jobs[index], jobs[index + 1]
        if name in {"changes", "prepare-release", "documentation-only", "orchestration-audit"}:
            continue
        header = body.split("steps:", 1)[0]
        if "prepare-release" not in header:
            errors.append(f"{path}:{name}: consumer does not depend on prepare-release")
        if re.search(r"\bcargo\s+(test|bench|build|run|check|clippy|doc|fmt)\b", body):
            errors.append(f"{path}:{name}: consumer invokes Cargo instead of prepared executables")
        if "uses: ./.github/workflows/" not in body:
            if "actions/download-artifact@" not in body:
                errors.append(f"{path}:{name}: missing prepared artifact download")
            if "scripts/run-prepared.py" not in body and name not in {"forbidden", "architecture"}:
                errors.append(f"{path}:{name}: does not invoke the prepared executable runner")
if errors:
    print("\n".join(errors), file=sys.stderr)
    sys.exit(1)
print("workflow orchestration audit passed")
