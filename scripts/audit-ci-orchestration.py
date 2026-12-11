#!/usr/bin/env python3
"""Fail CI when a workflow bypasses the central release artifact."""
import pathlib,re,sys
root=pathlib.Path(__file__).resolve().parents[1]
wf=root/".github/workflows"
errors=[]
for p in sorted(wf.glob("*.yml"))+sorted(wf.glob("*.yaml")):
 s=p.read_text()
 if p.name!="ci.yml" and re.search(r"^on:\s*\n(?:  (?:push|pull_request|workflow_dispatch):)",s,re.M):
  errors.append(f"{p}: independent workflow trigger; specialized workflows must use workflow_call")
 if p.name=="ci.yml":
  jobs=re.split(r"(?m)^  ([A-Za-z0-9_-]+):\s*$",s)
  for i in range(1,len(jobs),2):
   name,body=jobs[i],jobs[i+1]
   if name in {"changes","prepare-release","fail-fast-monitor","documentation-only"}: continue
   if "prepare-release" not in body.split("steps:",1)[0]:
    errors.append(f"{p}:{name}: consumer is not gated by prepare-release")
   if re.search(r"\bcargo\s+(test|bench|build|run|check|clippy|doc)\b",body):
    errors.append(f"{p}:{name}: consumer invokes cargo compilation")
if errors:
 print("\n".join(errors),file=sys.stderr);sys.exit(1)
print("workflow orchestration audit passed")
