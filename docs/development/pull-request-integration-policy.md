# Pull request integration policy

**Status: mandatory repository policy.** This policy applies to all branches and pull requests, including F6.1 follow-up work. It prevents divergent PR histories, accidental loss of obligations, and false closure based on superficial file overlap.

## 1. One stable integration line

1. `main` is the only stable integration base.
2. Independent PRs must target `main` unless an explicit dependency requires a stacked PR.
3. A stacked PR must target the exact parent PR branch and declare that dependency in its description (for example, `Depends on #N`). Its base must not be changed casually.
4. Each milestone may have one designated integration/coordinator PR. That PR is the controlled place to validate the combined milestone; it does not replace source-level review or evidence.
5. Do not create multiple competing integration branches for the same milestone.

## 2. PR scope and dependency declaration

Every PR description must state:
- one primary responsibility and the acceptance criteria it implements;
- its intended base branch and, if stacked, its parent PR(s);
- affected architecture, tests, benchmarks, workflows, ADRs and documentation;
- obligations intentionally deferred, with the destination PR/issue identified;
- validation commands, exact candidate SHA, CI runs and artifact links.

A PR must not silently absorb unrelated work. Cross-cutting changes must identify each affected obligation and its owner.

## 3. Branch ancestry and history safety

1. Before changing a PR base, merging a stacked PR, or rebasing a shared branch, inspect the merge base and both sides' commit lists.
2. If GitHub reports `diverged`, `dirty`, unexpected ahead/behind counts, or unexplained changed-file differences, stop. Do not merge, retarget again, force-push, or discard commits until a reconciliation is reviewed.
3. Never use force-push or history rewriting on a branch consumed by another open PR unless all dependents are identified and the rewrite is explicitly coordinated.
4. Do not solve conflicts by dropping commits, replacing whole files blindly, removing tests, or accepting one side wholesale.
5. Preserve every source commit's meaningful code, test, workflow, ADR, benchmark and documentation obligations. A commit may be classified as duplicate, superseded, or obsolete only with a content-level explanation and links to the surviving implementation/evidence.
6. Record the original head SHA, base SHA, merge base, commit range, and final integrated SHA for every non-trivial reconciliation.

## 4. Integration procedure

Before integrating dependent PRs:

1. Freeze the affected source branches; no parallel edits or base changes during reconciliation.
2. Inventory commits on both sides of the merge base.
3. Build a commit disposition table: preserved as-is, merged with conflict resolution, already present (with exact source/test references), reimplemented (with replacement references), or intentionally excluded (with rationale and approval).
4. Build a path-level matrix for source files, tests, benchmarks, CI workflows, ADRs, docs and artifacts.
5. Integrate in dependency order on a dedicated candidate branch. Prefer a normal merge that preserves ancestry when appropriate; if a clean integration branch must be reconstructed, preserve traceability to every source commit and obligation. Never claim ancestry that Git does not prove.
6. Review the complete diff against the intended base, not just the conflict hunks. Check for accidental deletions, duplicate implementations, stale call paths and missing workflow targets.
7. Run the full required validation on the exact resulting SHA. Re-run affected tests and benchmarks after the final change.
8. Update the debt ledger with evidence and explicit disposition before closing any source PR.

If the available tooling cannot safely perform or verify a history operation, stop and report the limitation. Do not substitute a base retarget or documentation update for an actual integration.

## 5. Test and evidence preservation

- Never delete, skip, ignore, quarantine, weaken or lower thresholds of a required test or benchmark merely to make CI green.
- When a test only covered an obsolete implementation, document that fact and map the underlying production contract to an equivalent test on the current production backend.
- For this repository, Go-inspired is the production backend. Fixed Stack is comparison-only and must not re-enter production routes or F6.1 acceptance gates. Coverage must exercise Go-inspired production behavior.
- Every required CI job must execute on the exact candidate SHA. A green run on an earlier SHA is historical evidence only.
- Benchmarks retain raw samples and identify commit SHA, backend, toolchain, kernel, CPU, memory, configuration, sample count and invocation. Consumers must use the prepared artifact for that same SHA; no untracked rebuilds.
- A gate closes only after implementation, execution, artifact inspection and documented acceptance. A listed task, passing subset, compile success or green badge alone is insufficient.

