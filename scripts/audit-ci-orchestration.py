#!/usr/bin/env python3
"""Inspect workflows and verify every downloaded release executable and campaign variant."""
import hashlib, json, os, pathlib, re, sys
root = pathlib.Path(__file__).resolve().parents[1]
workflow_dir = root / ".github" / "workflows"
errors = []
consumer_invocations = []
workflow_files = sorted(workflow_dir.glob("*.yml")) + sorted(workflow_dir.glob("*.yaml"))
for path in workflow_files:
    source = path.read_text()
    # Governance is intentionally an independent required check; all other
    # specialized workflows are reusable children of the CI coordinator.
    if path.name not in {"ci.yml", "pull-request-governance.yml"} and re.search(r"(?m)^on:\s*\n(?:  (?:push|pull_request|workflow_dispatch):)", source):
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
        for line in body.splitlines():
            match = re.search(r"scripts/run-prepared\.py\s+(test|bench|tool)(.*)", line)
            if match:
                consumer_invocations.append((path.name, name, match.group(1), match.group(2).strip()))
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
    manifest_entries = manifest.get("executables", [])
    expected_sha = os.environ.get("CANDIDATE_SHA", "")
    if manifest.get("sha") != expected_sha:
        errors.append(f"manifest SHA mismatch: {manifest.get('sha')} != {expected_sha}")
    if manifest.get("profile") != "release":
        errors.append("manifest profile is not release")
    checksum_file = root / ".prepared" / "SHA256SUMS"
    checksum_entries = {}
    if not checksum_file.is_file():
        errors.append("SHA256SUMS is missing")
    else:
        for line_number, line in enumerate(checksum_file.read_text().splitlines(), 1):
            parts = line.split("  ", 1)
            if len(parts) != 2 or not re.fullmatch(r"[0-9a-f]{64}", parts[0]):
                errors.append(f"invalid SHA256SUMS line {line_number}: {line!r}")
                continue
            digest, relative = parts
            if relative in checksum_entries:
                errors.append(f"duplicate SHA256SUMS entry: {relative}")
            checksum_entries[relative] = digest
    if not (root / ".prepared" / "candidate.sha").is_file() or (root / ".prepared" / "candidate.sha").read_text().strip() != expected_sha:
        errors.append("candidate SHA marker is missing or mismatched")
    # Every test/benchmark command in a consumer must resolve to a prepared
    # executable for the exact feature variant; this prevents silent fallbacks
    # and catches newly added benchmark targets omitted from preparation.
    for workflow_name, job_name, kind, arguments in consumer_invocations:
        bench_match = re.search(r"--bench\s+([A-Za-z0-9_-]+)", arguments)
        test_match = re.search(r"--test\s+([A-Za-z0-9_-]+)", arguments)
        tool_match = re.search(r"--tool\s+([A-Za-z0-9_-]+)", arguments)
        if kind == "tool":
            if not tool_match or not any(entry.get("kind") == "tool" and entry.get("target_name") == tool_match.group(1) and entry.get("variant") == tool_match.group(1) for entry in manifest_entries):
                errors.append(f"{workflow_name}:{job_name}: no prepared tool for args={arguments}")
            continue
        features_match = re.search(r"--features\s+([A-Za-z0-9_,-]+)", arguments)
        features = sorted(features_match.group(1).split(",")) if features_match else []
        all_features = "--all-features" in arguments
        if all_features:
            features = ["allocation-instrumentation", "allocator-benchmark", "scheduler-instrumentation"]
        variant = "all-features" if all_features else (features[0] if len(features) == 1 else "default")
        if kind == "bench":
            if not bench_match:
                errors.append(f"{workflow_name}:{job_name}: benchmark invocation has no --bench target")
                continue
            matches = [entry for entry in manifest_entries
                       if entry.get("kind") == "bench" and entry.get("target_name") == bench_match.group(1)
                       and entry.get("variant") == variant and sorted(entry.get("features", [])) == features
                       and (not all_features or sorted(entry.get("features", [])) == features)]
        else:
            selector = test_match.group(1) if test_match else None
            library = "--lib" in arguments
            matches = [entry for entry in manifest_entries
                       if entry.get("kind") == "test" and entry.get("variant") == variant
                       and sorted(entry.get("features", [])) == features
                       and ((library and "lib" in entry.get("target_kind", []))
                            or (selector and entry.get("target_name") == selector)
                            or (not library and not selector))]
        if not matches:
            errors.append(f"{workflow_name}:{job_name}: no prepared {kind} executable for variant={variant}, args={arguments}")
    variants = {entry.get("variant") for entry in manifest.get("executables", [])}
    required = {"default", "all-features", "allocation-instrumentation", "scheduler-instrumentation",
                "allocator-benchmark", "frame-pointers", "allocation-instrumentation-frame-pointers",
                "debuginfo1-frame-pointers", "production-default", "production-all-features", "go-runtime-comparison"}
    bench_targets = {entry.get("target_name") for entry in manifest_entries if entry.get("kind") == "bench"}
    required_bench_targets = {"scheduler", "stack_backend_integration", "go_inspired_allocator"}
    missing_bench_targets = required_bench_targets - bench_targets
    if missing_bench_targets:
        errors.append(f"prepared manifest missing benchmark targets: {sorted(missing_bench_targets)}")
    missing = required - variants
    if missing:
        errors.append(f"prepared manifest missing variants: {sorted(missing)}")
    manifest_paths = [entry.get("path") for entry in manifest_entries]
    if len(manifest_paths) != len(set(manifest_paths)):
        errors.append("manifest contains duplicate executable paths")
    if set(checksum_entries) != set(manifest_paths):
        errors.append("SHA256SUMS paths do not exactly match manifest executable paths")
    for entry in manifest_entries:
        relative = pathlib.PurePosixPath(entry.get("path", ""))
        path = (root / ".prepared" / entry.get("path", "")).resolve()
        if relative.is_absolute() or ".." in relative.parts or not path.is_relative_to((root / ".prepared").resolve()):
            errors.append(f"unsafe prepared artifact path: {entry.get('path')}")
            continue
        if entry.get("sha") != expected_sha or entry.get("profile") != ("bench" if entry.get("kind") == "bench" else "release"):
            errors.append(f"wrong SHA/profile in manifest entry: {entry.get('path')}")
            continue
        if not path.is_file():
            errors.append(f"prepared artifact missing: {entry.get('path')}")
            continue
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        if digest != entry.get("sha256") or digest != checksum_entries.get(entry.get("path")):
            errors.append(f"prepared artifact checksum/index mismatch: {entry.get('path')}")
        # Artifact ZIP extraction may clear Unix executable bits; restore after digest verification.
        path.chmod(path.stat().st_mode | 0o111)
        if not os.access(path, os.X_OK):
            errors.append(f"prepared executable is not executable: {entry.get('path')}")
if errors:
    print("\n".join(errors), file=sys.stderr)
    sys.exit(1)
print("centralized workflows, release manifest, variants and checksums verified")
