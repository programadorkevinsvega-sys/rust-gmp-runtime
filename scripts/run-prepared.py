#!/usr/bin/env python3
"""Run only SHA- and variant-verified release executables prepared by CI."""
import hashlib,json,os,pathlib,subprocess,sys
root=pathlib.Path(__file__).resolve().parents[1]
store=root/".prepared"
manifest_path=store/"manifest.json"
if not manifest_path.is_file(): raise SystemExit("prepared manifest missing; compilation fallback is forbidden")
m=json.loads(manifest_path.read_text())
expected=os.environ.get("CANDIDATE_SHA") or os.environ.get("GITHUB_SHA") or subprocess.check_output(["git","rev-parse","HEAD"],cwd=root,text=True).strip()
if m.get("sha")!=expected: raise SystemExit(f"prepared SHA mismatch: manifest={m.get('sha')} expected={expected}")
if m.get("profile")!="release": raise SystemExit("prepared profile is not release")
rustc_version = subprocess.check_output(["rustc", "--version"], text=True).strip()
if rustc_version != m.get("rustc"): raise SystemExit(f"Rust compiler mismatch: {rustc_version} != {m.get('rustc')}")
rustc_vv = subprocess.check_output(["rustc", "-vV"], text=True)
host = next(line.split(": ", 1)[1] for line in rustc_vv.splitlines() if line.startswith("host: "))
if host != m.get("target"): raise SystemExit(f"target mismatch: {host} != {m.get('target')}")
if not (store/"SHA256SUMS").is_file(): raise SystemExit("prepared SHA256SUMS missing")
if not (store/"candidate.sha").is_file() or (store/"candidate.sha").read_text().strip()!=expected: raise SystemExit("prepared candidate SHA marker mismatch")
# The checksum index itself is part of the contract: reject missing, duplicate,
# unexpected, or altered entries before selecting any executable.
checksum_entries={}
for line in (store/"SHA256SUMS").read_text().splitlines():
 parts=line.split("  ",1)
 if len(parts)!=2 or len(parts[0])!=64: raise SystemExit(f"invalid SHA256SUMS line: {line!r}")
 digest,path=parts
 if path in checksum_entries: raise SystemExit(f"duplicate SHA256SUMS path: {path}")
 checksum_entries[path]=digest
manifest_paths={entry.get("path") for entry in m.get("executables",[])}
if set(checksum_entries)!=manifest_paths: raise SystemExit("SHA256SUMS paths do not exactly match manifest executables")
def prepared_path(entry):
 rel=pathlib.Path(entry["path"])
 path=(store/rel).resolve()
 if rel.is_absolute() or not path.is_relative_to(store.resolve()): raise SystemExit(f"unsafe prepared artifact path: {rel}")
 return path
mode=sys.argv[1] if len(sys.argv)>1 else ""
args=sys.argv[2:]
features=[]
for i,a in enumerate(args):
 if a=="--features" and i+1<len(args): features=args[i+1].split(",")
variant="all-features" if "--all-features" in args or set(features)=={"allocator-benchmark","allocation-instrumentation","scheduler-instrumentation"} else (features[0] if len(features)==1 else "default")
if "force-frame-pointers=yes" in os.environ.get("RUSTFLAGS",""):
 flags=os.environ["RUSTFLAGS"]
 if "-C debuginfo=1" in flags: variant="debuginfo1-frame-pointers"
 elif variant=="allocation-instrumentation": variant="allocation-instrumentation-frame-pointers"
 else: variant="frame-pointers"
if mode=="verify-format":
 print("Formatting was applied and checked in prepare-release");sys.exit(0)
if mode=="verify-docs":
 if not (store/"docs/rust_gmp_runtime/index.html").is_file(): raise SystemExit("release documentation artifact missing")
 sys.exit(0)