## 6. CI and branch protections

Configure repository protections and workflows to enforce, where technically available:

1. Required status checks on the current PR head SHA.
2. Stale approval dismissal or approval reset when material code changes are pushed.
3. No merge while conflicts exist, required checks are pending/failed, or required review is missing.
4. A base-branch/dependency check that rejects unexpected targets and unmerged parent PR dependencies.
5. A workflow/target consistency audit: every required Cargo target and campaign referenced by CI exists and is produced by the canonical preparation job.
6. Same-SHA artifact provenance: each consumer verifies the artifact's source SHA and intended binary.
7. A coverage-deletion guard or explicit review requirement for removal/disablement of tests, benchmarks, workflow jobs or acceptance thresholds.
8. Concurrency cancellation only for superseded runs under the same branch/event policy; it must not leave a required PR with no effective validation.

If a protection cannot be enforced automatically, it remains a mandatory reviewer checklist item and must be called out in the PR.

## 7. Merge and closure checklist

A PR may be merged only when all applicable items are true:

- [ ] Intended base and dependency chain are correct.
- [ ] No unexplained divergence, dirty merge state or unreviewed history rewrite remains.
- [ ] Every source commit and obligation is dispositioned.
- [ ] Full diff has been reviewed for accidental loss and duplicate paths.
- [ ] Production call paths use the intended backend and architecture.
- [ ] Required tests and benchmarks are present, enabled and actually executed.
- [ ] CI is green on the exact final head SHA.
- [ ] Raw artifacts are retained, inspected and linked.
- [ ] ADR decisions and deferred debt are reflected in the repository.
- [ ] Dependent PRs and their bases have been checked after integration.

A PR is not complete because another PR contains similarly named files or because its description says the work was transferred. Each obligation must point to surviving code, tests, evidence or an explicitly approved exclusion.

## 8. F6.1-specific constraints

- Keep #37, #41 and #43 frozen while their ancestry and content are being reconciled through the designated follow-up workstream.
- Use PR #46 as the canonical F6.1 debt and disposition ledger; do not create competing debt ledgers.
- Do not merge source PRs or close F6.1 gates until all original obligations have been reconciled and validated.
- Preserve the Go-inspired production backend boundary. No Fixed implementation, tests or benchmarks may be used to satisfy production acceptance.
- Do not begin F6.2/F6.3 while F6.1 gates remain open.

## 9. Required audit record for every future stacked or consolidated PR

Add a short section to the PR body or linked audit document containing:

| Field | Required value |
|---|---|
| PR and purpose | Number, scope, acceptance criteria |
| Base | Branch name and base SHA |
| Head | Branch name and candidate SHA |
| Dependencies | Parent PRs and their integrated status |
| Ancestry | Merge base; ahead/behind; divergence disposition |
| Commit inventory | Commit range and disposition record |
| Content inventory | Source, tests, benches, workflows, ADRs, docs |
| Validation | Exact-SHA workflow runs and required commands |
| Artifacts | Raw evidence links and metadata |
| Deferred debt | Explicit destination and acceptance owner |

**Non-negotiable rule:** when ancestry or content disposition is uncertain, stop integration. Preserve the branches and investigate; never guess, discard, or declare completion.


## 10. Automated enforcement

The repository now includes:
- `.github/workflows/pull-request-governance.yml`: required PR check candidate named **PR ancestry and change governance**.
- `scripts/check-pr-governance.py`: enforces direct-to-`main` or explicitly declared stacked dependencies, exact current-base ancestry, protected-file deletion/rename exceptions, test/benchmark/CI gate weakening exceptions, and diff whitespace hygiene.
- `.github/pull_request_template.md`: requires base/dependency, affected obligations and exact-SHA evidence fields.
- `docs/development/github-repository-settings.md`: administrator steps to activate branch rules and required checks.

The workflow is implemented and its governance job has passed on candidate SHA `2c15a63626704fa468b5f7dcef96d9272d4cf9bd` before the subsequent PR-template-only change. Revalidation is required on the latest SHA.

**Important:** a workflow check is not automatically a merge block. A repository administrator must add it as a required status check in an active `main` ruleset and enable the review/up-to-date/force-push restrictions described in the settings guide. The current GitHub integration lacks repository-administration permission; branch protection has not been activated by this PR.
