#!/usr/bin/env python3
"""Build, identify and stage every Rust executable for one immutable candidate SHA."""
from __future__ import annotations
import hashlib, json, os, pathlib, shutil, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
OUT = ROOT / ".prepared"
SHA = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
EXPECTED_SHA = os.environ.get("CANDIDATE_SHA")
if EXPECTED_SHA and SHA != EXPECTED_SHA:
    raise SystemExit(f"checkout SHA mismatch: HEAD={SHA} expected={EXPECTED_SHA}")
TARGET = subprocess.check_output(["rustc", "-vV"], text=True)
TARGET = next(x.split(": ", 1)[1] for x in TARGET.splitlines() if x.startswith("host: "))
RUSTFLAGS = os.environ.get("RUSTFLAGS", "")
OUT.mkdir(exist_ok=True)
entries = []

def run_build(kind, variant, features=(), rustflags=""):
    env = os.environ.copy()
    env["RUSTFLAGS"] = rustflags
    cmd = ["cargo", kind] if kind == "bench" else ["cargo", kind, "--release"]
    if variant == "all-features":
        cmd += ["--all-features"]
    elif features:
        cmd += ["--features", ",".join(features)]
    if kind == "test":
        cmd += ["--no-run"]
    else:
        cmd += ["--no-run"]
    cmd += ["--message-format=json"]
    log = OUT / f"{kind}-{variant}.jsonl"
    with log.open("w") as stream:
        proc = subprocess.Popen(cmd, cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        for line in proc.stdout:
            stream.write(line)
            sys.stdout.write(line)
            sys.stdout.flush()
            try:
                msg = json.loads(line)
            except json.JSONDecodeError:
                continue
            if msg.get("reason") != "compiler-artifact" or not msg.get("executable"):
                continue
            target = msg.get("target", {})
            source = pathlib.Path(msg["executable"])
            if not source.is_file():
                raise SystemExit(f"cargo reported missing executable: {source}")
            dest_dir = OUT / variant / kind
            dest_dir.mkdir(parents=True, exist_ok=True)
            dest = dest_dir / source.name
            shutil.copy2(source, dest)
            entries.append({
                "sha": SHA, "rustc": subprocess.check_output(["rustc","--version"],text=True).strip(),
                "cargo": subprocess.check_output(["cargo","--version"],text=True).strip(),
                "target": TARGET, "profile": "bench" if kind == "bench" else "release", "features": sorted(features),
                "rustflags": rustflags, "kind": kind, "target_name": target.get("name"),
                "target_kind": target.get("kind", []), "executable": source.name,
                "path": str(dest.relative_to(OUT)), "variant": variant,
                "sha256": hashlib.sha256(dest.read_bytes()).hexdigest()
            })
        code = proc.wait()
    if code:
        raise SystemExit(f"build failed: cargo {kind} variant={variant} exit={code}; see {log}")

def run_production_build(variant, features=()):
    env = os.environ.copy()
    env["RUSTFLAGS"] = ""
    cmd = ["cargo", "build", "--release"]
    if variant == "production-all-features":
        cmd += ["--all-features"]
    elif features:
        cmd += ["--features", ",".join(features)]
    cmd += ["--message-format=json"]
    log = OUT / f"build-{variant}.jsonl"
    with log.open("w") as stream:
        proc = subprocess.Popen(cmd, cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        for line in proc.stdout:
            stream.write(line)
            try:
                msg = json.loads(line)
            except json.JSONDecodeError:
                continue
            if msg.get("reason") != "compiler-artifact":
                continue
            target = msg.get("target", {})
            if "lib" not in target.get("kind", []):
                continue
            for filename in msg.get("filenames", []):
                source = pathlib.Path(filename)
                if source.suffix != ".rlib" or not source.is_file():
                    continue
                dest_dir = OUT / variant / "build"
                dest_dir.mkdir(parents=True, exist_ok=True)
                dest = dest_dir / source.name
                shutil.copy2(source, dest)
                entries.append({
                    "sha": SHA, "rustc": subprocess.check_output(["rustc", "--version"], text=True).strip(),
                    "cargo": subprocess.check_output(["cargo", "--version"], text=True).strip(),
                    "target": TARGET, "profile": "release", "features": sorted(features),
                    "rustflags": "", "kind": "build", "target_name": target.get("name"),
                    "target_kind": target.get("kind", []), "executable": source.name,
                    "path": str(dest.relative_to(OUT)), "variant": variant,
                    "sha256": hashlib.sha256(dest.read_bytes()).hexdigest()
                })
        code = proc.wait()
    if code:
        raise SystemExit(f"production build failed: cargo build variant={variant} exit={code}; see {log}")

def run_go_tool():
    go_version = subprocess.check_output(["go", "version"], cwd=ROOT, text=True).strip()
    env = os.environ.copy()
    env["GO111MODULE"] = "off"
    dest_dir = OUT / "tools"
    dest_dir.mkdir(parents=True, exist_ok=True)
    dest = dest_dir / "go-runtime-comparison"
    subprocess.run(
        ["go", "build", "-trimpath", "-o", str(dest), "benchmarks/go-runtime-comparison/main.go"],
        cwd=ROOT, env=env, check=True,
    )
    entries.append({
        "sha": SHA, "profile": "release", "features": [], "rustflags": "",
        "kind": "tool", "target_name": "go-runtime-comparison",
        "target_kind": ["executable"], "executable": dest.name,
        "path": str(dest.relative_to(OUT)), "variant": "go-runtime-comparison",
        "compiler": go_version, "sha256": hashlib.sha256(dest.read_bytes()).hexdigest(),
    })
    return go_version

def main():
    go_version = run_go_tool()
    run_production_build("production-default")
    run_production_build("production-all-features",("allocator-benchmark","allocation-instrumentation","scheduler-instrumentation"))
    doc_env = os.environ.copy()
    doc_env["RUSTDOCFLAGS"] = "-D warnings"
    subprocess.run(["cargo", "doc", "--no-deps", "--release"], cwd=ROOT, env=doc_env, check=True)
    shutil.copytree(ROOT / "target" / "doc", OUT / "docs", dirs_exist_ok=True)
    run_build("test","default")
    run_build("test","all-features",("allocator-benchmark","allocation-instrumentation","scheduler-instrumentation"))
    for feature in ("allocation-instrumentation","scheduler-instrumentation","allocator-benchmark"):
        run_build("test",feature,(feature,))
    run_build("bench","default")
    run_build("bench","all-features",("allocator-benchmark","allocation-instrumentation","scheduler-instrumentation"))
    for feature in ("allocation-instrumentation","scheduler-instrumentation","allocator-benchmark"):
        run_build("bench",feature,(feature,))
    run_build("bench","frame-pointers",(),"-C debuginfo=2 -C force-frame-pointers=yes")
    run_build("bench","allocation-instrumentation-frame-pointers",("allocation-instrumentation",),"-C debuginfo=2 -C force-frame-pointers=yes")
    run_build("bench","debuginfo1-frame-pointers",(),"-C debuginfo=1 -C force-frame-pointers=yes")
    manifest = {"schema":1,"sha":SHA,"rustc":subprocess.check_output(["rustc","--version"],text=True).strip(),
      "cargo":subprocess.check_output(["cargo","--version"],text=True).strip(),"target":TARGET,
      "profile":"release","toolchains":{"go":go_version},"executables":entries}
    (OUT/"manifest.json").write_text(json.dumps(manifest,indent=2)+"\n")
    with (OUT/"SHA256SUMS").open("w") as f:
        for e in entries: f.write(f'{e["sha256"]}  {e["path"]}\n')
    (OUT/"candidate.sha").write_text(SHA+"\n")
if __name__ == "__main__": main()
