#!/usr/bin/env python3
"""Inspect workflows and verify every downloaded release executable and campaign variant."""
import hashlib, json, os, pathlib, re, sys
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
        for event in ("push:", "pull_request:", "workflow_dispatch:"):
            if f"  {event}\n" not in source:
                errors.append(f"{path}: coordinator missing {event} trigger")
    jobs_parts = source.split("jobs:\n", 1)
    if len(jobs_parts) != 2:
        errors.append(f"{path}: missing jobs section")
        continue
    jobs = re.split(r"(?m)^  ([A-Za-z0-9_-]+):\s*$", jobs_parts[1])
    for index in range(1, len(jobs), 2):
        name, body = jobs[index], jobs[index + 1]
        cargo_commands = re.findall(r"\bcargo\s+(test|bench|build|run|check|clippy|doc|fmt)\b", body)
        if cargo_commands:
            allowed = (path.name == "ci.yml" and
                       ((name == "prepare-release" and all(cmd in {"test", "bench", "build", "doc"} for cmd in cargo_commands)) or
                        (name == "format" and cargo_commands == ["fmt"]) or
                        (name == "clippy" and cargo_commands == ["clippy"])))
            if not allowed:
                errors.append(f"{path}:{name}: unexpected Cargo command(s) outside their dedicated CI stage: {cargo_commands}")
        if "scripts/run-prepared.py" in body and name != "prepare-release":
            if "actions/download-artifact@" not in body:
                errors.append(f"{path}:{name}: prepared runner has no artifact download")
            if "CANDIDATE_SHA:" not in body:
                errors.append(f"{path}:{name}: prepared runner has no candidate SHA binding")
        if path.name == "ci.yml" and name not in {"changes", "actionlint", "prepare-release", "documentation-only", "orchestration-audit", "format", "clippy"}:
            header = body.split("steps:", 1)[0]
            if "prepare-release" not in header:
                errors.append(f"{path}:{name}: consumer does not depend on prepare-release")
            if name not in {"paired-comparison-gate", "scheduler-cardinality-gate"} and "actions/download-artifact@" not in body:
                errors.append(f"{path}:{name}: missing prepared artifact download")
manifest_path = root / ".prepared" / "manifest.json"
if not manifest_path.is_file():
    errors.append("downloaded prepared manifest is missing")
else:
    manifest = json.loads(manifest_path.read_text())
    expected_sha = os.environ.get("CANDIDATE_SHA", "")
    if manifest.get("sha") != expected_sha:
        errors.append(f"manifest SHA mismatch: {manifest.get('sha')} != {expected_sha}")
    if manifest.get("profile") != "release":
        errors.append("manifest profile is not release")
    if not (root / ".prepared" / "SHA256SUMS").is_file():
        errors.append("SHA256SUMS is missing")
    if not (root / ".prepared" / "candidate.sha").is_file() or (root / ".prepared" / "candidate.sha").read_text().strip() != expected_sha:
        errors.append("candidate SHA marker is missing or mismatched")
    variants = {entry.get("variant") for entry in manifest.get("executables", [])}
    required = {"default", "all-features", "allocation-instrumentation", "scheduler-instrumentation",
                "allocator-benchmark", "frame-pointers", "allocation-instrumentation-frame-pointers",
                "debuginfo1-frame-pointers", "production-default", "production-all-features"}
    missing = required - variants
    if missing:
        errors.append(f"prepared manifest missing variants: {sorted(missing)}")
    for entry in manifest.get("executables", []):
        path = root / ".prepared" / entry["path"]
        if entry.get("sha") != expected_sha or entry.get("profile") != ("bench" if entry.get("kind") == "bench" else "release"):
            errors.append(f"wrong SHA/profile in manifest entry: {entry.get('path')}")
            continue
        if not path.is_file():
            errors.append(f"prepared artifact missing: {entry.get('path')}")
            continue
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        if digest != entry.get("sha256"):
            errors.append(f"prepared artifact checksum mismatch: {entry.get('path')}")
        # Artifact ZIP extraction may clear Unix executable bits; restore after digest verification.
        path.chmod(path.stat().st_mode | 0o111)
        if not os.access(path, os.X_OK):
            errors.append(f"prepared executable is not executable: {entry.get('path')}")
if errors:
    print("\n".join(errors), file=sys.stderr)
    sys.exit(1)
print("centralized workflows, release manifest, variants and checksums verified")