if mode=="tool":
 name=None
 for i,a in enumerate(args):
  if a=="--tool" and i+1<len(args): name=args[i+1]
 if not name: raise SystemExit("prepared tool invocation must identify --tool NAME")
 candidates=[e for e in m["executables"] if e.get("kind")=="tool" and e.get("target_name")==name]
 if not candidates: raise SystemExit(f"prepared tool missing: {name}; compilation fallback is forbidden")
 for e in candidates:
  p=prepared_path(e)
  if e.get("sha")!=expected or e.get("profile")!="release" or e.get("variant")!=name: raise SystemExit("prepared tool identity mismatch")
  if e.get("features")!=[] or e.get("rustflags")!="": raise SystemExit("prepared tool has unexpected build options")
  if not p.is_file(): raise SystemExit(f"prepared tool missing: {e['path']}")
  digest=hashlib.sha256(p.read_bytes()).hexdigest()
  if digest!=e.get("sha256") or digest!=checksum_entries.get(e["path"]): raise SystemExit(f"prepared tool checksum/index mismatch: {e['path']}")
  if m.get("toolchains",{}).get("go")!=e.get("compiler"): raise SystemExit("prepared Go compiler identity mismatch")
  os.chmod(p,p.stat().st_mode|0o111)
  tool_args=[]
  for i,a in enumerate(args):
   if a=="--": tool_args=args[i+1:];break
   if a=="--tool": continue
   if i>0 and args[i-1]=="--tool": continue
   if a.startswith("-"): continue
  print(f"EXECUTING prepared tool {name} {e['path']}",flush=True)
  result=subprocess.run([str(p),*tool_args],cwd=root)
  if result.returncode: raise SystemExit(result.returncode)
 sys.exit(0)
kind="bench" if mode=="bench" else "test" if mode=="test" else None
if not kind: raise SystemExit("usage: run-prepared.py {test|bench|tool|verify-format|verify-docs} [arguments]")
if kind=="bench":
 name=None
 for i,a in enumerate(args):
  if a=="--bench" and i+1<len(args): name=args[i+1]
 if not name: raise SystemExit("benchmark invocation must identify --bench NAME")
 candidates=[e for e in m["executables"] if e["kind"]=="bench" and e["target_name"]==name and e["variant"]==variant]
else:
 lib="--lib" in args
 target=None
 for i,a in enumerate(args):
  if a=="--test" and i+1<len(args): target=args[i+1]
 candidates=[e for e in m["executables"] if e["kind"]=="test" and e["variant"]==variant and "example" not in e.get("target_kind", []) and ((lib and "lib" in e["target_kind"]) or (target and e["target_name"]==target) or (not lib and not target))]
if not candidates: raise SystemExit(f"prepared {kind} executable missing for variant={variant}; no fallback compilation is allowed")
expected_features = sorted(("allocator-benchmark", "allocation-instrumentation", "scheduler-instrumentation")) if "--all-features" in args else sorted(features)
expected_flags = os.environ.get("RUSTFLAGS", "")
test_args=[]
if kind=="test":
 skip={"--all-features","--release","--no-run","--lib"}
 i=0
 while i<len(args):
  a=args[i]
  if a in skip: i+=1;continue
  if a in ("--features","--test","--bench"): i+=2;continue
  if a=="--":
   test_args.extend(args[i+1:])
   break
  if not a.startswith("-"): test_args.append(a)
  i+=1
else:
 test_args=[a for a in args if a not in ("--release","--no-run","--all-features","--bench",name,"--features",*features)]
for e in candidates:
 p=prepared_path(e)
 if not p.is_file(): raise SystemExit(f"prepared executable missing: {e['path']}")
 digest=hashlib.sha256(p.read_bytes()).hexdigest()
 if digest!=e["sha256"] or digest!=checksum_entries.get(e["path"]): raise SystemExit(f"checksum/index mismatch: {e['path']}")
 # Artifact ZIP extraction may clear Unix executable bits; restore only after digest verification.
 os.chmod(p, p.stat().st_mode | 0o111)
 if e["sha"]!=expected or e["profile"]!=("bench" if kind=="bench" else "release") or e["variant"]!=variant: raise SystemExit("executable identity mismatch")
 if sorted(e["features"])!=expected_features or e["rustflags"]!=expected_flags: raise SystemExit(f"feature/RUSTFLAGS identity mismatch for {e['path']}")
 if kind=="bench" and "--no-run" in args:
  print(f"VERIFIED prepared benchmark executable: {e['variant']} {e['target_name']} {e['path']}")
  continue
 print(f"EXECUTING {e['variant']} {e['target_name']} {e['path']}",flush=True)
 result=subprocess.run([str(p),*test_args],cwd=root)
 if result.returncode: raise SystemExit(result.returncode)
